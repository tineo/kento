//! Las direcciones que atiende el servidor.

use std::{fs::File, io::Write, path::Path as FilePath, sync::Arc};

use axum::{
    Json, Router,
    body::{Body, Bytes},
    extract::{Path, Query, Request, State},
    http::{HeaderValue, StatusCode, header},
    middleware,
    response::{IntoResponse, Response},
    routing::{get, post, put},
};
use base64::{Engine, prelude::BASE64_STANDARD};
use http_body_util::BodyExt;
use kento_core::{Field, FileId, Ingested, ItemFilter, ItemId, Library, Source, StoreError};
use kento_export::Format;
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use serde::{Deserialize, Serialize};
use tokio::task::spawn_blocking;
use tower::ServiceExt;
use tower_http::services::ServeFile;

use crate::{
    App, DOCS_PANEL, drive,
    error::Refusal,
    guard,
    views::{Info, Pair, Work, WorkDetail},
};

pub(crate) type Result<T> = std::result::Result<T, Refusal>;
pub(crate) type Shared = State<Arc<App>>;

/// Cuántos resultados de una búsqueda se mandan.
const HITS: u32 = 100;

pub(crate) fn router(app: Arc<App>) -> Router {
    let inside = Router::new()
        .route("/", get(|| page(INDEX)))
        .route("/app.js", get(|| page(SCRIPT)))
        .route("/style.css", get(|| page(STYLE)))
        .route("/icon.svg", get(|| page(ICON)))
        .route("/files/{id}", get(pdf))
        .route("/api/info", get(info))
        .route("/api/works", get(works).post(add))
        .route("/api/works/{id}", get(work).delete(remove))
        .route("/api/works/{id}/fields/{field}", put(set_field))
        .route("/api/works/{id}/confirm", post(confirm))
        .route("/api/works/{id}/reopen", post(reopen))
        .route("/api/works/{id}/refresh", post(refresh))
        .route("/api/works/{id}/merge/{other}", post(merge))
        .route("/api/works/{id}/distinct/{other}", post(distinct))
        .route("/api/duplicates", get(duplicates))
        .route("/api/export", post(export))
        .route("/api/google-docs", get(google_docs))
        .route("/api/drive", get(drive::status))
        .route(
            "/api/drive/login",
            post(drive::login).delete(drive::cancel_login),
        )
        .route("/api/drive/backup", post(drive::backup))
        .route("/api/drive/download", post(drive::download));
    Router::new()
        .nest(app.guard.home(), inside)
        .layer(middleware::from_fn_with_state(
            Arc::clone(&app),
            guard::check,
        ))
        .with_state(app)
}

pub(crate) type Page = (&'static str, &'static str);

const INDEX: Page = (
    "text/html; charset=utf-8",
    include_str!("../assets/index.html"),
);
const SCRIPT: Page = (
    "text/javascript; charset=utf-8",
    include_str!("../assets/app.js"),
);
pub(crate) const STYLE: Page = (
    "text/css; charset=utf-8",
    include_str!("../assets/style.css"),
);
const ICON: Page = ("image/svg+xml", include_str!("../assets/icon.svg"));

pub(crate) async fn page((kind, content): Page) -> impl IntoResponse {
    ([(header::CONTENT_TYPE, kind)], content)
}

/// Hace algo con la biblioteca fuera del hilo que atiende. Cada petición abre la suya: así
/// añadir un PDF, que tarda, no detiene a las demás.
pub(crate) async fn with_library<T: Send + 'static>(
    app: Arc<App>,
    action: impl FnOnce(&App, &mut Library) -> Result<T> + Send + 'static,
) -> Result<T> {
    let done = spawn_blocking(move || action(&app, &mut Library::open(&app.root)?));
    done.await.map_err(|_| {
        let message = "algo falló por dentro; vuelve a intentarlo";
        Refusal::new(StatusCode::INTERNAL_SERVER_ERROR, message)
    })?
}

async fn info(State(app): Shared) -> Json<Info> {
    let folder = app.root.canonicalize().unwrap_or_else(|_| app.root.clone());
    Json(Info::new(folder.display().to_string()))
}

#[derive(Deserialize)]
struct Search {
    #[serde(default)]
    q: String,
}

/// Todas las obras, o las que tengan lo que se busca.
async fn works(State(app): Shared, Query(search): Query<Search>) -> Result<Json<Vec<Work>>> {
    with_library(app, move |_, library| {
        let store = library.store();
        Ok(if search.q.trim().is_empty() {
            let items = store.list_items(&ItemFilter::default())?;
            items.into_iter().map(Into::into).collect()
        } else {
            let hits = store.search(&search.q, HITS)?;
            hits.into_iter().map(Into::into).collect()
        })
    })
    .await
    .map(Json)
}

