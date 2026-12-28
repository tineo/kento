//! La interfaz a través de su API, con un servidor de verdad.

#[allow(dead_code)]
#[path = "../../drive_sync/tests/drive/google.rs"]
mod google;

use std::{
    error::Error,
    fs,
    path::Path,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

use google::Google;
use kento_core::{
    Contributor, Doi, Extraction, Extractor, ExtractorError, ItemData, ItemType, Library, Proposal,
    Source,
};
use kento_drive_sync::DriveConfig;
use kento_web::{Options, Server};
use reqwest::{
    Method, StatusCode, Url,
    blocking::{Client, RequestBuilder},
    header::{HOST, LOCATION, ORIGIN, RANGE, SET_COOKIE},
    redirect::Policy,
};
use serde_json::{Value, json};
use tempfile::TempDir;
use tokio::sync::oneshot;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

/// El contenido del PDF decide lo que se averigua: el título, y si hay que esperar.
struct ByContent;

impl Extractor for ByContent {
    fn extract(&self, pdf: &Path) -> Result<Extraction, ExtractorError> {
        let content = fs::read_to_string(pdf)?;
        let title = content.trim_start_matches("%PDF-1.4 ").to_owned();
        if title.contains("lento") {
            thread::sleep(Duration::from_secs(2));
        }
        let from_pdf = ItemData {
            title: Some(title.to_uppercase()),
            ..ItemData::new(ItemType::Article)
        };
        let from_crossref = ItemData {
            title: Some(title.clone()),
            authors: vec![Contributor::literal("Ana Paz")?],
            doi: Doi::parse("10.1234/abc").ok(),
            ..ItemData::new(ItemType::Article)
        };
        Ok(Extraction {
            proposals: vec![
                Proposal {
                    source: Source::Crossref,
                    data: from_crossref,
                },
                Proposal {
                    source: Source::Pdf,
                    data: from_pdf,
                },
            ],
            text: format!("{title}: los relaves llevan mercurio"),
            warnings: vec!["OpenAlex está saturado".into()],
            incomplete: true,
        })
    }
}

/// La interfaz abierta sobre una biblioteca vacía, y alguien usándola.
struct Bench {
    folder: TempDir,
    entry: String,
    address: String,
    cookie: String,
    client: Client,
    stop: Option<oneshot::Sender<()>>,
    server: Option<thread::JoinHandle<()>>,
}

impl Bench {
    fn start() -> TestResult<Self> {
        Self::with(DriveConfig::default())
    }

    fn with(drive: DriveConfig) -> TestResult<Self> {
        let folder = tempfile::tempdir()?;
        let server = Server::bind(
            &folder.path().join("Kento"),
            Options {
                port: 0,
                extractor: Arc::new(ByContent),
                session_file: folder.path().join("sesion.json"),
                drive,
            },
        )?;
        let entry = server.url().to_owned();
        let address = entry.split("/?").next().ok_or("sin dirección")?.to_owned();
        let (stop, stopped) = oneshot::channel();
        let server = thread::spawn(move || {
            let _ = server.run_until(async {
                let _ = stopped.await;
            });
        });
        let client = Client::builder().redirect(Policy::none()).build()?;
        Ok(Self {
            folder,
            entry,
            address,
            cookie: String::new(),
            client,
            stop: Some(stop),
            server: Some(server),
        })
    }

    /// Como al abrir la dirección en el navegador.
    fn enter(mut self) -> TestResult<Self> {
        let response = self.client.get(&self.entry).send()?;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let cookie = response.headers()[SET_COOKIE].to_str()?;
        assert!(cookie.contains("; HttpOnly; SameSite=Strict"), "{cookie}");
        self.cookie = cookie.split(';').next().unwrap_or_default().to_owned();
        Ok(self)
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}{path}", self.address))
            .header("Cookie", &self.cookie)
            .header(ORIGIN, &self.address)
    }

    /// Pide algo que tiene que salir bien.
    fn ok(&self, request: RequestBuilder) -> TestResult<Value> {
        let response = request.send()?;
        let (status, body) = (response.status(), response.text()?);
        assert!(status.is_success(), "{status}: {body}");
        Ok(serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    fn get(&self, path: &str) -> TestResult<Value> {
        self.ok(self.request(Method::GET, path))
    }

    fn post(&self, path: &str) -> TestResult<Value> {
        self.ok(self.request(Method::POST, path))
    }

    fn put(&self, path: &str, value: Value) -> TestResult<Value> {
        self.ok(self.request(Method::PUT, path).json(&value))
    }

    /// Pide algo que no se puede, y devuelve el estado y la explicación.
    fn refused(&self, request: RequestBuilder) -> TestResult<(u16, String)> {
        let response = request.send()?;
        let status = response.status().as_u16();
        let body: Value = response.json()?;
        Ok((
            status,
            body["error"].as_str().unwrap_or_default().to_owned(),
        ))
    }

    fn add(&self, name: &str, title: &str) -> TestResult<Value> {
        let request = self
            .request(Method::POST, "/api/works")
            .query(&[("name", name)]);
        self.ok(request.body(format!("%PDF-1.4 {title}")))
    }

    /// Pide iniciar sesión en Google y devuelve la página donde se da permiso.
    fn sign_in(&self, credentials: &str) -> TestResult<String> {
        let request = self.request(Method::POST, "/api/drive/login");
        let answer = self.ok(request.body(credentials.to_owned()))?;
        Ok(answer["url"].as_str().ok_or("sin dirección")?.to_owned())
    }

    fn activity(&self) -> TestResult<Value> {
        Ok(self.get("/api/drive")?["activity"].clone())
    }

    /// Cómo acaba lo que Drive tiene en marcha.
    fn outcome(&self) -> TestResult<Value> {
        let start = Instant::now();
        loop {
            let activity = self.activity()?;
            let busy = activity["state"] == "working" || activity["state"] == "waiting";
            if !busy || start.elapsed() > Duration::from_secs(5) {
                return Ok(activity);
            }
            thread::sleep(Duration::from_millis(20));
        }
    }

    fn library(&self) -> TestResult<Library> {
        Ok(Library::open(&self.folder.path().join("Kento"))?)
    }
}

impl Drop for Bench {
    fn drop(&mut self) {
        drop(self.stop.take());
        if let Some(server) = self.server.take() {
            let _ = server.join();
        }
    }
}

fn field<'a>(work: &'a Value, name: &str) -> &'a Value {
    let fields = work["fields"].as_array().map_or(&[][..], Vec::as_slice);
    fields
        .iter()
        .find(|field| field["name"] == name)
        .unwrap_or(&Value::Null)
}

