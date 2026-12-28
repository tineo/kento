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
#[derive(Clone, Default, Serialize)]
#[serde(tag = "state", rename_all = "lowercase")]
pub(crate) enum Activity {
    #[default]
    Idle,
    /// A la espera de que alguien dé permiso.
    Waiting,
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

impl Connection {
    fn activity(&self) -> MutexGuard<'_, Activity> {
        self.activity.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Empieza algo si no hay nada en marcha.
    fn start(&self, activity: Activity) -> Result<(), Refusal> {
        let mut current = self.activity();
        if matches!(*current, Activity::Waiting | Activity::Working { .. }) {
            let message = "ya hay algo en marcha con Google Drive";
            return Err(Refusal::new(StatusCode::CONFLICT, message));
        }
        *current = activity;
        Ok(())
    }

    fn finish(&self, result: Result<String, Refusal>) {
        *self.activity() = match result {
            Ok(message) => Activity::Done { message },
            Err(refusal) => Activity::Failed {
                message: refusal.into_message(),
            },
        };
    }

    fn connect(&self) -> Result<Drive, Refusal> {
        let session = Session::load(&self.session_file)?;
        let missing = || Refusal::new(StatusCode::UNAUTHORIZED, "falta iniciar sesión en Google");
        Ok(Drive::connect(
            session.ok_or_else(missing)?,
            self.config.clone(),
        )?)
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

/// Empieza a iniciar sesión con las credenciales que llegan. Devuelve la página de Google
/// donde hay que dar permiso.
pub(crate) async fn login(
    State(app): State<Arc<App>>,
    body: Bytes,
) -> Result<Json<Value>, Refusal> {
    let google = GoogleApp::from_json(api::as_text(&body)?);
    let google = google
        .map_err(|error| Refusal::new(StatusCode::UNPROCESSABLE_ENTITY, error.to_string()))?;
    let sign_in = google.sign_in()?;
    app.drive.start(Activity::Waiting)?;
    let url = sign_in.url().to_owned();
    thread::spawn(move || {
        let session = sign_in.wait(PATIENCE);
        let saved = session.and_then(|session| session.save(&app.drive.session_file));
        let signed_in = saved.map(|()| "Sesión iniciada".to_owned());
        app.drive.finish(signed_in.map_err(Into::into));
    });
    Ok(Json(json!({ "url": url })))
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
        app.drive.finish(result);
    });
    Ok(StatusCode::ACCEPTED)
}
