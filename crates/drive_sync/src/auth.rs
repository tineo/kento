//! El inicio de sesión de Google para aplicaciones de escritorio: OAuth 2.0 con PKCE.
//!
//! El permiso se da en el navegador, que devuelve un código a un servidor que solo existe
//! mientras se espera y solo atiende a este equipo. El código se cambia por una sesión.

use std::{
    fs,
    io::{self, BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use reqwest::{Url, blocking::Client};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tempfile::NamedTempFile;

use crate::DriveError;

/// Solo da acceso a los archivos que crea Kento, no al resto del Drive.
const SCOPE: &str = "https://www.googleapis.com/auth/drive.file";

/// Las credenciales de la aplicación en Google Cloud. `docs/google-drive.md` explica cómo
/// crearlas.
#[derive(Clone, Serialize, Deserialize)]
pub struct GoogleApp {
    client_id: String,
    client_secret: String,
    auth_uri: String,
    token_uri: String,
}

impl GoogleApp {
    /// Lee el JSON que descarga Google Cloud al crear unas credenciales de tipo
    /// «aplicación de escritorio».
    pub fn from_json(json: &str) -> Result<Self, DriveError> {
        #[derive(Deserialize)]
        struct Downloaded {
            installed: GoogleApp,
        }
        let downloaded: Downloaded =
            serde_json::from_str(json).map_err(|_| DriveError::BadCredentials)?;
        Ok(downloaded.installed)
    }

    /// Prepara un inicio de sesión. Hay que abrir su [`url`](SignIn::url) en el navegador y
    /// [esperar](SignIn::wait) a que alguien dé permiso.
    pub fn sign_in(&self) -> Result<SignIn, DriveError> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(DriveError::Listen)?;
        let address = listener.local_addr().map_err(DriveError::Listen)?;
        let redirect_uri = format!("http://{address}");
        let state = random_text()?;
        let verifier = random_text()?;
        let challenge = BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&verifier));
        let params = [
            ("client_id", self.client_id.as_str()),
            ("redirect_uri", &redirect_uri),
            ("response_type", "code"),
            ("scope", SCOPE),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("state", &state),
            ("access_type", "offline"),
        ];
        let url = Url::parse_with_params(&self.auth_uri, params)
            .map_err(|_| DriveError::BadCredentials)?;
        Ok(SignIn {
            app: self.clone(),
            url: url.into(),
            listener,
            redirect_uri,
            state,
            verifier,
        })
    }

    /// Pide un token. Lo que cambia entre estrenar una sesión y renovarla son los `params`.
    pub(crate) fn token(
        &self,
        client: &Client,
        params: &[(&str, &str)],
    ) -> Result<Token, DriveError> {
        #[derive(Deserialize)]
        struct Refusal {
            error: String,
            #[serde(default)]
            error_description: String,
        }
        let mut form = vec![
            ("client_id", self.client_id.as_str()),
            ("client_secret", &self.client_secret),
        ];
        form.extend(params);
        let response = client
            .post(&self.token_uri)
            .form(&form)
            .send()
            .map_err(DriveError::unreachable)?;
        let status = response.status();
        let body = response.text().map_err(DriveError::unreachable)?;
        if status.is_success() {
            return serde_json::from_str(&body).map_err(|_| DriveError::Unreadable);
        }
        if status.is_server_error() || status.as_u16() == 429 {
            return Err(DriveError::Busy);
        }
        Err(match serde_json::from_str::<Refusal>(&body) {
            Ok(refusal) if refusal.error == "invalid_grant" => DriveError::Expired,
            Ok(Refusal {
                error,
                error_description,
            }) => DriveError::Refused(format!("{error}: {error_description}")),
            Err(_) => DriveError::Unreadable,
        })
    }
}

#[derive(Deserialize)]
pub(crate) struct Token {
    pub access_token: String,
    /// Segundos que vale.
    pub expires_in: u64,
    refresh_token: Option<String>,
    #[serde(default)]
    scope: String,
}

/// 256 bits al azar, en letras y cifras que caben tal cual en una dirección.
fn random_text() -> Result<String, DriveError> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes).map_err(|error| DriveError::Listen(error.into()))?;
    Ok(BASE64_URL_SAFE_NO_PAD.encode(bytes))
}

/// Un inicio de sesión a la espera de que alguien dé permiso en el navegador.
pub struct SignIn {
    app: GoogleApp,
    url: String,
    listener: TcpListener,
    redirect_uri: String,
    state: String,
    verifier: String,
}

impl SignIn {
    /// La página de Google donde se da el permiso.
    pub fn url(&self) -> &str {
        &self.url
    }

