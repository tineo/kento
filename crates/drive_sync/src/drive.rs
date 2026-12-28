//! Las peticiones a la API de Google Drive.
//!
//! Todas se pueden repetir sin miedo: las que crean algo llevan ya puesto su id, y Drive
//! rechaza la segunda en vez de crear otra copia.

use std::{
    collections::HashMap,
    fs::File,
    io::{Read, Seek, SeekFrom, Write},
    path::Path,
    sync::{Mutex, MutexGuard, PoisonError},
    thread,
    time::{Duration, Instant},
};

use chrono::{DateTime, Utc};
use kento_core::Sha256;
use reqwest::{
    StatusCode,
    blocking::{Client, RequestBuilder, Response},
    header::{CONTENT_RANGE, LOCATION, RANGE},
    redirect::Policy,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use tempfile::NamedTempFile;

use crate::{DriveError, Session};

/// Cómo conectarse a Drive. Los valores por defecto sirven tal cual.
#[derive(Debug, Clone)]
pub struct DriveConfig {
    pub timeout: Duration,
    /// De cuántos bytes es cada trozo en que se sube un archivo. Drive solo los admite
    /// múltiplos de 256 KiB, así que se redondea hacia arriba.
    pub chunk_size: usize,
    /// Cuánto puede tardar en subir un trozo.
    pub chunk_timeout: Duration,
    /// Cuánto esperar para repetir una petición que falló. Se duplica en cada intento.
    pub retry_pause: Duration,
    pub api_url: String,
}

impl Default for DriveConfig {
    fn default() -> Self {
        Self {
            timeout: Duration::from_secs(30),
            chunk_size: 8 * 1024 * 1024,
            chunk_timeout: Duration::from_secs(5 * 60),
            retry_pause: Duration::from_secs(1),
            api_url: "https://www.googleapis.com".to_owned(),
        }
    }
}

/// Cuántas veces seguidas intentar algo que falla. Con las pausas suman medio minuto.
const TRIES: u32 = 6;

const CHUNK_UNIT: usize = 256 * 1024;

/// Lo que hay que saber de cada archivo. Drive solo manda los campos que se le piden.
const FIELDS: &str = "id,name,trashed,size,sha256Checksum,modifiedTime,appProperties";

/// Una sesión abierta con Google Drive.
pub struct Drive {
    client: Client,
    config: DriveConfig,
    session: Session,
    access: Mutex<Option<Access>>,
    ids: Mutex<Vec<String>>,
}

/// La llave de cada petición. Vale una hora y se renueva con la sesión.
struct Access {
    token: String,
    expires: Instant,
}

/// Un archivo o una carpeta de Kento en Drive.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RemoteFile {
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub trashed: bool,
    /// Un número, que Drive manda como texto. Las carpetas no tienen.
    size: Option<String>,
    sha256_checksum: Option<String>,
    pub modified_time: DateTime<Utc>,
    #[serde(default)]
    app_properties: HashMap<String, String>,
}

impl RemoteFile {
    pub fn size(&self) -> Option<u64> {
        self.size.as_deref()?.parse().ok()
    }

    /// La huella que calcula Drive con lo que recibió. A unos pocos archivos no se la pone:
    /// de esos vale la que anotó Kento al subirlos. Las carpetas no tienen ninguna.
    pub fn sha256(&self) -> Option<Sha256> {
        let noted = self.app_properties.get(SHA256);
        Sha256::parse(self.sha256_checksum.as_ref().or(noted)?).ok()
    }

    /// Lo que está en la papelera no cuenta: Drive lo borra a los 30 días.
    pub fn holds(&self, content: Sha256) -> bool {
        !self.trashed && self.sha256() == Some(content)
    }

    pub fn is(&self, kind: Kind) -> bool {
        self.app_properties.get(KIND).map(String::as_str) == Some(kind.as_str())
    }
}

/// Propiedades de cada archivo que solo ve Kento: qué es, y la huella de su contenido. No
/// van en el nombre, porque el nombre lo puede cambiar cualquiera.
const KIND: &str = "kento";
const SHA256: &str = "sha256";

/// Qué es cada cosa que guarda Kento.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Folder,
    Database,
    Pdf,
}

impl Kind {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Folder => "folder",
            Self::Database => "database",
            Self::Pdf => "pdf",
        }
    }

    const fn mime_type(self) -> &'static str {
        match self {
            Self::Folder => "application/vnd.google-apps.folder",
            Self::Database => "application/gzip",
            Self::Pdf => "application/pdf",
        }
    }
}

/// Adónde va lo que se sube.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Target<'a> {
    New {
        id: &'a str,
        kind: Kind,
        name: &'a str,
        folder: &'a str,
    },
    /// Una versión nueva de algo que ya está. Drive guarda la anterior 30 días.
    Replace { id: &'a str },
}

