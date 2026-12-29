//! Por dónde se lleva las obras el panel de Google Docs.
//!
//! El panel vive en una web de Google, y lo único que puede hacer con este equipo es abrir una
//! ventana. Para que la encuentre, está siempre en el mismo puerto. Así que la puede abrir cualquier
//! web y, con Kento cerrado, ahí puede contestar otro usuario del equipo. Por eso:
//!
//! - Las obras van cifradas. La llave está solo en la biblioteca y en el código que se pega en el
//!   documento: quien se ponga en medio no puede leerlas ni cambiarlas.
//! - La ventana pregunta antes de dárselas a quien la abrió, porque ese código lo ve todo el que
//!   puede abrir el documento. Eso frena a las webs, no a otro programa del equipo que lo tenga.
//! - Cada ventana tiene su nombre, que el panel saca al azar: `http://<nombre>.localhost:5686`. Para
//!   el navegador es una web nueva, donde no hay nada de lo que dejara quien contestó antes ahí.
//! - En ese puerto no hay nada más. Las pantallas de Kento están en otro, que cambia cada vez.

use std::{
    io,
    net::{Ipv4Addr, Ipv6Addr},
    sync::Arc,
    time::Duration,
};

use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, RandomizedNonceKey},
    error::Unspecified,
};
use axum::{
    Json, Router,
    extract::{Request, State},
    http::{HeaderMap, StatusCode, header},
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
    let (first, second) = loop {
        match listen(app.panel_port).await {
            Ok(listeners) => break listeners,
            Err(_) => sleep(RETRY).await,
        }
    };
    let router = router(app);
    let Some(second) = second else {
        return axum::serve(first, router).await;
    };
    let first = axum::serve(first, router.clone()).into_future();
    let second = axum::serve(second, router).into_future();
    tokio::try_join!(first, second).map(drop)
}

/// Ocupa el puerto en las dos direcciones con las que un equipo se llama a sí mismo, si las tiene. Un
/// navegador puede ir a cualquiera, y en la que quedara libre podría ponerse otro.
async fn listen(port: u16) -> io::Result<(TcpListener, Option<TcpListener>)> {
    let first = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    match TcpListener::bind((Ipv6Addr::LOCALHOST, port)).await {
        Ok(second) => Ok((first, Some(second))),
        Err(error) if error.kind() == io::ErrorKind::AddrInUse => Err(error),
        Err(_) => Ok((first, None)),
    }
}

fn router(app: Arc<App>) -> Router {
    Router::new()
        .route(WINDOW_PATH, get(|| page(WINDOW)))
        .route("/google-docs.js", get(|| page(SCRIPT)))
        .route("/style.css", get(|| page(api::STYLE)))
        .route("/google-docs/works", get(works))
        .layer(middleware::from_fn_with_state(Arc::clone(&app), check))
        .with_state(app)
}

const WINDOW_PATH: &str = "/google-docs";
const WINDOW: Page = (
    "text/html; charset=utf-8",
    include_str!("../assets/docs/window.html"),
);
const SCRIPT: Page = (
    "text/javascript; charset=utf-8",
    include_str!("../assets/docs/window.js"),
);

async fn check(State(app): Shared, request: Request, next: Next) -> Response {
    let headers = request.headers();
    // La ventana la puede abrir cualquier web, pero lo que lleva dentro solo lo pide ella. Los
    // navegadores dicen de dónde viene cada petición.
    let from = headers.get("sec-fetch-site");
    let is_from_another_web = from.is_some_and(|from| from != "same-origin");
    let opens_the_window = request.uri().path() == WINDOW_PATH;
    if window(headers, app.panel_port).is_none() || (is_from_another_web && !opens_the_window) {
        return guard::closed();
    }
    guard::protect(next.run(request).await)
}

/// La web de la ventana, como la conoce el panel: `http://<nombre>.localhost:5686`.
fn window(headers: &HeaderMap, port: u16) -> Option<String> {
    let host = headers.get(header::HOST)?.to_str().ok()?;
    let is_a_window = host.ends_with(&format!(".localhost:{port}"));
    is_a_window.then(|| format!("http://{host}"))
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

async fn works(State(app): Shared, headers: HeaderMap) -> Result<Json<Works>> {
    let window = window(&headers, app.panel_port).unwrap_or_default();
    let works = api::with_library(app, move |_, library| {
        let confirmed = ItemFilter {
            review_status: Some(ReviewStatus::Confirmed),
            ..ItemFilter::default()
        };
        Ok(Json(Works {
            all: sealed(library, &ItemFilter::default(), &window)?,
            confirmed: sealed(library, &confirmed, &window)?,
        }))
    });
    works.await.map_err(unreadable)
}

/// No da el motivo, que dice dónde está la biblioteca: aquí puede preguntar cualquier programa del
/// equipo. En Kento sí sale.
fn unreadable<E>(_: E) -> Refusal {
    let message = "no se pueden leer tus obras";
    Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, message)
}

fn sealed(library: &Library, filter: &ItemFilter, window: &str) -> Result<Sealed> {
    let (count, works) = api::works_for_docs(library, filter)?;
    let sealed = seal(&library.store().panel_key()?, window, works).map_err(unreadable)?;
    Ok(Sealed { count, sealed })
}

/// Cifra unas obras para el panel, que lo deshace en `unseal`. Solo valen para la ventana que las
/// pidió: si no, quien se ponga en medio podría darle las de otro día.
fn seal(key: &[u8; 32], window: &str, works: String) -> std::result::Result<String, Unspecified> {
    let mut data = works.into_bytes();
    let key = RandomizedNonceKey::new(&AES_256_GCM, key)?;
    let nonce = key.seal_in_place_append_tag(Aad::from(window), &mut data)?;
    Ok(BASE64_STANDARD.encode([nonce.as_ref().as_slice(), &data].concat()))
}
