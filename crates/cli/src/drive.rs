//! Las órdenes de Google Drive.

use std::{
    env, fs,
    io::{self, IsTerminal, Write},
    path::{Path, PathBuf},
    time::Duration,
};

use kento_core::{FileRecord, Library};
use kento_drive_sync::{Drive, DriveConfig, DriveError, GoogleApp, Progress, Session};

use crate::{Result, text, works};

/// Cuánto esperar a que alguien dé permiso en el navegador.
const PATIENCE: Duration = Duration::from_secs(5 * 60);

pub fn login(credentials: &Path, out: &mut dyn Write) -> Result {
    let json = fs::read_to_string(credentials)
        .map_err(|error| format!("no se pudo leer «{}»: {error}", credentials.display()))?;
    let sign_in = GoogleApp::from_json(&json)?.sign_in()?;
    writeln!(
        out,
        "Da permiso en el navegador. Si no se abre solo, ve a esta dirección:\n\n{}\n",
        sign_in.url()
    )?;
    out.flush()?;
    // Sin navegador, queda la dirección.
    let _ = works::open_outside(sign_in.url().as_ref());
    sign_in.wait(PATIENCE)?.save(&session_file()?)?;
    writeln!(out, "Sesión iniciada. Ya puedes usar `kento backup`.")?;
    Ok(())
}

pub fn backup(library: &mut Library, out: &mut dyn Write) -> Result {
    let report = connect()?.backup(library, &mut |progress| show(progress, out))?;
    show_failures(&report.failed, out)?;
    let metadata = if report.database {
        "subida"
    } else {
        "sin cambios"
    };
    writeln!(
        out,
        "PDF subidos: {}. Metadata: {metadata}.",
        report.uploaded
    )?;
    match report.failed.len() {
        0 => Ok(()),
        failed => Err(format!("no se pudieron subir {failed} PDF").into()),
    }
}

/// Si ya hay una biblioteca, solo baja los PDF que falten.
pub fn restore(root: &Path, number: Option<usize>, out: &mut dyn Write) -> Result {
    let drive = connect()?;
    let report = if Library::exists(root) {
        if number.is_some() {
            let root = root.display();
            return Err(
                format!("en «{root}» ya hay una biblioteca: elige otra con --library").into(),
            );
        }
        let mut library = Library::open(root)?;
        drive.download_missing(&mut library, &mut |progress| show(progress, out))?
    } else {
        let copies = drive.copies()?;
        for (n, copy) in copies.iter().enumerate() {
            let date = copy.saved_at.format("%Y-%m-%d %H:%M UTC");
            writeln!(out, "{:>3}. {}, del {date}", n + 1, copy.name)?;
        }
        let number = number.unwrap_or(1);
        let copy = copies.get(number - 1);
        let copy = copy.ok_or("no hay ninguna copia con ese número en Google Drive")?;
        writeln!(out, "Se restaura la {number} en «{}».", root.display())?;
        drive
            .restore(copy, root, &mut |progress| show(progress, out))?
            .1
    };
    show_failures(&report.failed, out)?;
    writeln!(out, "PDF bajados: {}.", report.downloaded)?;
    match report.failed.len() {
        0 => Ok(()),
        failed => Err(format!("no se pudieron bajar {failed} PDF").into()),
    }
}

/// La sesión va aparte de la biblioteca, para que nunca acabe en el respaldo.
pub fn session_file() -> Result<PathBuf> {
    let home = env::home_dir().ok_or("no se encuentra tu carpeta de usuario")?;
    Ok(home.join(".config/kento/google.json"))
}

fn connect() -> Result<Drive> {
    let session = Session::load(&session_file()?)?;
    let session = session.ok_or("falta iniciar sesión: `kento login credenciales.json`")?;
    Ok(Drive::connect(session, config())?)
}

pub fn config() -> DriveConfig {
    let mut config = DriveConfig::default();
    // Para probar el programa entero contra un Google de mentira.
    if let Ok(url) = env::var("KENTO_DRIVE_URL") {
        config.api_url = url;
    }
    config
}

/// Una línea por archivo. En una terminal, además, cuánto lleva.
fn show(progress: Progress<'_>, out: &mut dyn Write) {
    let Progress {
        name,
        number,
        total,
        bytes,
        size,
    } = progress;
    let done = bytes >= size;
    let _ = match (io::stdout().is_terminal(), done) {
        (true, true) => writeln!(out, "\r\x1b[K{number}/{total} {name}"),
        (true, false) => write!(
            out,
            "\r\x1b[K{number}/{total} {name} {} %",
            bytes * 100 / size
        )
        .and_then(|()| out.flush()),
        (false, true) => writeln!(out, "{number}/{total} {name}"),
        (false, false) => Ok(()),
    };
}

fn show_failures(failed: &[(FileRecord, DriveError)], out: &mut dyn Write) -> Result {
    for (file, error) in failed {
        writeln!(
            out,
            "«{}»: {}",
            file.original_name,
            text::with_causes(error)
        )?;
    }
    Ok(())
}
