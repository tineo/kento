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
    blocking::{Client, RequestBuilder, Response},
    header::RETRY_AFTER,
};
use serde_json::Value;

/// Cómo conectarse a los servicios. Los valores por defecto sirven tal cual.
///
/// No implementa `Debug` a propósito: lleva una clave, que acabaría en los registros.
#[derive(Clone)]
pub struct ServicesConfig {
    pub user_agent: String,
    /// Correo de contacto. Crossref atiende mejor a quien se identifica, pero es
    /// opcional y solo se envía si se indica aquí.
    pub contact_email: Option<String>,
    /// Clave gratuita de OpenAlex, de <https://openalex.org/settings/api>. Su
    /// documentación la pide, aunque consultar una obra suelta funciona sin ella.
    pub openalex_key: Option<String>,
    pub timeout: Duration,
    /// Cuánto esperar para repetir una consulta que el servicio rechazó por ir muy
    /// deprisa. Se duplica en cada intento.
    pub retry_pause: Duration,
    pub crossref_url: String,
    pub openalex_url: String,
    pub arxiv_url: String,
}

/// Cuántas veces hacer una consulta que el servicio rechaza por exceso.
const TRIES: u32 = 4;

/// Si un servicio pide esperar más que esto, se sigue sin él.
const LONGEST_PAUSE: Duration = Duration::from_secs(30);

impl Default for ServicesConfig {
    fn default() -> Self {
        Self {
            user_agent: concat!("kento/", env!("CARGO_PKG_VERSION")).to_owned(),
            contact_email: None,
            openalex_key: None,
            timeout: Duration::from_secs(15),
            retry_pause: Duration::from_secs(1),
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
    #[error("está saturado; prueba más tarde")]
    Busy,
    #[error("respondió con un error {0}")]
    Status(u16),
    #[error("dio una respuesta que no se entiende")]
    Unreadable,
}

/// Los tres servicios, listos para consultar.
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
        let body = self.fetch(&self.crossref, || {
            let request = self.client.get(&url);
            match &self.config.contact_email {
                Some(email) => request.query(&[("mailto", email)]),
                None => request,
            }
        })?;
        let json: Option<Value> = body.as_deref().map(parse).transpose()?;
        Ok(json.map(|json| crossref::read(&json["message"])))
    }

    pub(crate) fn openalex(&self, doi: &Doi) -> Result<Option<ItemData>, SourceError> {
        let id = encode(&format!("https://doi.org/{doi}"));
        let url = format!("{}/works/{id}", self.config.openalex_url);
        let body = self.fetch(&self.openalex, || {
            let request = self.client.get(&url);
            match &self.config.openalex_key {
                Some(key) => request.bearer_auth(key),
                None => request,
            }
        })?;
        let json = body.as_deref().map(parse).transpose()?;
        Ok(json.map(|json| openalex::read(&json)))
    }

    pub(crate) fn arxiv(&self, id: &ArxivId) -> Result<Option<ItemData>, SourceError> {
        let url = format!("{}/api/query", self.config.arxiv_url);
        let body = self.fetch(&self.arxiv, || {
            self.client.get(&url).query(&[("id_list", id.as_str())])
        })?;
        body.map_or(Ok(None), |feed| arxiv::read(&feed))
    }

    /// El cuerpo de la respuesta, o nada si el servicio no conoce la obra.
    fn fetch(
        &self,
        throttle: &Throttle,
        request: impl Fn() -> RequestBuilder,
    ) -> Result<Option<String>, SourceError> {
        let mut pause = self.config.retry_pause;
        for attempt in 1..=TRIES {
            throttle.wait();
            let response = request().send().map_err(SourceError::Unreachable)?;
            match response.status() {
                status if status.is_success() => {
                    return response.text().map(Some).map_err(SourceError::Unreachable);
                }
                StatusCode::NOT_FOUND => return Ok(None),
                StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => {
                    return Err(SourceError::KeyNeeded);
                }
                // Con todos los intentos, o si piden esperar demasiado, se deja.
                StatusCode::TOO_MANY_REQUESTS | StatusCode::SERVICE_UNAVAILABLE => {
                    let asked = retry_after(&response).unwrap_or(pause);
                    if attempt == TRIES || asked > LONGEST_PAUSE {
                        break;
                    }
                    thread::sleep(asked);
                    pause *= 2;
                }
                status => return Err(SourceError::Status(status.as_u16())),
            }
        }
        Err(SourceError::Busy)
    }
}

fn retry_after(response: &Response) -> Option<Duration> {
    let seconds = response.headers().get(RETRY_AFTER)?.to_str().ok()?;
    seconds.parse().ok().map(Duration::from_secs)
}

fn parse(body: &str) -> Result<Value, SourceError> {
    serde_json::from_str(body).map_err(|_| SourceError::Unreadable)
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