#[test]
fn only_whoever_opened_it_gets_in() -> TestResult {
    fn status(request: RequestBuilder) -> TestResult<u16> {
        Ok(request.send()?.status().as_u16())
    }
    let mut bench = Bench::start()?;
    for path in ["/", "/api/works", "/app.js", "/?clave=otra", "/files/1"] {
        let url = format!("{}{path}", bench.address);
        assert_eq!(status(bench.client.get(url))?, 403, "{path}");
    }

    bench = bench.enter()?;
    let bare = |path: &str| bench.client.get(format!("{}{path}", bench.address));
    // La clave de entrada ya no abre: hace falta la cookie.
    assert_eq!(status(bench.client.get(&bench.entry))?, 403);
    // Y no una cualquiera con el mismo nombre.
    let name = bench.cookie.split('=').next().unwrap_or_default();
    let forged = bare("/api/works").header("Cookie", format!("{name}=otra"));
    assert_eq!(status(forged)?, 403);
    let again = bench
        .client
        .get(&bench.entry)
        .header("Cookie", &bench.cookie)
        .send()?;
    assert_eq!(again.headers()[LOCATION], "/");
    let page = bench.request(Method::GET, "/").send()?;
    let policy = page.headers()["content-security-policy"]
        .to_str()?
        .to_owned();
    assert!(
        policy.contains("default-src 'none'") && !policy.contains("unsafe"),
        "{policy}"
    );
    assert!(page.text()?.contains("<title>Kento</title>"));

    // Una web que apunte su propio nombre a este equipo, y otra que mande algo a escondidas.
    let get = |host: &str| {
        bare("/api/works")
            .header("Cookie", &bench.cookie)
            .header(HOST, host)
    };
    assert_eq!(status(get("malo.example"))?, 403);
    let works = format!("{}/api/works?name=x.pdf", bench.address);
    let post = || {
        bench
            .client
            .post(&works)
            .header("Cookie", &bench.cookie)
            .body("%PDF-1.4 x")
    };
    assert_eq!(status(post())?, 403);
    for origin in ["https://malo.example", "http://127.0.0.1:1", "null"] {
        assert_eq!(status(post().header(ORIGIN, origin))?, 403, "{origin}");
    }
    assert_eq!(bench.get("/api/works")?, json!([]));
    Ok(())
}