/// Cómo va una subida, según Drive.
enum Step {
    Received {
        bytes: u64,
        /// La dirección para seguir, si ya no es la misma.
        next: Option<String>,
    },
    Done(RemoteFile),
}

impl Drive {
    /// No hace ninguna petición: si la sesión ya no vale, se sabrá al usarla.
    pub fn connect(session: Session, config: DriveConfig) -> Result<Self, DriveError> {
        let client = Client::builder()
            .user_agent(crate::USER_AGENT)
            .timeout(config.timeout)
            // En las subidas, un 308 no manda a otra dirección: dice cuánto ha llegado.
            .redirect(Policy::custom(|attempt| {
                if attempt.status() == StatusCode::PERMANENT_REDIRECT {
                    attempt.stop()
                } else {
                    Policy::default().redirect(attempt)
                }
            }))
            .build()
            .map_err(DriveError::unreachable)?;
        Ok(Self {
            client,
            config,
            session,
            access: Mutex::new(None),
            ids: Mutex::new(Vec::new()),
        })
    }

    /// Todo lo que Kento tiene en Drive salvo la papelera, lo más antiguo primero.
    pub(crate) fn list(&self) -> Result<Vec<RemoteFile>, DriveError> {
        #[derive(Deserialize)]
        #[serde(rename_all = "camelCase")]
        struct Page {
            files: Vec<RemoteFile>,
            next_page_token: Option<String>,
        }
        let fields = format!("nextPageToken,files({FIELDS})");
        let mut found = Vec::new();
        let mut next = None;
        loop {
            let page: Page = self.json(&|| {
                let request = self.client.get(self.url("drive/v3/files")).query(&[
                    ("q", "trashed = false"),
                    ("orderBy", "createdTime"),
                    ("pageSize", "1000"),
                    ("fields", &fields),
                ]);
                match &next {
                    Some(token) => request.query(&[("pageToken", token)]),
                    None => request,
                }
            })?;
            found.extend(page.files);
            next = page.next_page_token;
            if next.is_none() {
                return Ok(found);
            }
        }
    }