    /// Espera el permiso, como mucho durante `timeout`.
    pub fn wait(self, timeout: Duration) -> Result<Session, DriveError> {
        let code = self.code(Instant::now() + timeout)?;
        let client = Client::builder()
            .user_agent(crate::USER_AGENT)
            .build()
            .map_err(DriveError::unreachable)?;
        let token = self.app.token(
            &client,
            &[
                ("grant_type", "authorization_code"),
                ("code", &code),
                ("code_verifier", &self.verifier),
                ("redirect_uri", &self.redirect_uri),
            ],
        )?;
        // En la página de Google se puede aceptar sin marcar el permiso que se pide.
        if !token.scope.split(' ').any(|scope| scope == SCOPE) {
            return Err(DriveError::Denied);
        }
        Ok(Session {
            app: self.app,
            refresh_token: token.refresh_token.ok_or(DriveError::Unreadable)?,
        })
    }

    /// El código con que vuelve el navegador.
    fn code(&self, deadline: Instant) -> Result<String, DriveError> {
        self.listener
            .set_nonblocking(true)
            .map_err(DriveError::Listen)?;
        let (sender, answers) = mpsc::channel();
        loop {
            // Cada conexión en su hilo: los navegadores abren algunas que no llegan a usar,
            // y esperarlas dejaría sin atender a la buena.
            if let Ok((stream, _)) = self.listener.accept() {
                let (sender, state) = (sender.clone(), self.state.clone());
                thread::spawn(move || {
                    if let Some(answer) = attend(&stream, &state) {
                        let _ = sender.send(answer);
                    }
                });
            }
            match answers.recv_timeout(Duration::from_millis(50)) {
                Ok(answer) => return answer,
                Err(_) if Instant::now() >= deadline => return Err(DriveError::TimedOut),
                Err(_) => {}
            }
        }
    }
}

/// Atiende al navegador. Devuelve algo solo si la petición responde a este inicio de sesión:
/// cualquier página abierta en este equipo puede llamar a la puerta.
fn attend(stream: &TcpStream, state: &str) -> Option<Result<String, DriveError>> {
    stream.set_nonblocking(false).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_secs(10)))
        .ok()?;
    let mut request = String::new();
    let mut lines = BufReader::new(stream.take(64 * 1024));
    while !request.ends_with("\r\n\r\n") {
        if lines.read_line(&mut request).ok()? == 0 {
            return None;
        }
    }

    let path = request.split(' ').nth(1)?;
    let url = Url::parse("http://localhost").ok()?.join(path).ok()?;
    let param = |name: &str| {
        let mut pairs = url.query_pairs();
        pairs.find_map(|(key, value)| (key == name).then(|| value.into_owned()))
    };
    let answer = if param("state").as_deref() == Some(state) {
        match (param("code"), param("error")) {
            (Some(code), _) => Some(Ok(code)),
            (None, Some(error)) if error == "access_denied" => Some(Err(DriveError::Denied)),
            (None, Some(error)) => Some(Err(DriveError::Refused(error))),
            (None, None) => None,
        }
    } else {
        None
    };
    let (status, text) = match answer {
        Some(Ok(_)) => (
            "200 OK",
            "Listo. Ya puedes cerrar esta pestaña y volver a Kento.",
        ),
        Some(Err(_)) => ("200 OK", "No se dio permiso. Puedes cerrar esta pestaña."),
        None => ("404 Not Found", "Aquí no hay nada."),
    };
    let page = format!("<!doctype html><title>Kento</title><p>{text}</p>");
    let mut stream = stream;
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{page}",
        page.len()
    );
    answer
}

/// El permiso para usar Drive desde este equipo. Dura hasta que se revoca o pasan meses sin
/// usarlo.
///
/// Es una llave: quien la tenga puede leer lo que Kento guardó en Drive. Por eso va en un
/// archivo aparte de la biblioteca, y no implementa `Debug`, para que no acabe en un
/// registro.
#[derive(Clone, Serialize, Deserialize)]
pub struct Session {
    pub(crate) app: GoogleApp,
    pub(crate) refresh_token: String,
}

impl Session {
    /// La sesión guardada en ese archivo, o nada si todavía no se ha iniciado.
    pub fn load(path: &Path) -> Result<Option<Self>, DriveError> {
        let failed = |source| DriveError::File {
            path: path.to_owned(),
            source,
        };
        match fs::read_to_string(path) {
            Ok(json) => serde_json::from_str(&json)
                .map(Some)
                .map_err(|error| failed(error.into())),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(failed(error)),
        }
    }

    /// Las credenciales con que se inició, para volver a iniciarla cuando caduque.
    pub fn app(&self) -> &GoogleApp {
        &self.app
    }

    /// Guarda la sesión en un archivo que solo puede leer este usuario.
    pub fn save(&self, path: &Path) -> Result<(), DriveError> {
        let failed = |source| DriveError::File {
            path: path.to_owned(),
            source,
        };
        let json = serde_json::to_vec_pretty(self).map_err(|error| failed(error.into()))?;
        let folder = match path.parent() {
            Some(folder) if !folder.as_os_str().is_empty() => folder,
            _ => Path::new("."),
        };
        fs::create_dir_all(folder).map_err(failed)?;
        // Los archivos temporales nacen con acceso solo para su dueño.
        let mut file = NamedTempFile::new_in(folder).map_err(failed)?;
        file.write_all(&json).map_err(failed)?;
        file.persist(path).map_err(|error| failed(error.error))?;
        Ok(())
    }
}
