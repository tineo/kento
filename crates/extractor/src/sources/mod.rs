//! Los servicios abiertos de metadata: Crossref, OpenAlex y arXiv.

mod arxiv;
mod crossref;
mod markup;
mod openalex;

use std::{
    sync::{Mutex, PoisonError},
    thread,
    time::{Duration, Instant},
};

use kento_core::{ArxivId, Doi, ItemData};
use percent_encoding::{AsciiSet, NON_ALPHANUMERIC, utf8_percent_encode};
use reqwest::{
    StatusCode,
    blocking::{Client, RequestBuilder},
};
use serde_json::Value;

/// Cómo conectarse a los servicios. Los valores por defecto sirven tal cual.
#[derive(Debug, Clone)]
pub struct ServicesConfig {
    pub user_agent: String,
    /// Correo de contacto. Crossref atiende mejor a quien se identifica, pero es
    /// opcional y solo se envía si se indica aquí.
    pub contact_email: Option<String>,
    /// Clave gratuita de OpenAlex, de <https://openalex.org/settings/api>. Sin ella
    /// el servicio funciona con un límite diario muy bajo.
    pub openalex_key: Option<String>,
    pub timeout: Duration,
    pub crossref_url: String,
    pub openalex_url: String,
    pub arxiv_url: String,
}

impl Default for ServicesConfig {
    fn default() -> Self {
        Self {
            user_agent: concat!("kento/", env!("CARGO_PKG_VERSION")).to_owned(),
            contact_email: None,
            openalex_key: None,
            timeout: Duration::from_secs(15),
            crossref_url: "https://api.crossref.org".to_owned(),
            openalex_url: "https://api.openalex.org".to_owned(),
            arxiv_url: "https://export.arxiv.org".to_owned(),
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum SourceError {
    #[error("no se pudo conectar")]
    Unreachable(#[source] reqwest::Error),
    #[error("pide una clave de API")]
    KeyNeeded,
    #[error("pide esperar antes de hacer más consultas")]
    TooManyRequests,
    #[error("respondió con un error {0}")]
    Status(u16),
    #[error("dio una respuesta que no se entiende")]
    Unreadable,
}

/// Los tres servicios, listos para consultar.
#[derive(Debug)]
pub struct Services {
    client: Client,
    config: ServicesConfig,
    crossref: Throttle,
    openalex: Throttle,
    arxiv: Throttle,
}

impl Services {
    pub fn new(config: ServicesConfig) -> Result<Self, reqwest::Error> {
        Ok(Self {
            client: Client::builder()
                .user_agent(&config.user_agent)
                .timeout(config.timeout)
                .build()?,
            // Lo que admite cada uno: 5 por segundo Crossref, 100 OpenAlex, y arXiv
            // una cada tres segundos.
            crossref: Throttle::new(Duration::from_millis(200)),
            openalex: Throttle::new(Duration::from_millis(10)),
            arxiv: Throttle::new(Duration::from_secs(3)),
            config,
        })
    }

    pub(crate) fn crossref(&self, doi: &Doi) -> Result<Option<ItemData>, SourceError> {
        let url = format!(
            "{}/works/{}",
            self.config.crossref_url,
            encode(doi.as_str())
        );
        let mut request = self.client.get(url);
        if let Some(email) = &self.config.contact_email {
            request = request.query(&[("mailto", email)]);
        }
        let Some(body) = fetch(request, &self.crossref)? else {
            return Ok(None);
        };
        let json: Value = serde_json::from_str(&body).map_err(|_| SourceError::Unreadable)?;
        Ok(Some(crossref::read(&json["message"])))
    }

    pub(crate) fn openalex(&self, doi: &Doi) -> Result<Option<ItemData>, SourceError> {
        let id = encode(&format!("https://doi.org/{doi}"));
        let mut request = self
            .client
            .get(format!("{}/works/{id}", self.config.openalex_url));
        if let Some(key) = &self.config.openalex_key {
            request = request.bearer_auth(key);
        }
        let Some(body) = fetch(request, &self.openalex)? else {
            return Ok(None);
        };
        let json = serde_json::from_str(&body).map_err(|_| SourceError::Unreadable)?;
        Ok(Some(openalex::read(&json)))
    }

    pub(crate) fn arxiv(&self, id: &ArxivId) -> Result<Option<ItemData>, SourceError> {
        let request = self
            .client
            .get(format!("{}/api/query", self.config.arxiv_url))
            .query(&[("id_list", id.as_str())]);
        match fetch(request, &self.arxiv)? {
            Some(body) => arxiv::read(&body),
            None => Ok(None),
        }
    }
}

/// El cuerpo de la respuesta, o nada si el servicio no conoce la obra.
fn fetch(request: RequestBuilder, throttle: &Throttle) -> Result<Option<String>, SourceError> {
    throttle.wait();
    let response = request.send().map_err(SourceError::Unreachable)?;
    match response.status() {
        status if status.is_success() => {
            response.text().map(Some).map_err(SourceError::Unreachable)
        }
        StatusCode::NOT_FOUND => Ok(None),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(SourceError::KeyNeeded),
        StatusCode::TOO_MANY_REQUESTS => Err(SourceError::TooManyRequests),
        status => Err(SourceError::Status(status.as_u16())),
    }
}

/// Codifica un identificador para la ruta de una URL. Los DOI llevan paréntesis,
/// punto y coma, almohadillas y hasta signos de menor y mayor.
fn encode(id: &str) -> String {
    const KEEP: &AsciiSet = &NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    utf8_percent_encode(id, KEEP).to_string()
}

/// Espacia las consultas a un servicio.
#[derive(Debug)]
struct Throttle {
    interval: Duration,
    next: Mutex<Instant>,
}

impl Throttle {
    fn new(interval: Duration) -> Self {
        Self {
            interval,
            next: Mutex::new(Instant::now()),
        }
    }

    fn wait(&self) {
        let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        thread::sleep(next.saturating_duration_since(Instant::now()));
        *next = Instant::now() + self.interval;
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::{Throttle, encode};

    #[test]
    fn dois_are_safe_in_a_url() {
        assert_eq!(encode("10.1038/nature14539"), "10.1038%2Fnature14539");
        assert_eq!(
            encode("10.1002/(sici)1;2-o#<a>"),
            "10.1002%2F%28sici%291%3B2-o%23%3Ca%3E"
        );
    }

    #[test]
    fn only_consecutive_queries_wait() {
        let throttle = Throttle::new(Duration::from_millis(60));
        let start = Instant::now();
        throttle.wait();
        assert!(
            start.elapsed() < Duration::from_millis(40),
            "la primera no espera"
        );
        throttle.wait();
        throttle.wait();
        assert!(start.elapsed() >= Duration::from_millis(120));
    }
}
