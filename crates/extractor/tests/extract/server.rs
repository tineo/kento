//! Un servidor local que hace de Crossref, OpenAlex y arXiv.

use std::{
    io::{self, BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex, PoisonError},
    thread,
    time::Duration,
};

use kento_extractor::{Services, ServicesConfig};

use crate::TestResult;

/// Un trozo de la dirección, y el estado y el cuerpo con que se responde. Si hay
/// varias para la misma dirección, se usan por orden y la última se repite.
pub type Route = (&'static str, u16, String);

pub struct Server {
    url: String,
    requests: Arc<Mutex<Vec<String>>>,
}

impl Server {
    /// Lo que no esté en `routes` responde 404.
    pub fn start(routes: Vec<Route>) -> TestResult<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}", listener.local_addr()?);
        let requests = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&requests);
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = answer(stream, &routes, &log);
            }
        });
        Ok(Self { url, requests })
    }

    pub fn config(&self) -> ServicesConfig {
        ServicesConfig {
            timeout: Duration::from_secs(5),
            retry_pause: Duration::ZERO,
            crossref_url: format!("{}/crossref", self.url),
            openalex_url: format!("{}/openalex", self.url),
            arxiv_url: format!("{}/arxiv", self.url),
            ..ServicesConfig::default()
        }
    }

    pub fn services(&self) -> TestResult<Services> {
        Ok(Services::new(self.config())?)
    }

    /// Las peticiones recibidas, con sus cabeceras.
    pub fn requests(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

fn answer(mut stream: TcpStream, routes: &[Route], log: &Mutex<Vec<String>>) -> io::Result<()> {
    let mut request = String::new();
    let mut reader = BufReader::new(stream.try_clone()?);
    while !request.ends_with("\r\n\r\n") && reader.read_line(&mut request)? > 0 {}
    let path = request.split(' ').nth(1).unwrap_or_default().to_owned();
    let mut log = log.lock().unwrap_or_else(PoisonError::into_inner);
    let earlier = log.iter().filter(|request| request.contains(&path)).count();
    log.push(request);
    drop(log);

    let matching: Vec<&Route> = routes
        .iter()
        .filter(|(fragment, ..)| path.contains(fragment))
        .collect();
    let route = matching.get(earlier).or(matching.last());
    let (status, body) = route.map_or((404, "Resource not found."), |(_, status, body)| {
        (*status, body)
    });
    write!(
        stream,
        "HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

/// Una respuesta de Crossref con esos campos.
pub fn crossref(message: serde_json::Value) -> String {
    serde_json::json!({"status": "ok", "message-type": "work", "message": message}).to_string()
}

/// Una respuesta de arXiv con un artículo.
pub fn arxiv(id: &str, title: &str, extra: &str) -> String {
    format!(
        r#"<feed xmlns="http://www.w3.org/2005/Atom" xmlns:arxiv="http://arxiv.org/schemas/atom">
             <entry><id>http://arxiv.org/abs/{id}</id><title>{title}</title>
             <summary>Resumen de arXiv.</summary><published>2017-06-12T17:57:34Z</published>
             <author><name>Ana Paz</name></author>{extra}</entry></feed>"#
    )
}
