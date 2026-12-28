//! El respaldo de una biblioteca en Google Drive, a demanda.
//!
//! [`GoogleApp`] inicia la sesión, que se guarda para las siguientes veces. Con ella,
//! [`Drive`] sube lo que falte y restaura la biblioteca en otro equipo. Nada se sube dos
//! veces: lo que identifica a un archivo es su contenido.
//!
//! ```no_run
//! use std::{fs, path::Path, time::Duration};
//!
//! use kento_core::Library;
//! use kento_drive_sync::{Drive, DriveConfig, GoogleApp};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let app = GoogleApp::from_json(&fs::read_to_string("credenciales.json")?)?;
//! let sign_in = app.sign_in()?;
//! println!("Da permiso en {}", sign_in.url());
//! let session = sign_in.wait(Duration::from_secs(300))?;
//!
//! let drive = Drive::connect(session, DriveConfig::default())?;
//! let mut library = Library::open(Path::new("mi-biblioteca"))?;
//! let report = drive.backup(&mut library, &mut |_| {})?;
//! println!("{} PDF subidos", report.uploaded);
//! # Ok(())
//! # }
//! ```

mod auth;
mod backup;
mod drive;
mod error;

pub use auth::{GoogleApp, Session, SignIn};
pub use backup::{BackupReport, DownloadReport, LibraryCopy, Progress};
pub use drive::{Drive, DriveConfig};
pub use error::DriveError;

const USER_AGENT: &str = concat!("kento/", env!("CARGO_PKG_VERSION"));
