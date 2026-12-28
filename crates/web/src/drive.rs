//! Google Drive desde las pantallas: lo que tarda sigue en segundo plano, y ellas preguntan
//! cómo va.

use std::{
    path::PathBuf,
    sync::{Arc, Mutex, MutexGuard, PoisonError},
    thread,
    time::Duration,
};

use axum::{Json, body::Bytes, extract::State, http::StatusCode};
use kento_core::{FileRecord, Library};
use kento_drive_sync::{Drive, DriveConfig, DriveError, GoogleApp, Progress, Session};
use serde::Serialize;
use serde_json::{Value, json};

use crate::{App, api, error::Refusal};

/// Cuánto esperar a que alguien dé permiso en el navegador.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

pub(crate) struct Connection {
    pub session_file: PathBuf,
    pub config: DriveConfig,
    pub activity: Mutex<Activity>,
}

/// Qué se está haciendo, o cómo acabó lo último.
#[derive(Clone, Default, PartialEq, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub(crate) enum Activity {
    #[default]
    Idle,
    /// A la espera de que alguien dé permiso en esa página de Google.
    Waiting {
        url: String,
    },
    Working {
        name: String,
        number: usize,
        total: usize,
        percent: u64,
    },
    Done {
        message: String,
    },
    Failed {
        message: String,
    },
}

impl From<Result<String, Refusal>> for Activity {
    fn from(result: Result<String, Refusal>) -> Self {
        match result {
            Ok(message) => Self::Done { message },
            Err(refusal) => Self::Failed {
                message: refusal.into_message(),
            },
        }
    }
}

impl Connection {
    fn activity(&self) -> MutexGuard<'_, Activity> {
        self.activity.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Empieza algo si no hay nada en marcha. Iniciar sesión otra vez sustituye al intento
    /// que quedó a medias: quizá se cerró la pestaña, o las credenciales no eran esas.
    fn start(&self, activity: Activity) -> Result<(), Refusal> {
        let mut current = self.activity();
        let busy = match &*current {
            Activity::Waiting { .. } => !matches!(activity, Activity::Waiting { .. }),
            Activity::Working { .. } => true,
            Activity::Idle | Activity::Done { .. } | Activity::Failed { .. } => false,
        };
        if busy {
            let message = "ya hay algo en marcha con Google Drive";
            return Err(Refusal::new(StatusCode::CONFLICT, message));
        }
        *current = activity;
        Ok(())
    }

    fn session(&self) -> Result<Session, Refusal> {
        let missing = || Refusal::new(StatusCode::UNAUTHORIZED, "falta iniciar sesión en Google");
        Session::load(&self.session_file)?.ok_or_else(missing)
    }

    fn connect(&self) -> Result<Drive, Refusal> {
        Ok(Drive::connect(self.session()?, self.config.clone())?)
    }
}

/// Qué falta por respaldar y qué se está haciendo.
pub(crate) async fn status(State(app): State<Arc<App>>) -> Result<Json<Value>, Refusal> {
    api::with_library(app, |app, library| {
        let files = library.store().files()?;
        let pending = files.iter().filter(|file| file.needs_upload()).count();
        let here = |file: &&FileRecord| !library.path_of(&file.relative_path).exists();
        Ok(Json(json!({
            "signed_in": Session::load(&app.drive.session_file)?.is_some(),
            "files": files.len(),
            "pending": pending,
            "not_here": files.iter().filter(here).count(),
            "activity": app.drive.activity().clone(),
        })))
    })
    .await
}

/// Empieza a iniciar sesión con las credenciales que llegan o, si no llega nada, con las de
/// la última vez. Devuelve la página de Google donde hay que dar permiso.
pub(crate) async fn login(
    State(app): State<Arc<App>>,
    body: Bytes,
) -> Result<Json<Value>, Refusal> {
    let unusable =
        |error: DriveError| Refusal::new(StatusCode::UNPROCESSABLE_ENTITY, error.to_string());
    let google = match api::as_text(&body)? {
        "" => app.drive.session()?.app().clone(),
        json => GoogleApp::from_json(json).map_err(unusable)?,
    };
    let sign_in = google.sign_in()?;
    let url = sign_in.url().to_owned();
    let waiting = Activity::Waiting { url: url.clone() };
    app.drive.start(waiting.clone())?;
    thread::spawn(move || {
        let session = sign_in.wait(PATIENCE);
        let mut current = app.drive.activity();
        // Mientras tanto se pudo cancelar, o empezar otro intento: este ya no cuenta.
        if *current != waiting {
            return;
        }
        let saved = session.and_then(|session| session.save(&app.drive.session_file));
        let signed_in = saved.map(|()| "Sesión iniciada".to_owned());
        *current = signed_in.map_err(Refusal::from).into();
    });
    Ok(Json(json!({ "url": url })))
}

/// Deja de esperar a que alguien dé permiso.
pub(crate) async fn cancel_login(State(app): State<Arc<App>>) -> StatusCode {
    let mut current = app.drive.activity();
    if matches!(*current, Activity::Waiting { .. }) {
        *current = Activity::Idle;
    }
    StatusCode::NO_CONTENT
}

pub(crate) async fn backup(State(app): State<Arc<App>>) -> Result<StatusCode, Refusal> {
    work(app, |drive, library, progress| {
        let report = drive.backup(library, progress)?;
        let uploaded = match report.uploaded {
            0 => "Ningún PDF nuevo que subir".to_owned(),
            1 => "1 PDF subido".to_owned(),
            count => format!("{count} PDF subidos"),
        };
        let metadata = if report.database {
            "metadata al día"
        } else {
            "metadata sin cambios"
        };
        Ok((format!("{uploaded}, {metadata}"), report.failed))
    })
}

/// Baja los PDF que no están en este equipo.
pub(crate) async fn download(State(app): State<Arc<App>>) -> Result<StatusCode, Refusal> {
    work(app, |drive, library, progress| {
        let report = drive.download_missing(library, progress)?;
        Ok((format!("PDF bajados: {}", report.downloaded), report.failed))
    })
}

type Failures = Vec<(FileRecord, DriveError)>;

/// Hace algo con Drive en segundo plano, anotando cómo va.
fn work(
    app: Arc<App>,
    action: impl FnOnce(
        &Drive,
        &mut Library,
        &mut dyn FnMut(Progress<'_>),
    ) -> Result<(String, Failures), DriveError>
    + Send
    + 'static,
) -> Result<StatusCode, Refusal> {
    app.drive.start(Activity::Working {
        name: String::new(),
        number: 0,
        total: 0,
        percent: 0,
    })?;
    thread::spawn(move || {
        let result = (|| {
            let drive = app.drive.connect()?;
            let mut library = Library::open(&app.root)?;
            let (message, failed) = action(&drive, &mut library, &mut |progress| {
                *app.drive.activity() = Activity::Working {
                    name: progress.name.to_owned(),
                    number: progress.number,
                    total: progress.total,
                    percent: progress.bytes * 100 / progress.size.max(1),
                };
            })?;
            match failed.as_slice() {
                [] => Ok(message),
                [(file, error), rest @ ..] => {
                    let name = &file.original_name;
                    let rest = match rest.len() {
                        0 => String::new(),
                        more => format!(" (y {more} más)"),
                    };
                    let message = format!("{message}. Falló «{name}»: {error}{rest}");
                    Err(Refusal::new(StatusCode::BAD_GATEWAY, message))
                }
            }
        })();
        *app.drive.activity() = result.into();
    });
    Ok(StatusCode::ACCEPTED)
}
