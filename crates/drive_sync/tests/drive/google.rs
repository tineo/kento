//! Un Google de mentira: el inicio de sesión y la parte de Drive que usa Kento, con sus
//! reglas y con los fallos que se le pidan.

use std::{
    collections::BTreeMap,
    io::{self, BufRead, BufReader, Read, Write},
    net::{TcpListener, TcpStream},
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use kento_core::Sha256;
use kento_drive_sync::{Drive, DriveConfig, GoogleApp, Session};
use reqwest::Url;
use serde_json::{Map, Value, json};
use sha2::Digest;

use crate::TestResult;

pub const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";

/// Los trozos de una subida son múltiplos de esto, salvo el último.
pub const UNIT: usize = 256 * 1024;

const FOLDER: &str = "application/vnd.google-apps.folder";

/// Los campos de la respuesta final se piden al anunciar la subida, y no cambian.
const FIELDS_OF_UPLOADS: &str = "id,name,trashed,size,sha256Checksum,modifiedTime,appProperties";

/// Algo que sale mal en una petición.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fault {
    /// No llega.
    Lost,
    /// Llega y se cumple, pero la respuesta se pierde.
    Unanswered,
    /// Solo llega el principio del cuerpo, y se corta.
    Cut(usize),
    /// Google la rechaza, con ese estado y ese motivo.
    Refused(u16, &'static str),
    /// De la respuesta solo llega el principio.
    Truncated(usize),
    /// La respuesta llega con un byte cambiado.
    Garbled,
    /// La petición llega con un byte cambiado.
    Mistaken,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub id: String,
    pub name: String,
    pub mime_type: String,
    pub folder: Option<String>,
    pub properties: Value,
    pub content: Vec<u8>,
    pub trashed: bool,
    /// Cuántas veces más dirá Drive que no existe, si se le pregunta por su id.
    pub unseen: u32,
    created: u32,
    modified: u32,
}

impl Stored {
    pub fn sha256(&self) -> TestResult<Sha256> {
        Ok(Sha256::of(&mut self.content.as_slice())?)
    }

    fn json(&self) -> Value {
        let time = |clock: u32| format!("2026-01-01T00:{:02}:{:02}.000Z", clock / 60, clock % 60);
        let mut json = json!({
            "kind": "drive#file",
            "id": self.id,
            "name": self.name,
            "mimeType": self.mime_type,
            "trashed": self.trashed,
            "createdTime": time(self.created),
            "modifiedTime": time(self.modified),
            "appProperties": self.properties,
        });
        if self.mime_type != FOLDER {
            json["size"] = self.content.len().to_string().into();
            json["sha256Checksum"] = self
                .sha256()
                .map(|sha| sha.to_string())
                .unwrap_or_default()
                .into();
        }
        json
    }
}

struct Upload {
    file: Stored,
    replaces: bool,
    size: usize,
    done: bool,
    /// Cuántas veces ha cambiado de dirección.
    moves: usize,
}

#[derive(Default)]
pub struct World {
    pub files: Vec<Stored>,
    /// Cada petición, con su método, su ruta y, si lleva, su `Content-Range`.
    pub log: Vec<String>,
    /// El `Range` de cada descarga, o nada si se pidió entera.
    pub ranges: Vec<String>,
    /// Los bytes de archivos recibidos en total, también los repetidos.
    pub received: usize,
    /// Qué falla, por número de petición.
    pub faults: BTreeMap<usize, Fault>,
    /// Desde qué petición no hay red.
    pub down_from: Option<usize>,
    /// Lo creado después no sale todavía en el listado.
    pub listed_until: Option<u32>,
    /// Con qué [`Stored::unseen`] nace lo que se crea en una petición sin respuesta.
    pub slow_to_show: u32,
    /// Qué le pasa a cada trozo que se sube, pero no a las preguntas sobre cuánto llegó.
    pub every_chunk: Option<Fault>,
    /// Si no da la huella de ningún archivo.
    pub hides_checksums: bool,
    /// Si las descargas empiezan siempre por el principio, se pida lo que se pida.
    pub ignores_ranges: bool,
    /// Si cada respuesta 308 cambia la dirección por la que seguir.
    pub moving: bool,
    pub quota: Option<usize>,
    /// Qué token de acceso vale ahora. Google los da numerados.
    pub access: u32,
    pub revoked: bool,
    /// El `code_challenge` y la dirección de vuelta del inicio de sesión en curso.
    pub sign_in: Option<(String, String)>,
    /// Los permisos que se concedieron en la página de Google.
    pub granted: String,
    /// Los segundos que vale cada token.
    pub expires_in: u32,
    uploads: Vec<Upload>,
    ids: u32,
    clock: u32,
}

impl World {
    pub fn tick(&mut self) -> u32 {
        self.clock += 1;
        self.clock
    }

    pub fn file(&mut self, id: &str) -> Option<&mut Stored> {
        self.files.iter_mut().find(|file| file.id == id)
    }

    /// Los archivos que son eso y no están en la papelera.
    pub fn kind(&self, kind: &str) -> Vec<Stored> {
        let mut files = self.files.clone();
        files.retain(|file| file.properties["kento"] == kind && !file.trashed);
        files
    }
}

pub struct Google {
    pub url: String,
    world: Arc<Mutex<World>>,
}

impl Google {
    pub fn start() -> TestResult<Self> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}", listener.local_addr()?);
        let world = Arc::new(Mutex::new(World {
            granted: SCOPE.to_owned(),
            expires_in: 3599,
            ..World::default()
        }));
        let (server_url, server_world) = (url.clone(), Arc::clone(&world));
        thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = attend(stream, &server_url, &server_world);
            }
        });
        Ok(Self { url, world })
    }

    pub fn world(&self) -> MutexGuard<'_, World> {
        self.world.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn credentials(&self) -> Value {
        json!({
            "client_id": "app",
            "project_id": "kento",
            "auth_uri": format!("{}/auth", self.url),
            "token_uri": format!("{}/token", self.url),
            "client_secret": "secreto",
            "redirect_uris": ["http://localhost"],
        })
    }

    pub fn app(&self) -> TestResult<GoogleApp> {
        let json = json!({"installed": self.credentials()});
        Ok(GoogleApp::from_json(&json.to_string())?)
    }

    /// Una sesión ya iniciada, como queda en el archivo.
    pub fn session(&self) -> TestResult<Session> {
        let folder = tempfile::tempdir()?;
        let path = folder.path().join("sesion.json");
        let json = json!({"app": self.credentials(), "refresh_token": "renovar"});
        std::fs::write(&path, json.to_string())?;
        Ok(Session::load(&path)?.ok_or("sin sesión")?)
    }

    /// Para hablar con este Google, y sin esperas entre intentos.
    pub fn config(&self) -> DriveConfig {
        DriveConfig {
            timeout: Duration::from_secs(10),
            chunk_size: UNIT,
            retry_pause: Duration::ZERO,
            api_url: self.url.clone(),
            ..DriveConfig::default()
        }
    }

    pub fn drive(&self) -> TestResult<Drive> {
        Ok(Drive::connect(self.session()?, self.config())?)
    }
}