#[test]
fn a_pdf_is_added_reviewed_and_confirmed() -> TestResult {
    let bench = Bench::start()?.enter()?;
    let added = bench.add("Tesis ñandú.pdf", "Relaves en Puno")?;
    let expected = json!({
        "id": 1, "duplicate": false, "incomplete": true, "warnings": ["OpenAlex está saturado"],
    });
    assert_eq!(added, expected);
    assert_eq!(
        bench.add("otro nombre.pdf", "Relaves en Puno")?["duplicate"],
        true
    );

    let works = bench.get("/api/works")?;
    let summary = json!([{
        "id": 1, "kind": "artículo", "confirmed": false, "title": "Relaves en Puno",
        "year": null, "authors": ["Ana Paz"], "author_count": 1,
    }]);
    assert_eq!(works, summary);
    let work = bench.get("/api/works/1")?;
    assert_eq!(work["files"][0]["name"], "Tesis ñandú.pdf");
    assert_eq!(
        work["unsplit_names"],
        json!([{"name": "Ana Paz", "options": ["Paz, Ana"]}])
    );
    let title = json!({
        "name": "title", "label": "título", "value": "Relaves en Puno", "sources": ["crossref"],
        "alternatives": [{"value": "RELAVES EN PUNO", "sources": ["pdf"]}], "missing": false,
    });
    assert_eq!(field(&work, "title"), &title);
    assert_eq!(field(&work, "date")["missing"], true);
    assert_eq!(
        work["fields"].as_array().map(Vec::len),
        Some(21),
        "también los vacíos"
    );

    let work = bench.put("/api/works/1/fields/title", json!({"source": "pdf"}))?;
    assert_eq!(work["title"], "RELAVES EN PUNO");
    let work = bench.put(
        "/api/works/1/fields/authors",
        json!({"value": "Paz, Ana\nOMS"}),
    )?;
    assert_eq!(work["authors"], json!(["Paz", "OMS"]));
    assert_eq!(work["author_count"], 2);
    let work = bench.put("/api/works/1/fields/date", json!({"value": "30/05/2021"}))?;
    assert_eq!(
        (&work["year"], &field(&work, "date")["sources"]),
        (&json!(2021), &json!([]))
    );
    assert_eq!(bench.post("/api/works/1/confirm")?["confirmed"], true);
    assert_eq!(bench.post("/api/works/1/reopen")?["confirmed"], false);
    assert_eq!(
        bench.post("/api/works/1/refresh")?["warnings"][0],
        "OpenAlex está saturado"
    );
    Ok(())
}