fn detail(library: &Library, item: ItemId) -> Result<Json<WorkDetail>> {
    let review = library.store().review(item)?;
    let review = review.ok_or(StoreError::ItemNotFound(item))?;
    Ok(Json(WorkDetail::new(review, library)))
}

async fn work(State(app): Shared, Path(id): Path<i64>) -> Result<Json<WorkDetail>> {
    with_library(app, move |_, library| detail(library, ItemId(id))).await
}

#[derive(Deserialize)]
struct Named {
    name: String,
}

#[derive(Serialize)]
struct Added {
    id: i64,
    /// Si ese mismo PDF ya estaba.
    duplicate: bool,
    warnings: Vec<String>,
    incomplete: bool,
}

/// Añade el PDF que llega en el cuerpo de la petición.
async fn add(
    State(app): Shared,
    Query(Named { name }): Query<Named>,
    body: Body,
) -> Result<Json<Added>> {
    let folder = tempfile::tempdir_in(&app.root)?;
    // Del nombre solo vale lo último: no puede salirse de la carpeta.
    let name = FilePath::new(&name).file_name();
    let name = name.unwrap_or("sin nombre.pdf".as_ref()).to_owned();
    receive(body, &folder.path().join(&name)).await?;
    with_library(app, move |app, library| {
        let ingested = library.ingest(&folder.path().join(name), &*app.extractor)?;
        Ok(Json(match ingested {
            Ingested::Added {
                item,
                warnings,
                incomplete,
                ..
            } => Added {
                id: item.0,
                duplicate: false,
                warnings,
                incomplete,
            },
            Ingested::Duplicate(file) => Added {
                id: file.item_id.0,
                duplicate: true,
                warnings: Vec::new(),
                incomplete: false,
            },
        }))
    })
    .await
}

/// Va guardando lo que llega, sin tenerlo entero en la memoria.
async fn receive(mut body: Body, to: &FilePath) -> Result<()> {
    let mut file = File::create(to)?;
    while let Some(frame) = body.frame().await {
        let cut = |_| Refusal::new(StatusCode::BAD_REQUEST, "el PDF no llegó entero");
        if let Ok(data) = frame.map_err(cut)?.into_data() {
            file.write_all(&data)?;
        }
    }
    Ok(())
}

/// Un dato nuevo: escrito a mano o elegido de lo que dice una fuente.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum NewValue {
    Value(String),
    Source(String),
}

async fn set_field(
    State(app): Shared,
    Path((id, field)): Path<(i64, String)>,
    Json(new): Json<NewValue>,
) -> Result<Json<WorkDetail>> {
    let unknown = |what: &str| Refusal::new(StatusCode::NOT_FOUND, format!("no existe {what}"));
    let field = Field::parse(&field).ok_or_else(|| unknown("ese dato"))?;
    with_library(app, move |_, library| {
        let store = library.store_mut();
        match new {
            NewValue::Value(text) => store.edit_item(ItemId(id), field, &text)?,
            NewValue::Source(source) => {
                let source = Source::parse(&source).ok_or_else(|| unknown("esa fuente"))?;
                store.use_proposal(ItemId(id), field, source)?;
            }
        }
        detail(library, ItemId(id))
    })
    .await
}

async fn confirm(State(app): Shared, Path(id): Path<i64>) -> Result<Json<WorkDetail>> {
    with_library(app, move |_, library| {
        library.store_mut().confirm_item(ItemId(id))?;
        detail(library, ItemId(id))
    })
    .await
}

async fn reopen(State(app): Shared, Path(id): Path<i64>) -> Result<Json<WorkDetail>> {
    with_library(app, move |_, library| {
        library.store_mut().reopen_item(ItemId(id))?;
        detail(library, ItemId(id))
    })
    .await
}

#[derive(Serialize)]
struct Refreshed {
    warnings: Vec<String>,
}

/// Vuelve a preguntar a los servicios.
async fn refresh(State(app): Shared, Path(id): Path<i64>) -> Result<Json<Refreshed>> {
    with_library(app, move |app, library| {
        let refreshed = library.refresh(ItemId(id), &*app.extractor)?;
        Ok(Json(Refreshed {
            warnings: refreshed.warnings,
        }))
    })
    .await
}

