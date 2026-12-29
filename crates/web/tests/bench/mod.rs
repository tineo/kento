//! Un Kento de verdad, abierto sobre una biblioteca vacía, y alguien usándolo.

// Cada batería de pruebas usa una parte.
#![allow(dead_code)]

use std::{
    error::Error,
    fs,
    net::{Ipv4Addr, TcpListener},
    path::Path,
    process,
    sync::{
        Arc,
        atomic::{AtomicU16, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

use kento_core::{
    Contributor, Doi, Extraction, Extractor, ExtractorError, ItemData, ItemType, Library, Proposal,
    Source,
};
use kento_drive_sync::DriveConfig;
use kento_web::{Options, Server};
use reqwest::{
    Method, StatusCode, Url,
    blocking::{Client, RequestBuilder},
    header::{HOST, LOCATION, ORIGIN},
    redirect::Policy,
};
use serde_json::Value;
use tempfile::TempDir;
use tokio::sync::oneshot;

pub type TestResult<T = ()> = Result<T, Box<dyn Error>>;

/// Un puerto que no usa nadie. No es de los que reparte el sistema, que podría dárselo a otra prueba
/// antes de que lo coja Kento. Y si hay dos baterías a la vez, cada una tiene los suyos.
pub fn free_port() -> u16 {
    static USED: AtomicU16 = AtomicU16::new(0);
    let first = 20_000 + (process::id() % 100) as u16 * 100;
    loop {
        let port = first + USED.fetch_add(1, Ordering::Relaxed);
        if TcpListener::bind((Ipv4Addr::LOCALHOST, port)).is_ok() {
            return port;
        }
    }
}

/// Va a una dirección como un navegador: sabe que los nombres acabados en `.localhost` son este
/// equipo.
pub fn visit(client: &Client, address: &str) -> TestResult<RequestBuilder> {
    let mut url = Url::parse(address)?;
    let name = url.authority().to_owned();
    url.set_host(Some("127.0.0.1"))?;
    Ok(client.get(url).header(HOST, name))
}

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

pub struct Bench {
    pub folder: TempDir,
    /// La que se abre en el navegador.
    pub entry: String,
    /// La que sale en la terminal.
    pub url: String,
    pub address: String,
    /// Debajo de qué dirección está todo, una vez dentro.
    pub home: String,
    /// El puerto donde busca a Kento el panel de Google Docs.
    pub door: u16,
    pub client: Client,
    stop: Option<oneshot::Sender<()>>,
    server: Option<thread::JoinHandle<()>>,
}

impl Bench {
    pub fn start() -> TestResult<Self> {
        Self::with(DriveConfig::default(), free_port())
    }

    pub fn with(drive: DriveConfig, panel_port: u16) -> TestResult<Self> {
        let folder = tempfile::tempdir()?;
        let server = Server::bind(
            &folder.path().join("Kento"),
            Options {
                port: 0,
                panel_port,
                extractor: Arc::new(ByContent),
                session_file: folder.path().join("sesion.json"),
                drive,
            },
        )?;
        let (entry, url) = (server.entry_url(), server.url());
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
            url,
            address,
            home: String::new(),
            door: panel_port,
            client,
            stop: Some(stop),
            server: Some(server),
        })
    }

    /// Como al abrir la dirección en el navegador.
    pub fn enter(mut self) -> TestResult<Self> {
        let response = self.client.get(&self.entry).send()?;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let home = response.headers()[LOCATION].to_str()?;
        self.home = home.trim_end_matches('/').to_owned();
        Ok(self)
    }

    pub fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.client
            .request(method, format!("{}{}{path}", self.address, self.home))
            .header(ORIGIN, &self.address)
    }

    /// Pide algo en la puerta del panel, que se abrió con ese nombre.
    pub fn knock(&self, name: &str, path: &str) -> TestResult<RequestBuilder> {
        visit(&self.client, &format!("http://{name}:{}{path}", self.door))
    }

    /// Espera a que atienda al panel, que es un instante.
    pub fn wait_for_the_door(&self) -> TestResult {
        let start = Instant::now();
        while let Err(error) = self.knock("hoy.localhost", "/google-docs")?.send() {
            if start.elapsed() > Duration::from_secs(10) {
                return Err(error.into());
            }
            thread::sleep(Duration::from_millis(20));
        }
        Ok(())
    }

    /// El código del panel, para pegarlo en un documento.
    pub fn panel(&self) -> TestResult<String> {
        let answer = self.get("/api/google-docs")?;
        Ok(answer["code"].as_str().ok_or("sin código")?.to_owned())
    }

    /// Pide algo que tiene que salir bien.
    pub fn ok(&self, request: RequestBuilder) -> TestResult<Value> {
        let response = request.send()?;
        let (status, body) = (response.status(), response.text()?);
        assert!(status.is_success(), "{status}: {body}");
        Ok(serde_json::from_str(&body).unwrap_or(Value::Null))
    }

    pub fn get(&self, path: &str) -> TestResult<Value> {
        self.ok(self.request(Method::GET, path))
    }

    pub fn post(&self, path: &str) -> TestResult<Value> {
        self.ok(self.request(Method::POST, path))
    }

    pub fn put(&self, path: &str, value: Value) -> TestResult<Value> {
        self.ok(self.request(Method::PUT, path).json(&value))
    }

    /// Pide algo que no se puede, y devuelve el estado y la explicación.
    pub fn refused(&self, request: RequestBuilder) -> TestResult<(u16, String)> {
        let response = request.send()?;
        let status = response.status().as_u16();
        let body: Value = response.json()?;
        Ok((
            status,
            body["error"].as_str().unwrap_or_default().to_owned(),
        ))
    }

    pub fn add(&self, name: &str, title: &str) -> TestResult<Value> {
        let request = self
            .request(Method::POST, "/api/works")
            .query(&[("name", name)]);
        self.ok(request.body(format!("%PDF-1.4 {title}")))
    }

    pub fn library(&self) -> TestResult<Library> {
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