    /// Un archivo por su id, esté o no en la papelera.
    pub(crate) fn get(&self, id: &str) -> Result<Option<RemoteFile>, DriveError> {
        let url = self.url(&format!("drive/v3/files/{id}"));
        match self.json(&|| self.client.get(&url).query(&[("fields", FIELDS)])) {
            Ok(file) => Ok(Some(file)),
            Err(DriveError::NotFound) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Un id sin usar, para crear algo con él.
    pub(crate) fn new_id(&self) -> Result<String, DriveError> {
        #[derive(Deserialize)]
        struct Generated {
            ids: Vec<String>,
        }
        let mut ids = lock(&self.ids);
        if ids.is_empty() {
            let url = self.url("drive/v3/files/generateIds");
            let query = [("count", "100"), ("fields", "ids")];
            *ids = self
                .json::<Generated>(&|| self.client.get(&url).query(&query))?
                .ids;
        }
        ids.pop().ok_or(DriveError::Unreadable)
    }

    /// Crea la carpeta de Kento y devuelve su id.
    pub(crate) fn create_folder(&self) -> Result<String, DriveError> {
        let id = self.new_id()?;
        let url = self.url("drive/v3/files");
        let folder = json!({
            "id": id,
            "name": "Kento",
            "mimeType": Kind::Folder.mime_type(),
            "appProperties": {KIND: Kind::Folder.as_str()},
        });
        match self.json::<Value>(&|| self.client.post(&url).json(&folder)) {
            Ok(_) | Err(DriveError::AlreadyExists) => Ok(id),
            Err(error) => Err(error),
        }
    }

    /// Sube un archivo y comprueba que Drive guardó justo ese contenido.
    pub(crate) fn put(
        &self,
        target: Target<'_>,
        path: &Path,
        content: Sha256,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<(), DriveError> {
        let stored = match (self.upload(target, path, content, progress), target) {
            // Un intento anterior llegó entero, aunque la respuesta se perdiera. Puede que
            // Drive tarde un poco en enseñarlo.
            (Err(DriveError::AlreadyExists), Target::New { id, .. }) => {
                self.repeat(|| self.get(id)?.ok_or(DriveError::Busy))?
            }
            (result, _) => result?,
        };
        if stored.holds(content) {
            Ok(())
        } else {
            Err(DriveError::Mismatch)
        }
    }

    /// Sube un archivo por trozos. Si algo se corta, sigue desde donde diga Drive.
    fn upload(
        &self,
        target: Target<'_>,
        path: &Path,
        content: Sha256,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<RemoteFile, DriveError> {
        let failed = |source| DriveError::File {
            path: path.to_owned(),
            source,
        };
        let mut file = File::open(path).map_err(failed)?;
        let size = file.metadata().map_err(failed)?.len();
        let chunk_size = self.config.chunk_size.next_multiple_of(CHUNK_UNIT) as u64;

        let mut upload = self.start(target, content, size)?;
        let mut sent = 0;
        // Solo cuenta como avance pasar de donde nunca se había llegado: así termina
        // siempre, aunque Drive olvide la subida una y otra vez.
        let mut furthest = 0;
        let mut failures = 0;
        while failures < TRIES {
            let mut chunk = Vec::new();
            file.seek(SeekFrom::Start(sent))
                .and_then(|_| (&file).take(chunk_size).read_to_end(&mut chunk))
                .map_err(failed)?;
            match self.send_chunk(&upload, &chunk, sent, size) {
                Ok(Step::Done(file)) => {
                    progress(size, size);
                    return Ok(file);
                }
                Ok(Step::Received { bytes, next }) => {
                    sent = bytes;
                    upload = next.unwrap_or(upload);
                }
                Err(DriveError::NotFound) => {
                    upload = self.start(target, content, size)?;
                    sent = 0;
                }
                Err(error) => return Err(error),
            }
            if sent > furthest {
                furthest = sent;
                failures = 0;
                progress(sent, size);
            } else {
                self.pause(failures);
                failures += 1;
            }
        }
        Err(DriveError::Busy)
    }

    /// Anuncia una subida y devuelve la dirección a la que mandar los trozos.
    fn start(&self, target: Target<'_>, content: Sha256, size: u64) -> Result<String, DriveError> {
        let files = self.url("upload/drive/v3/files");
        let sha256 = content.to_string();
        let response = self.repeat(|| {
            self.send(&|| {
                match target {
                    Target::New {
                        id,
                        kind,
                        name,
                        folder,
                    } => self
                        .client
                        .post(&files)
                        .header("X-Upload-Content-Type", kind.mime_type())
                        .json(&json!({
                            "id": id,
                            "name": name,
                            "mimeType": kind.mime_type(),
                            "parents": [folder],
                            "appProperties": {KIND: kind.as_str(), SHA256: sha256},
                        })),
                    Target::Replace { id } => self
                        .client
                        .patch(format!("{files}/{id}"))
                        .json(&json!({"appProperties": {SHA256: sha256}})),
                }
                .query(&[("uploadType", "resumable"), ("fields", FIELDS)])
                .header("X-Upload-Content-Length", size)
            })
        })?;
        let location = response.headers().get(LOCATION);
        location
            .and_then(|url| url.to_str().ok())
            .map(str::to_owned)
            .ok_or(DriveError::Unreadable)
    }

    fn send_chunk(
        &self,
        upload: &str,
        chunk: &[u8],
        sent: u64,
        size: u64,
    ) -> Result<Step, DriveError> {
        let ask = || self.repeat(|| self.send_range(upload, &format!("bytes */{size}"), &[]));
        if chunk.is_empty() {
            return ask();
        }
        let last = sent + chunk.len() as u64 - 1;
        match self.send_range(upload, &format!("bytes {sent}-{last}/{size}"), chunk) {
            // No se sabe cuánto llegó.
            Err(error) if error.is_temporary() => ask(),
            result => result,
        }
    }

    fn send_range(&self, upload: &str, range: &str, chunk: &[u8]) -> Result<Step, DriveError> {
        let response = self.send(&|| {
            self.client
                .put(upload)
                .timeout(self.config.chunk_timeout)
                .header(CONTENT_RANGE, range)
                .body(chunk.to_vec())
        })?;
        if response.status() != StatusCode::PERMANENT_REDIRECT {
            return read_json(response).map(Step::Done);
        }
        let header = |name| response.headers().get(name)?.to_str().ok();
        // «bytes=0-524287». Si no viene, es que no ha llegado nada.
        let bytes = match header(RANGE) {
            Some(range) => {
                let last = range.rsplit('-').next().and_then(|last| last.parse().ok());
                last.map_or(Err(DriveError::Unreadable), |last: u64| Ok(last + 1))?
            }
            None => 0,
        };
        Ok(Step::Received {
            bytes,
            next: header(LOCATION).map(str::to_owned),
        })
    }

    /// Baja un archivo a `to`. Si se corta, sigue desde donde iba.
    pub(crate) fn download(
        &self,
        id: &str,
        to: &mut NamedTempFile,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), DriveError> {
        let url = self.url(&format!("drive/v3/files/{id}"));
        let mut received = 0;
        let mut failures = 0;
        loop {
            let before = received;
            let result = self
                .send(&|| {
                    let request = self.client.get(&url).query(&[("alt", "media")]);
                    if before == 0 {
                        request
                    } else {
                        request.header(RANGE, format!("bytes={before}-"))
                    }
                })
                .and_then(|response| save(response, to, &mut received, progress));
            failures = if received > before { 0 } else { failures + 1 };
            match result {
                Err(error) if error.is_temporary() && failures < TRIES => self.pause(failures),
                result => return result,
            }
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}/{path}", self.config.api_url)
    }

    fn json<T: DeserializeOwned>(
        &self,
        request: &dyn Fn() -> RequestBuilder,
    ) -> Result<T, DriveError> {
        self.repeat(|| read_json(self.send(request)?))
    }

    /// Repite algo mientras el fallo parezca pasajero.
    fn repeat<T>(&self, action: impl Fn() -> Result<T, DriveError>) -> Result<T, DriveError> {
        for failures in 0..TRIES - 1 {
            match action() {
                Err(error) if error.is_temporary() => self.pause(failures),
                result => return result,
            }
        }
        action()
    }

    fn pause(&self, failures: u32) {
        thread::sleep(self.config.retry_pause * 2_u32.pow(failures));
    }

    /// Hace una petición. Devuelve la respuesta solo si es buena.
    fn send(&self, request: &dyn Fn() -> RequestBuilder) -> Result<Response, DriveError> {
        let send = |token: &str| {
            let request = request().bearer_auth(token);
            request.send().map_err(DriveError::unreachable)
        };
        let token = self.access_token(None)?;
        let mut response = send(&token)?;
        if response.status() == StatusCode::UNAUTHORIZED {
            response = send(&self.access_token(Some(&token))?)?;
        }
        check(response)
    }

    /// El token de acceso, que se renueva si está por caducar o si es el que Drive acaba de
    /// rechazar.
    fn access_token(&self, rejected: Option<&str>) -> Result<String, DriveError> {
        let mut access = lock(&self.access);
        if let Some(Access { token, expires }) = &*access
            && rejected != Some(token)
            && Instant::now() < *expires
        {
            return Ok(token.clone());
        }
        let params = [
            ("grant_type", "refresh_token"),
            ("refresh_token", self.session.refresh_token.as_str()),
        ];
        let token = self.session.app.token(&self.client, &params)?;
        let valid = Duration::from_secs(token.expires_in.saturating_sub(60));
        *access = Some(Access {
            token: token.access_token.clone(),
            expires: Instant::now() + valid,
        });
        Ok(token.access_token)
    }
}

/// Un hilo que falló no deja nada a medias aquí: se puede seguir.
fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn read_json<T: DeserializeOwned>(response: Response) -> Result<T, DriveError> {
    let body = response.text().map_err(DriveError::unreachable)?;
    serde_json::from_str(&body).map_err(|_| DriveError::Unreadable)
}

/// Convierte las respuestas malas en errores.
fn check(response: Response) -> Result<Response, DriveError> {
    let status = response.status();
    if status.is_success() || status == StatusCode::PERMANENT_REDIRECT {
        return Ok(response);
    }
    let body: Value = response
        .text()
        .ok()
        .and_then(|body| serde_json::from_str(&body).ok())
        .unwrap_or_default();
    let error = &body["error"];
    let reason = error["errors"][0]["reason"].as_str().unwrap_or_default();
    Err(match (status.as_u16(), reason) {
        (401, _) => DriveError::Expired,
        (403, "storageQuotaExceeded" | "quotaExceeded") => DriveError::Full,
        (403, "rateLimitExceeded" | "userRateLimitExceeded") => DriveError::Busy,
        (404 | 410, _) => DriveError::NotFound,
        (409, _) => DriveError::AlreadyExists,
        (408 | 429 | 500.., _) => DriveError::Busy,
        _ => DriveError::Refused(match error["message"].as_str() {
            Some(message) => message.to_owned(),
            None => status.to_string(),
        }),
    })
}

/// Guarda el cuerpo de una descarga, anotando en `received` cuánto se lleva.
fn save(
    mut response: Response,
    to: &mut NamedTempFile,
    received: &mut u64,
    progress: &mut dyn FnMut(u64),
) -> Result<(), DriveError> {
    let path = to.path().to_owned();
    let failed = |source| DriveError::File {
        path: path.clone(),
        source,
    };
    // Si Drive no hace caso de por dónde se iba, se empieza de cero.
    if response.status() != StatusCode::PARTIAL_CONTENT {
        *received = 0;
        to.as_file().set_len(0).map_err(failed)?;
    }
    to.seek(SeekFrom::Start(*received)).map_err(failed)?;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = response
            .read(&mut buffer)
            .map_err(DriveError::unreachable)?;
        if read == 0 {
            return Ok(());
        }
        to.write_all(&buffer[..read]).map_err(failed)?;
        *received += read as u64;
        progress(*received);
    }
}