/// Borra una obra, con su PDF.
async fn remove(State(app): Shared, Path(id): Path<i64>) -> Result<StatusCode> {
    with_library(app, move |_, library| {
        library.remove(ItemId(id))?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

#[derive(Deserialize)]
struct Chosen {
    works: Vec<i64>,
    format: FormatName,
}

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
enum FormatName {
    Bibtex,
    Csl,
    Apa,
}

#[derive(Serialize)]
struct References {
    text: String,
    /// Las obras a las que les falta algún dato para citarlas.
    incomplete: Vec<i64>,
    /// Las que tienen nombres sin separar del apellido.
    unsplit: Vec<i64>,
}

/// Las referencias de esas obras, para guardarlas o copiarlas.
async fn export(State(app): Shared, Json(chosen): Json<Chosen>) -> Result<Json<References>> {
    let format = match chosen.format {
        FormatName::Bibtex => Format::Bibtex,
        FormatName::Csl => Format::CslJson,
        FormatName::Apa => Format::Apa,
    };
    let works: Vec<ItemId> = chosen.works.into_iter().map(ItemId).collect();
    let numbers = |items: Vec<ItemId>| items.into_iter().map(|item| item.0).collect();
    with_library(app, move |_, library| {
        let exported = kento_export::export(library.store(), &works, format)?;
        Ok(Json(References {
            text: exported.text,
            incomplete: numbers(exported.incomplete),
            unsplit: numbers(exported.unsplit),
        }))
    })
    .await
}

#[derive(Serialize)]
struct DocsPanel {
    /// El código que se pega en el documento.
    code: String,
    /// Las obras que se llevan al panel, en el JSON que entiende.
    works: String,
}

async fn google_docs(State(app): Shared) -> Result<Json<DocsPanel>> {
    with_library(app, |app, library| {
        let key = BASE64_STANDARD.encode(library.store().panel_key()?);
        let (_, works) = works_for_docs(library, &ItemFilter::default())?;
        let code = DOCS_PANEL
            .replace("{puerto}", &app.panel_port.to_string())
            .replace("{llave}", &key);
        Ok(Json(DocsPanel { code, works }))
    })
    .await
}

/// Cuántas son, y ellas en el JSON que entiende el panel.
pub(crate) fn works_for_docs(library: &Library, filter: &ItemFilter) -> Result<(usize, String)> {
    let items = library.store().list_items(filter)?;
    let items: Vec<ItemId> = items.into_iter().map(|item| item.id).collect();
    let works = kento_export::export(library.store(), &items, Format::Apa)?.text;
    Ok((items.len(), works))
}

async fn duplicates(State(app): Shared) -> Result<Json<Vec<Pair>>> {
    with_library(app, |_, library| {
        let pairs = library.store().duplicates()?;
        Ok(Json(pairs.into_iter().map(Into::into).collect()))
    })
    .await
}

/// Une las dos en la primera.
async fn merge(
    State(app): Shared,
    Path((id, other)): Path<(i64, i64)>,
) -> Result<Json<WorkDetail>> {
    with_library(app, move |_, library| {
        library.store_mut().merge_items(ItemId(id), ItemId(other))?;
        detail(library, ItemId(id))
    })
    .await
}

async fn distinct(State(app): Shared, Path((id, other)): Path<(i64, i64)>) -> Result<StatusCode> {
    with_library(app, move |_, library| {
        library
            .store_mut()
            .mark_distinct(ItemId(id), ItemId(other))?;
        Ok(StatusCode::NO_CONTENT)
    })
    .await
}

/// El PDF, para verlo en el navegador.
async fn pdf(State(app): Shared, Path(id): Path<i64>, request: Request) -> Result<Response> {
    let (path, name) = with_library(app, move |_, library| {
        let file = library.store().file(FileId(id))?;
        let path = library.path_of(&file.relative_path);
        if path.exists() {
            Ok((path, file.original_name))
        } else {
            let message = "ese PDF no está en este equipo";
            Err(Refusal::new(StatusCode::NOT_FOUND, message))
        }
    })
    .await?;
    let Ok(served) = ServeFile::new(path).oneshot(request).await;
    let mut response = served.map(Body::new);
    let name = utf8_percent_encode(&name, NON_ALPHANUMERIC);
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/pdf"),
    );
    if let Ok(name) = HeaderValue::from_str(&format!("inline; filename*=UTF-8''{name}")) {
        headers.insert(header::CONTENT_DISPOSITION, name);
    }
    // Lo muestra el visor del navegador, que necesita más permisos que las pantallas. Un PDF
    // no se interpreta como página, así que no gana ninguno sobre ellas.
    headers.insert(
        header::CONTENT_SECURITY_POLICY,
        HeaderValue::from_static("frame-ancestors 'self'"),
    );
    Ok(response)
}

/// El cuerpo de una petición corta, como texto.
pub(crate) fn as_text(body: &Bytes) -> Result<&str> {
    let unreadable = |_| Refusal::new(StatusCode::BAD_REQUEST, "no se entiende lo que llegó");
    std::str::from_utf8(body).map_err(unreadable)
}