pub struct Request {
    pub method: String,
    pub path: String,
    pub query: BTreeMap<String, String>,
    pub headers: BTreeMap<String, String>,
    pub body: Vec<u8>,
}

impl Request {
    fn read(stream: &TcpStream) -> io::Result<Option<Self>> {
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        reader.read_line(&mut line)?;
        let mut words = line.split(' ');
        let (Some(method), Some(target)) = (words.next(), words.next()) else {
            return Ok(None);
        };
        let Ok(url) = Url::parse(&format!("http://localhost{target}")) else {
            return Ok(None);
        };
        let mut headers = BTreeMap::new();
        loop {
            let mut line = String::new();
            reader.read_line(&mut line)?;
            let Some((name, value)) = line.trim_end().split_once(": ") else {
                break;
            };
            headers.insert(name.to_lowercase(), value.to_owned());
        }
        let length = headers.get("content-length").and_then(|n| n.parse().ok());
        let mut body = vec![0; length.unwrap_or(0)];
        reader.read_exact(&mut body)?;
        Ok(Some(Self {
            method: method.to_owned(),
            path: url.path().to_owned(),
            query: url.query_pairs().into_owned().collect(),
            headers,
            body,
        }))
    }

    fn header(&self, name: &str) -> &str {
        self.headers.get(name).map_or("", String::as_str)
    }