#[test]
fn mistakes_are_explained() -> TestResult {
    let bench = Bench::start()?.enter()?;
    bench.add("a.pdf", "Relaves en Puno")?;
    let put = |field: &str, value: Value| {
        let path = format!("/api/works/1/fields/{field}");
        bench.refused(bench.request(Method::PUT, &path).json(&value))
    };
    let (status, message) = put("date", json!({"value": "ayer"}))?;
    assert_eq!(status, 422);
    assert!(message.contains("2021-05-30"), "{message}");
    assert_eq!(put("color", json!({"value": "x"}))?.0, 404);
    assert_eq!(put("title", json!({"source": "google"}))?.0, 404);
    assert_eq!(put("volume", json!({"source": "pdf"}))?.0, 422);

    let (status, message) = bench.refused(bench.request(Method::GET, "/api/works/9"))?;
    assert_eq!((status, message.as_str()), (404, "no existe la obra 9"));
    assert_eq!(
        bench.refused(bench.request(Method::GET, "/files/9"))?.0,
        404
    );
    let junk = bench
        .request(Method::POST, "/api/works?name=x.pdf")
        .body("no es un PDF");
    let (status, message) = bench.refused(junk)?;
    assert_eq!(status, 422);
    assert!(message.contains("no es un PDF"), "{message}");
    assert_eq!(bench.get("/api/works")?.as_array().map(Vec::len), Some(1));
    Ok(())
}

/// El nombre del archivo llega del navegador: no puede elegir dónde se guarda.
#[test]
fn a_file_name_cannot_leave_the_library() -> TestResult {
    let bench = Bench::start()?.enter()?;
    for (n, name) in ["../../fuera.pdf", "/etc/fuera.pdf", "..", ""]
        .iter()
        .enumerate()
    {
        bench.add(name, &format!("obra {n}"))?;
    }
    let names: Vec<String> = bench
        .library()?
        .store()
        .files()?
        .into_iter()
        .map(|file| file.original_name)
        .collect();
    assert_eq!(
        names,
        ["fuera.pdf", "fuera.pdf", "sin nombre.pdf", "sin nombre.pdf"]
    );
    let mut left: Vec<_> = fs::read_dir(bench.folder.path())?
        .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
        .collect::<TestResult<_>>()?;
    left.sort();
    assert_eq!(left, ["Kento"], "algo se salió de su carpeta");
    let inside = fs::read_dir(bench.folder.path().join("Kento"))?;
    let temporary = inside
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().starts_with(".tmp"));
    assert_eq!(temporary.count(), 0, "quedaron temporales");
    Ok(())
}

#[test]
fn searching_shows_where_it_was_found() -> TestResult {
    let bench = Bench::start()?.enter()?;
    bench.add("a.pdf", "Lagunas de Puno")?;
    bench.add("b.pdf", "Volcanes de Arequipa")?;
    let hits = bench.get("/api/works?q=laguna%20MERCURIO")?;
    assert_eq!(hits.as_array().map(Vec::len), Some(1));
    let snippet = hits[0]["snippet"].as_array().ok_or("sin fragmento")?;
    assert!(
        snippet.iter().any(|part| part["matched"] == true),
        "{snippet:?}"
    );
    assert_eq!(
        bench.get("/api/works?q=%22%20*%20OR")?,
        json!([]),
        "signos sueltos"
    );
    Ok(())
}

#[test]
fn copies_are_joined_or_set_apart() -> TestResult {
    let bench = Bench::start()?.enter()?;
    for title in ["Preprint", "Publicado", "Otra cosa"] {
        bench.add(&format!("{title}.pdf"), title)?;
    }
    let pairs = bench.get("/api/duplicates")?;
    assert_eq!(
        pairs.as_array().map(Vec::len),
        Some(3),
        "las tres tienen el mismo DOI"
    );
    assert_eq!(pairs[0]["reasons"], json!(["mismo DOI"]));

    for other in [1, 2] {
        bench.post(&format!("/api/works/3/distinct/{other}"))?;
    }
    let pairs = bench.get("/api/duplicates")?;
    assert_eq!(
        (&pairs[0]["first"]["id"], &pairs[0]["second"]["id"]),
        (&json!(1), &json!(2))
    );
    assert_eq!(bench.get("/api/works/1")?["matches"][0]["work"]["id"], 2);
    let merged = bench.post("/api/works/2/merge/1")?;
    assert_eq!(
        (&merged["title"], merged["files"].as_array().map(Vec::len)),
        (&json!("Publicado"), Some(2))
    );
    assert_eq!(bench.get("/api/duplicates")?, json!([]));
    let itself = bench.refused(bench.request(Method::POST, "/api/works/2/merge/2"))?;
    assert_eq!(itself.0, 422);
    Ok(())
}

