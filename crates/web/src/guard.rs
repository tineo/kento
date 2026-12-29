//! Quién puede entrar.
//!
//! El servidor solo escucha en este equipo, pero ahí también están las demás webs abiertas
//! en el navegador y los demás usuarios. Contra ellos:
//!
//! - La dirección de entrada lleva una clave que vale una vez, y la cambia por otra dirección que
//!   nadie puede adivinar. Todo está debajo de ella. No es una cookie porque el navegador se la
//!   mandaría a cualquier programa que atienda en este equipo, sea de quien sea.
//! - Esa clave va en la orden que abre el navegador, donde otro usuario puede verla y usarla antes. No
//!   se puede evitar, pero sí que pase sin que se note: deja de valer en cuanto entra alguien, y a
//!   quien llega después con ella se le dice.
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
    /// Si ya entró alguien, con la clave o con la dirección de la que cuelga todo.
    entered: AtomicBool,
    /// La dirección de la que cuelga todo.
    home: String,
}

impl Guard {
    pub fn new(port: u16) -> Result<Self, WebError> {
        Ok(Self {
            port,
            entry_key: random_text()?,
            entered: AtomicBool::new(false),
            home: format!("/{}/", random_text()?),
        })
    }

    pub fn url(&self) -> String {
        format!("http://127.0.0.1:{}{}", self.port, self.home)
    }

    pub fn entry_url(&self) -> String {
        format!("http://127.0.0.1:{}/?clave={}", self.port, self.entry_key)
    }

    pub fn home(&self) -> &str {
        &self.home
    }

    fn is_entry(&self, request: &Request) -> bool {
        let query = request.uri().query().unwrap_or_default();
        query.strip_prefix("clave=") == Some(&self.entry_key)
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
        guard.entered.store(true, Ordering::SeqCst);
        return protect(next.run(request).await);
    }
    if !guard.is_entry(&request) {
        return closed();
    }
    if guard.entered.swap(true, Ordering::SeqCst) {
        return refuse(
            "Alguien ya entró en Kento, y esta dirección solo vale para entrar la primera vez. \
             Si no fuiste tú, cierra Kento con Ctrl-C y ábrelo de nuevo.",
        );
    }
    protect(Redirect::to(&guard.home).into_response())
}

fn is_called_by_name(headers: &HeaderMap, port: u16) -> bool {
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
    refuse("Kento está abierto, pero no aquí. Ve a la dirección que sale en la terminal.")
}

fn refuse(reason: &str) -> Response {
    let page =
        format!("<!doctype html><html lang=es><meta charset=utf-8><title>Kento</title><p>{reason}");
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