    fn param(&self, name: &str) -> &str {
        self.query.get(name).map_or("", String::as_str)
    }
}

struct Reply {
    status: u16,
    headers: Vec<(&'static str, String)>,
    body: Vec<u8>,
}

impl Reply {
    fn json(json: &Value) -> Self {
        Self {
            status: 200,
            headers: vec![("Content-Type", "application/json".into())],
            body: json.to_string().into_bytes(),
        }
    }

    /// Un error con la forma que les da Google.
    fn error(status: u16, reason: &str) -> Self {
        let error = json!({"error": {
            "code": status,
            "message": format!("Motivo: {reason}."),
            "errors": [{"domain": "global", "reason": reason, "message": reason}],
        }});
        Self {
            status,
            ..Self::json(&error)
        }
    }
}

fn attend(mut stream: TcpStream, url: &str, world: &Mutex<World>) -> io::Result<()> {
    let Some(mut request) = Request::read(&stream)? else {
        return Ok(());
    };
    let mut world = world.lock().unwrap_or_else(PoisonError::into_inner);
    let number = world.log.len();
    let range = request.header("content-range");
    let line = format!("{} {} {range}", request.method, request.path);
    world.log.push(line.trim_end().to_owned());
    if world.down_from.is_some_and(|down| number >= down) {
        return Ok(());
    }
    let chunk = request.method == "PUT" && !request.body.is_empty();
    let fault = world.faults.remove(&number);
    let fault = fault.or(world.every_chunk.filter(|_| chunk));
    let mut reply = match fault {
        Some(Fault::Lost) => return Ok(()),
        Some(Fault::Refused(status, reason)) => Reply::error(status, reason),
        Some(Fault::Cut(length)) => {
            request.body.truncate(length);
            answer(&mut world, url, &request, fault);
            return Ok(());
        }
        Some(Fault::Mistaken) => {
            if let Some(byte) = request.body.last_mut() {
                *byte ^= 1;
            }
            answer(&mut world, url, &request, fault)
        }
        Some(Fault::Unanswered) => {
            let known = world.files.len();
            answer(&mut world, url, &request, fault);
            let unseen = world.slow_to_show;
            for file in world.files.iter_mut().skip(known) {
                file.unseen = unseen;
            }
            return Ok(());
        }
        _ => answer(&mut world, url, &request, fault),
    };
    drop(world);
    if fault == Some(Fault::Garbled)
        && let Some(byte) = reply.body.last_mut()
    {
        *byte ^= 1;
    }
    write!(
        stream,
        "HTTP/1.1 {} X\r\nConnection: close\r\n",
        reply.status
    )?;
    for (name, value) in &reply.headers {
        write!(stream, "{name}: {value}\r\n")?;
    }
    write!(stream, "Content-Length: {}\r\n\r\n", reply.body.len())?;
    if let Some(Fault::Truncated(length)) = fault {
        reply.body.truncate(length);
    }
    stream.write_all(&reply.body)
}

fn answer(world: &mut World, url: &str, request: &Request, fault: Option<Fault>) -> Reply {
    let path = request.path.as_str();
    if path == "/token" {
        return token(world, request);
    }
    if request.header("authorization") != format!("Bearer acceso-{}", world.access) {
        return Reply::error(401, "authError");
    }
    match (request.method.as_str(), path) {
        ("GET", "/drive/v3/files") => list(world, request),
        ("GET", "/drive/v3/files/generateIds") => {
            let count = request.param("count").parse().unwrap_or(10);
            let ids: Vec<_> = (0..count).map(|_| new_id(world)).collect();
            Reply::json(&json!({ "ids": ids }))
        }
        ("POST", "/drive/v3/files") => match new_file(world, request) {
            Ok(folder) if folder.mime_type == FOLDER => {
                let json = select(world, &folder.json(), request.param("fields"));
                world.files.push(folder);
                Reply::json(&json)
            }
            Ok(_) => Reply::error(400, "soloCarpetas"),
            Err(reply) => reply,
        },
        ("POST", "/upload/drive/v3/files") => match new_file(world, request) {
            Ok(file) => start_upload(world, url, request, file, false),
            Err(reply) => reply,
        },
        ("PATCH", _) if path.starts_with("/upload/drive/v3/files/") => {
            let id = path.rsplit('/').next().unwrap_or_default();
            match world.file(id).cloned() {
                Some(mut file) => {
                    // Las propiedades que no se nombran se quedan como estaban.
                    let json: Value = serde_json::from_slice(&request.body).unwrap_or_default();
                    for (name, value) in json["appProperties"].as_object().into_iter().flatten() {
                        file.properties[name] = value.clone();
                    }
                    start_upload(world, url, request, file, true)
                }
                None => Reply::error(404, "notFound"),
            }
        }
        ("PUT", _) if path.starts_with("/subida/") => receive(world, url, request, fault),
        ("GET", _) if path.starts_with("/drive/v3/files/") => {
            let id = path.rsplit('/').next().unwrap_or_default();
            match world.file(id) {
                Some(file) if request.param("alt") == "media" => {
                    let file = file.clone();
                    world.ranges.push(request.header("range").to_owned());
                    download(&file, request, world.ignores_ranges)
                }
                Some(file) if file.unseen > 0 => {
                    file.unseen -= 1;
                    Reply::error(404, "notFound")
                }
                Some(file) => {
                    let json = file.json();
                    Reply::json(&select(world, &json, request.param("fields")))
                }
                None => Reply::error(404, "notFound"),
            }
        }
        _ => Reply::error(400, "rutaDesconocida"),
    }
}

fn token(world: &mut World, request: &Request) -> Reply {
    let form = String::from_utf8_lossy(&request.body);
    let form = Url::parse(&format!("http://localhost/?{form}")).ok();
    let form: BTreeMap<String, String> = form
        .map(|url| url.query_pairs().into_owned().collect())
        .unwrap_or_default();
    let param = |name: &str| form.get(name).map_or("", String::as_str);
    let refused = |error: &str| Reply {
        status: 400,
        ..Reply::json(&json!({"error": error, "error_description": "Bad Request"}))
    };
    if (param("client_id"), param("client_secret")) != ("app", "secreto") {
        return refused("invalid_client");
    }
    let mut reply = json!({
        "expires_in": world.expires_in,
        "scope": world.granted,
        "token_type": "Bearer",
    });
    match param("grant_type") {
        "refresh_token" if param("refresh_token") == "renovar" && !world.revoked => {}
        "authorization_code" => {
            let challenge = sha2::Sha256::digest(param("code_verifier"));
            let sent = (
                BASE64_URL_SAFE_NO_PAD.encode(challenge),
                param("redirect_uri").to_owned(),
            );
            if param("code") != "codigo" || world.sign_in.take() != Some(sent) {
                return refused("invalid_grant");
            }
            reply["refresh_token"] = "renovar".into();
        }
        _ => return refused("invalid_grant"),
    }
    world.access += 1;
    reply["access_token"] = format!("acceso-{}", world.access).into();
    Reply::json(&reply)
}

fn new_id(world: &mut World) -> String {
    world.ids += 1;
    format!("id-{}", world.ids)
}

/// El archivo que se pide crear. Tiene que llevar un id de los que dio Drive.
fn new_file(world: &mut World, request: &Request) -> Result<Stored, Reply> {
    let json: Value = serde_json::from_slice(&request.body).unwrap_or_default();
    let text = |name: &str| json[name].as_str().map(str::to_owned);
    let id = text("id").ok_or_else(|| Reply::error(400, "sinId"))?;
    let number = id.strip_prefix("id-").and_then(|n| n.parse().ok());
    if number.is_none_or(|number: u32| number > world.ids) {
        return Err(Reply::error(400, "idInventado"));
    }
    if world.file(&id).is_some() {
        return Err(Reply::error(409, "fileIdInUse"));
    }
    let folder = json["parents"][0].as_str().map(str::to_owned);
    if let Some(folder) = &folder
        && world.file(folder).is_none()
    {
        return Err(Reply::error(404, "notFound"));
    }
    let now = world.tick();
    Ok(Stored {
        id,
        name: text("name").unwrap_or_else(|| "Untitled".into()),
        mime_type: text("mimeType").unwrap_or_default(),
        folder,
        properties: json["appProperties"].clone(),
        content: Vec::new(),
        trashed: false,
        unseen: 0,
        created: now,
        modified: now,
    })
}

fn start_upload(
    world: &mut World,
    url: &str,
    request: &Request,
    mut file: Stored,
    replaces: bool,
) -> Reply {
    let size = request.header("x-upload-content-length").parse();
    let (Ok(size), "resumable") = (size, request.param("uploadType")) else {
        return Reply::error(400, "subidaMalAnunciada");
    };
    if request.param("fields") != FIELDS_OF_UPLOADS {
        return Reply::error(400, "faltaPedirCampos");
    }
    let used: usize = world.files.iter().map(|file| file.content.len()).sum();
    if world.quota.is_some_and(|quota| used + size > quota) {
        return Reply::error(403, "storageQuotaExceeded");
    }
    file.content.clear();
    world.uploads.push(Upload {
        file,
        replaces,
        size,
        done: false,
        moves: 0,
    });
    let mut reply = Reply::json(&json!({}));
    let place = format!("{url}/subida/{}", world.uploads.len() - 1);
    reply.headers.push(("Location", place));
    reply
}

/// Un trozo de una subida, o una pregunta sobre cuánto ha llegado.
fn receive(world: &mut World, url: &str, request: &Request, fault: Option<Fault>) -> Reply {
    let cut = matches!(fault, Some(Fault::Cut(_)));
    let unheard = cut || fault == Some(Fault::Unanswered);
    let number: Option<usize> = request.path.rsplit('/').next().and_then(|n| n.parse().ok());
    let now = world.tick();
    let moving = world.moving;
    let Some(upload) = number.and_then(|number| world.uploads.get_mut(number)) else {
        return Reply::error(404, "notFound");
    };
    if request.param("parte").parse().unwrap_or(0) != upload.moves {
        return Reply::error(400, "direcciónVieja");
    }
    let received = upload.file.content.len();
    let range = request.header("content-range").strip_prefix("bytes ");
    let Some((range, size)) = range.and_then(|range| range.split_once('/')) else {
        return Reply::error(400, "sinRango");
    };
    if size != upload.size.to_string() {
        return Reply::error(400, "cambioDeTamaño");
    }
    if range != "*" && !upload.done {
        let ends = range.split_once('-');
        let Some((Ok(first), Ok(last))) =
            ends.map(|(a, b)| (a.parse::<usize>(), b.parse::<usize>()))
        else {
            return Reply::error(400, "rangoIlegible");
        };
        let length = (last + 1).saturating_sub(first);
        let whole = last + 1 == upload.size;
        let fits = first == received
            && length > 0
            && last < upload.size
            && (whole || length.is_multiple_of(UNIT));
        if !fits || (!cut && request.body.len() != length) {
            return Reply::error(400, "trozoInválido");
        }
        world.received += request.body.len();
        // De un trozo a medias, Drive guarda las unidades completas.
        let kept = if cut {
            request.body.len() / UNIT * UNIT
        } else {
            length
        };
        upload.file.content.extend(&request.body[..kept]);
    }
    if upload.file.content.len() < upload.size {
        let mut reply = Reply {
            status: 308,
            headers: Vec::new(),
            body: Vec::new(),
        };
        if let Some(last) = upload.file.content.len().checked_sub(1) {
            reply.headers.push(("Range", format!("bytes=0-{last}")));
        }
        // Si la respuesta se va a perder, no hay cómo avisar de la nueva dirección.
        if moving && !unheard {
            upload.moves += 1;
            let next = format!("{url}{}?parte={}", request.path, upload.moves);
            reply.headers.push(("Location", next));
        }
        return reply;
    }

    let mut file = upload.file.clone();
    if !upload.done {
        // Otra subida con el mismo id pudo terminar antes.
        if !upload.replaces && world.files.iter().any(|other| other.id == file.id) {
            return Reply::error(409, "fileIdInUse");
        }
        upload.done = true;
        file.modified = now;
        upload.file.modified = now;
        world.files.retain(|other| other.id != file.id);
        world.files.push(file.clone());
    }
    Reply::json(&select(world, &file.json(), FIELDS_OF_UPLOADS))
}

fn download(file: &Stored, request: &Request, ignores_ranges: bool) -> Reply {
    let start = request.header("range").strip_prefix("bytes=");
    let start = start.and_then(|range| range.strip_suffix('-')?.parse().ok());
    let start = start.filter(|_| !ignores_ranges);
    Reply {
        status: if start.is_some() { 206 } else { 200 },
        headers: vec![("Content-Type", file.mime_type.clone())],
        body: file.content[start.unwrap_or(0)..].to_vec(),
    }
}

/// Páginas de dos en dos, para que siempre haya que pedir más de una.
fn list(world: &World, request: &Request) -> Reply {
    if (request.param("q"), request.param("orderBy")) != ("trashed = false", "createdTime") {
        return Reply::error(400, "consultaDesconocida");
    }
    let mut files: Vec<&Stored> = world.files.iter().collect();
    files.retain(|file| {
        !file.trashed && world.listed_until.is_none_or(|until| file.created <= until)
    });
    files.sort_by_key(|file| file.created);
    let start: usize = request.param("pageToken").parse().unwrap_or(0);
    let fields = request.param("fields");
    let inner = fields
        .strip_prefix("nextPageToken,files(")
        .and_then(|fields| fields.strip_suffix(')'));
    let Some(inner) = inner else {
        return Reply::error(400, "invalidParameter");
    };
    let page = files.iter().skip(start).take(2);
    let mut json = json!({
        "files": page.map(|file| select(world, &file.json(), inner)).collect::<Vec<_>>(),
    });
    if start + 2 < files.len() {
        json["nextPageToken"] = (start + 2).to_string().into();
    }
    Reply::json(&json)
}

/// Google solo manda lo que se le pide y, si no se pide nada, lo básico.
fn select(world: &World, json: &Value, fields: &str) -> Value {
    let fields = if fields.is_empty() {
        "kind,id,name,mimeType"
    } else {
        fields
    };
    let hidden = |name: &str| world.hides_checksums && name == "sha256Checksum";
    let picked = fields
        .split(',')
        .filter(|name| !hidden(name))
        .filter_map(|name| {
            let value = json.get(name)?;
            Some((name.to_owned(), value.clone()))
        });
    Value::Object(picked.collect::<Map<_, _>>())
}