#[test]
fn a_work_is_removed_with_its_pdf() -> TestResult {
    let bench = Bench::start()?.enter()?;
    bench.add("a.pdf", "Relaves")?;
    bench.add("b.pdf", "Volcanes")?;
    let remove = || bench.request(Method::DELETE, "/api/works/1");
    bench.ok(remove())?;
    let left = bench.get("/api/works")?;
    assert_eq!(
        (left.as_array().map(Vec::len), &left[0]["id"]),
        (Some(1), &json!(2))
    );
    assert_eq!(
        bench.refused(bench.request(Method::GET, "/files/1"))?.0,
        404
    );
    let again = bench.refused(remove())?;
    assert_eq!(again, (404, "no existe la obra 1".to_owned()));
    Ok(())
}

#[test]
fn references_of_the_chosen_works_are_exported() -> TestResult {
    let bench = Bench::start()?.enter()?;
    bench.add("a.pdf", "Relaves")?;
    bench.add("b.pdf", "Volcanes de Puno")?;
    bench.put(
        "/api/works/2/fields/authors",
        json!({"value": "Ana Paz Soto"}),
    )?;
    let export = |works: &[i64], format: &str| {
        let body = json!({"works": works, "format": format});
        bench.request(Method::POST, "/api/export").json(&body)
    };
    let one = bench.ok(export(&[1], "bibtex"))?;
    let text = one["text"].as_str().unwrap_or_default();
    assert!(
        text.starts_with("@article{pazrelaves,\n  author = {Paz, Ana},\n"),
        "{text}"
    );
    assert_eq!(
        (&one["incomplete"], &one["unsplit"]),
        (&json!([1]), &json!([]))
    );

    let both = bench.ok(export(&[2, 1], "csl"))?;
    assert_eq!(both["unsplit"], json!([2]));
    let items: Value = serde_json::from_str(both["text"].as_str().unwrap_or_default())?;
    assert_eq!(
        (&items[0]["id"], &items[1]["id"]),
        (&json!("anavolcanes"), &json!("pazrelaves"))
    );

    let apa = bench.ok(export(&[1], "apa"))?;
    let apa: Value = serde_json::from_str(apa["text"].as_str().unwrap_or_default())?;
    assert_eq!(apa["works"][0]["names"], json!(["Paz"]));

    assert_eq!(bench.refused(export(&[9], "bibtex"))?.0, 404);
    assert_eq!(export(&[1], "word").send()?.status(), 422);
    Ok(())
}

