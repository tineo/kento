//! Quién puede entrar.
//!
//! El servidor solo escucha en este equipo, pero ahí también están las demás webs abiertas
//! en el navegador y los demás usuarios. Contra ellos:
//!
//! - La dirección de entrada lleva una clave que vale una vez, y la cambia por otra dirección que
//!   nadie puede adivinar. Todo está debajo de ella. No es una cookie porque el navegador se la
//!   mandaría a cualquier programa que atienda en este equipo, sea de quien sea.
//! - Solo se atiende a quien llama al servidor por su nombre. Una web que haga apuntar su
//!   propio dominio a este equipo lo llamaría por el suyo.
//! - Lo que cambia algo tiene que venir de las propias pantallas de Kento.
//!
//! El panel de Google Docs no entra por aquí: tiene su propia puerta, en [`crate::door`].

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};

use axum::{
    extract::{Request, State},
    http::{HeaderMap, HeaderName, HeaderValue, Method, StatusCode, header},
    middleware::Next,
    response::{Html, IntoResponse, Redirect, Response},
};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};

use crate::{App, WebError};

/// Las pantallas solo usan lo que sirve Kento. Ni un título ni un resumen malicioso, que
/// vienen de internet, pueden ejecutar nada.
const POLICY: &str = "default-src 'none'; script-src 'self'; style-src 'self'; \
    img-src 'self' data:; connect-src 'self'; frame-src 'self'; base-uri 'none'; \
    form-action 'none'; frame-ancestors 'none'";

pub(crate) struct Guard {
    port: u16,
    entry_key: String,
    entry_used: AtomicBool,
    /// La dirección de la que cuelga todo.
    home: String,
}

impl Guard {
    pub fn new(port: u16) -> Result<Self, WebError> {
        Ok(Self {
            port,
            entry_key: random_text()?,
            entry_used: AtomicBool::new(false),
            home: format!("/{}/", random_text()?),
        })
    }

    pub fn entry_url(&self) -> String {
        format!("http://127.0.0.1:{}/?clave={}", self.port, self.entry_key)
    }

    pub fn home(&self) -> &str {
        &self.home
    }

    /// La clave de la dirección de entrada, si todavía vale.
    fn accepts(&self, request: &Request) -> bool {
        let query = request.uri().query().unwrap_or_default();
        let key = query.strip_prefix("clave=");
        request.uri().path() == "/"
            && key == Some(&self.entry_key)
            && !self.entry_used.swap(true, Ordering::SeqCst)
    }
}

pub(crate) async fn check(State(app): State<Arc<App>>, request: Request, next: Next) -> Response {
    let guard = &app.guard;
    if !is_called_by_name(request.headers(), guard.port) {
        return closed();
    }
    if request.uri().path().starts_with(&guard.home) {
        let changes_something = !matches!(*request.method(), Method::GET | Method::HEAD);
        if changes_something && !comes_from_here(request.headers()) {
            return closed();
        }
        return protect(next.run(request).await);
    }
    if guard.accepts(&request) {
        return protect(Redirect::to(&guard.home).into_response());
    }
    closed()
}

pub(crate) fn is_called_by_name(headers: &HeaderMap, port: u16) -> bool {
    let names = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let host = headers.get(header::HOST);
    host.is_some_and(|host| names.iter().any(|name| host == name.as_str()))
}

fn comes_from_here(headers: &HeaderMap) -> bool {
    let (origin, host) = (headers.get(header::ORIGIN), headers.get(header::HOST));
    match (
        origin.map(HeaderValue::to_str),
        host.map(HeaderValue::to_str),
    ) {
        (Some(Ok(origin)), Some(Ok(host))) => origin.strip_prefix("http://") == Some(host),
        _ => false,
    }
}

pub(crate) fn closed() -> Response {
    let page = "<!doctype html><html lang=es><meta charset=utf-8><title>Kento</title>\
        <p>Para entrar, ejecuta <code>kento ui</code> en la terminal.";
    protect((StatusCode::FORBIDDEN, Html(page)).into_response())
}

pub(crate) fn protect(mut response: Response) -> Response {
    let headers = response.headers_mut();
    let defaults = [
        (header::CONTENT_SECURITY_POLICY, POLICY),
        (header::X_CONTENT_TYPE_OPTIONS, "nosniff"),
        (header::REFERRER_POLICY, "no-referrer"),
        (header::CACHE_CONTROL, "no-store"),
        // Ninguna otra web puede cargar nada de aquí, ni para saber si Kento está abierto.
        (
            HeaderName::from_static("cross-origin-resource-policy"),
            "same-origin",
        ),
    ];
    for (name, value) in defaults {
        if !headers.contains_key(&name) {
            headers.insert(name, HeaderValue::from_static(value));
        }
    }
    response
}

/// 256 bits al azar, en letras y cifras que caben tal cual en una dirección.
fn random_text() -> Result<String, WebError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|error| WebError::Serve(error.into()))?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}
