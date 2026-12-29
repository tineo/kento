//! Por dónde se lleva las obras el panel de Google Docs.
//!
//! El panel vive en una web de Google, y lo único que puede hacer con este equipo es abrir una
//! ventana. Para que la encuentre, está siempre en el mismo puerto. Así que la puede abrir cualquier
//! web y, con Kento cerrado, ahí puede contestar otro usuario del equipo. Por eso:
//!
//! - Las obras van cifradas. La llave está solo en la biblioteca y en el código que se pega en el
//!   documento: quien se ponga en medio no puede leerlas ni cambiarlas.
//! - La ventana pregunta antes de dárselas a quien la abrió, porque ese código lo ve todo el que
//!   edita el documento.
//! - En ese puerto no hay nada más. Las pantallas de Kento están en otro, que cambia cada vez.

use std::{io, net::Ipv4Addr, sync::Arc, time::Duration};

use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, RandomizedNonceKey},
    error::Unspecified,
};
use axum::{
    Json, Router,
    extract::{RawQuery, Request, State},
    http::StatusCode,
    middleware::{self, Next},
    response::Response,
    routing::get,
};
use base64::{Engine, prelude::BASE64_STANDARD};
use kento_core::{ItemFilter, Library, ReviewStatus};
use serde::Serialize;
use tokio::{net::TcpListener, time::sleep};

use crate::{
    App,
    api::{self, Page, Result, Shared, page},
    error::Refusal,
    guard,
};

/// Cada cuánto se mira si el puerto está libre.
const RETRY: Duration = Duration::from_secs(2);

/// Atiende al panel. El puerto puede tenerlo otro Kento: en cuanto se cierre, sigue este.
pub(crate) async fn serve(app: Arc<App>) -> io::Result<()> {
    let listener = loop {
        match TcpListener::bind((Ipv4Addr::LOCALHOST, app.panel_port)).await {
            Ok(listener) => break listener,
            Err(_) => sleep(RETRY).await,
        }
    };
    axum::serve(listener, router(app)).await
}

fn router(app: Arc<App>) -> Router {
    Router::new()
        .route("/google-docs", get(|| page(WINDOW)))
        .route("/google-docs.js", get(|| page(SCRIPT)))
        .route("/style.css", get(|| page(api::STYLE)))
        .route("/google-docs/works", get(works))
        .layer(middleware::from_fn_with_state(Arc::clone(&app), check))
        .with_state(app)
}

const WINDOW: Page = (
    "text/html; charset=utf-8",
    include_str!("../assets/docs/window.html"),
);
const SCRIPT: Page = (
    "text/javascript; charset=utf-8",
    include_str!("../assets/docs/window.js"),
);

async fn check(State(app): Shared, request: Request, next: Next) -> Response {
    if !guard::is_called_by_name(request.headers(), app.panel_port) {
        return guard::closed();
    }
    guard::protect(next.run(request).await)
}

/// Lo que se puede llevar el panel.
#[derive(Serialize)]
struct Works {
    all: Sealed,
    confirmed: Sealed,
}

#[derive(Serialize)]
struct Sealed {
    /// Cuántas obras son.
    count: usize,
    /// Lo mismo que se copia para pegarlo en el panel, cifrado.
    sealed: String,
}

/// `ticket` es lo que el panel puso al azar en la dirección de la ventana.
async fn works(State(app): Shared, RawQuery(ticket): RawQuery) -> Result<Json<Works>> {
    api::with_library(app, |_, library| {
        let ticket = ticket.unwrap_or_default();
        let confirmed = ItemFilter {
            review_status: Some(ReviewStatus::Confirmed),
            ..ItemFilter::default()
        };
        Ok(Json(Works {
            all: sealed(library, &ItemFilter::default(), &ticket)?,
            confirmed: sealed(library, &confirmed, &ticket)?,
        }))
    })
    .await
}

fn sealed(library: &Library, filter: &ItemFilter, ticket: &str) -> Result<Sealed> {
    let (count, works) = api::works_for_docs(library, filter)?;
    let sealed = seal(&library.store().panel_key()?, ticket, works).map_err(|_| {
        let message = "no se pueden cifrar tus obras";
        Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    })?;
    Ok(Sealed { count, sealed })
}

/// Cifra unas obras para el panel, que lo deshace en `unseal`. Atadas a `ticket`, solo valen para
/// la vez que se pidieron: si no, quien se ponga en medio podría darle las de otro día.
fn seal(key: &[u8; 32], ticket: &str, works: String) -> std::result::Result<String, Unspecified> {
    let mut data = works.into_bytes();
    let key = RandomizedNonceKey::new(&AES_256_GCM, key)?;
    let nonce = key.seal_in_place_append_tag(Aad::from(ticket), &mut data)?;
    Ok(BASE64_STANDARD.encode([nonce.as_ref().as_slice(), &data].concat()))
}