/// Lo que hay que llevar a Google Docs: el código del panel y las obras.
#[test]
fn the_google_docs_panel_can_be_copied() -> TestResult {
    let bench = Bench::start()?.enter()?;
    let empty = bench.get("/api/google-docs")?;
    assert_eq!(empty["works"], r#"{"kento":1,"works":[]}"#);
    let code = empty["code"].as_str().unwrap_or_default();
    assert!(
        code.contains("@OnlyCurrentDoc"),
        "solo pide permiso para el documento"
    );
    assert!(
        code.contains("function onOpen()")
            && code.contains("const PANEL = String.raw`<!doctype html>")
    );

    bench.add("a.pdf", "Relaves")?;
    bench.add("b.pdf", "Volcanes de Puno")?;
    bench.post("/api/works/2/confirm")?;
    let copied = bench.get("/api/google-docs")?;
    let copied: Value = serde_json::from_str(copied["works"].as_str().unwrap_or_default())?;
    let works = copied["works"].as_array().ok_or("sin obras")?;
    let shown: Vec<_> = works
        .iter()
        .map(|work| (&work["title"], &work["draft"]))
        .collect();
    let expected = [("Relaves", true), ("Volcanes de Puno", false)];
    assert_eq!(json!(shown), json!(expected));
    // Cada una lleva su PDF como seña, para reconocerla en el documento.
    let code = |i: usize| works[i]["codes"][0].as_str().map(str::len);
    assert_eq!((code(0), code(1)), (Some(12), Some(12)));
    Ok(())
}

#[test]
fn the_pdf_can_be_read_in_parts() -> TestResult {
    let bench = Bench::start()?.enter()?;
    bench.add("Tesis ñandú.pdf", "Relaves")?;
    let whole = bench.request(Method::GET, "/files/1").send()?;
    assert_eq!(whole.headers()["content-type"], "application/pdf");
    let disposition = whole.headers()["content-disposition"].to_str()?.to_owned();
    assert!(
        disposition.starts_with("inline; filename*=UTF-8''Tesis%20%C3%B1"),
        "{disposition}"
    );
    assert_eq!(whole.text()?, "%PDF-1.4 Relaves");
    let part = bench
        .request(Method::GET, "/files/1")
        .header(RANGE, "bytes=9-")
        .send()?;
    assert_eq!(
        (part.status().as_u16(), part.text()?.as_str()),
        (206, "Relaves")
    );

    let library = bench.library()?;
    let file = library.store().files()?.remove(0);
    fs::remove_file(library.path_of(&file.relative_path))?;
    let gone = bench.refused(bench.request(Method::GET, "/files/1"))?;
    assert_eq!(gone, (404, "ese PDF no está en este equipo".to_owned()));
    assert_eq!(bench.get("/api/works/1")?["files"][0]["here"], false);
    Ok(())
}

/// Añadir un PDF puede tardar: mientras, lo demás tiene que responder.
#[test]
fn a_slow_pdf_does_not_block_the_rest() -> TestResult {
    let bench = Bench::start()?.enter()?;
    thread::scope(|scope| {
        let slow = scope.spawn(|| {
            bench
                .add("a.pdf", "muy lento")
                .map_err(|error| error.to_string())
        });
        thread::sleep(Duration::from_millis(300));
        let start = Instant::now();
        assert_eq!(bench.get("/api/works")?, json!([]));
        bench
            .library()?
            .store_mut()
            .create_item(&ItemData::new(ItemType::Book))?;
        assert!(
            start.elapsed() < Duration::from_secs(1),
            "{:?}",
            start.elapsed()
        );
        slow.join().map_err(|_| "falló")??;
        Ok(())
    })
}

/// Haciendo de navegador: alguien da permiso en esa página de Google.
fn allow(bench: &Bench, google: &Google, url: &str) -> TestResult {
    let url = Url::parse(url)?;
    let param = |name: &str| -> TestResult<String> {
        let mut pairs = url.query_pairs();
        let value = pairs.find_map(|(key, value)| (key == name).then(|| value.into_owned()));
        Ok(value.ok_or_else(|| format!("falta {name}"))?)
    };
    let redirect = param("redirect_uri")?;
    google.world().sign_in = Some((param("code_challenge")?, redirect.clone()));
    let back = format!("{redirect}/?state={}&code=codigo", param("state")?);
    assert!(bench.client.get(back).send()?.status().is_success());
    Ok(())
}

fn credentials(url: &str) -> String {
    let app = json!({"installed": {
        "client_id": "app",
        "client_secret": "secreto",
        "auth_uri": format!("{url}/auth"),
        "token_uri": format!("{url}/token"),
    }});
    app.to_string()
}

/// La sesión caduca, y hay quien cierra la pestaña antes de tiempo: siempre se puede volver a
/// entrar.
#[test]
fn one_can_always_sign_in_again() -> TestResult {
    let google = Google::start()?;
    let bench = Bench::with(google.config())?.enter()?;
    bench.add("a.pdf", "Relaves")?;
    let nothing = bench.refused(bench.request(Method::POST, "/api/drive/login"))?;
    let expected = "falta iniciar sesión en Google";
    assert_eq!((nothing.0, nothing.1.as_str()), (401, expected));

    let abandoned = bench.sign_in(&credentials(&google.url))?;
    let url = bench.sign_in(&credentials(&google.url))?;
    allow(&bench, &google, &abandoned)?;
    thread::sleep(Duration::from_millis(200));
    let waiting = json!({"state": "waiting", "url": url});
    assert_eq!(
        bench.activity()?,
        waiting,
        "el intento abandonado no cuenta"
    );
    assert_eq!(bench.get("/api/drive")?["signed_in"], false);
    allow(&bench, &google, &url)?;
    let done = |message: &str| json!({"state": "done", "message": message});
    assert_eq!(bench.outcome()?, done("Sesión iniciada"));
    assert_eq!(bench.get("/api/drive")?["signed_in"], true);
    bench.post("/api/drive/backup")?;
    assert_eq!(bench.outcome()?, done("1 PDF subido, metadata al día"));

    google.world().revoked = true;
    bench.post("/api/drive/backup")?;
    let message = "la sesión de Google caducó o se revocó: hay que volver a iniciarla";
    assert_eq!(
        bench.outcome()?,
        json!({"state": "failed", "message": message})
    );
    google.world().revoked = false;
    // Con las mismas credenciales: no hay que volver a elegir el archivo.
    allow(&bench, &google, &bench.sign_in("")?)?;
    assert_eq!(bench.outcome()?, done("Sesión iniciada"));
    bench.post("/api/drive/backup")?;
    let unchanged = "Ningún PDF nuevo que subir, metadata sin cambios";
    assert_eq!(bench.outcome()?, done(unchanged));
    Ok(())
}

/// Mientras se espera el permiso no se puede empezar otra cosa, salvo que se cancele.
#[test]
fn drive_does_one_thing_at_a_time() -> TestResult {
    let bench = Bench::start()?.enter()?;
    let url = bench.sign_in(&credentials("https://ejemplo.pe"))?;
    let start = "https://ejemplo.pe/auth?client_id=app";
    assert!(url.starts_with(start), "{url}");
    for other in ["/api/drive/backup", "/api/drive/download"] {
        let (status, message) = bench.refused(bench.request(Method::POST, other))?;
        let expected = (409, "ya hay algo en marcha con Google Drive");
        assert_eq!((status, message.as_str()), expected);
    }
    bench.ok(bench.request(Method::DELETE, "/api/drive/login"))?;
    assert_eq!(bench.activity()?, json!({"state": "idle"}));
    bench.post("/api/drive/backup")?;
    let message = "falta iniciar sesión en Google";
    assert_eq!(
        bench.outcome()?,
        json!({"state": "failed", "message": message})
    );
    // Cancelar no borra cómo acabó lo último.
    bench.ok(bench.request(Method::DELETE, "/api/drive/login"))?;
    assert_eq!(bench.activity()?["state"], "failed");
    Ok(())
}

#[test]
fn without_a_session_drive_says_what_is_missing() -> TestResult {
    let bench = Bench::start()?.enter()?;
    bench.add("a.pdf", "Relaves")?;
    let status = bench.get("/api/drive")?;
    let expected = json!({
        "signed_in": false, "files": 1, "pending": 1, "not_here": 0, "activity": {"state": "idle"},
    });
    assert_eq!(status, expected);
    let wrong = bench
        .request(Method::POST, "/api/drive/login")
        .body(r#"{"web": {}}"#);
    let (code, message) = bench.refused(wrong)?;
    assert_eq!(code, 422);
    assert!(message.contains("aplicación de escritorio"), "{message}");
    Ok(())
}
