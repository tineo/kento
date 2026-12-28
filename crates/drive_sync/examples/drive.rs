//! Respalda una biblioteca en Google Drive y la restaura en otro equipo.
//!
//! ```sh
//! cargo run -p kento-drive-sync --example drive -- login credenciales.json
//! cargo run -p kento-drive-sync --example drive -- backup mi-biblioteca
//! cargo run -p kento-drive-sync --example drive -- restore otra-carpeta
//! ```
//!
//! `docs/google-drive.md` explica de dónde sale `credenciales.json`.

use std::{
    env,
    error::Error,
    fs,
    path::{Path, PathBuf},
    process::ExitCode,
    time::Duration,
};

use kento_core::{FileRecord, Library};
use kento_drive_sync::{Drive, DriveConfig, DriveError, GoogleApp, Progress, Session};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["login", credentials] => login(Path::new(credentials)),
        ["backup", library] => backup(Path::new(library)),
        ["restore", folder] => restore(Path::new(folder)),
        _ => Err("uso: login <credenciales.json> | backup <biblioteca> | restore <carpeta>".into()),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{}", with_causes(error.as_ref()));
            ExitCode::FAILURE
        }
    }
}

fn login(credentials: &Path) -> Result<(), Box<dyn Error>> {
    let app = GoogleApp::from_json(&fs::read_to_string(credentials)?)?;
    let sign_in = app.sign_in()?;
    println!(
        "Abre esta dirección en el navegador y acepta:\n\n{}\n",
        sign_in.url()
    );
    let path = session_file()?;
    sign_in.wait(Duration::from_secs(300))?.save(&path)?;
    println!("Sesión guardada en «{}».", path.display());
    Ok(())
}

fn backup(folder: &Path) -> Result<(), Box<dyn Error>> {
    // `Library::open` crearía una biblioteca vacía si la ruta está mal escrita.
    if !Library::exists(folder) {
        return Err(format!("en «{}» no hay ninguna biblioteca", folder.display()).into());
    }
    let report = connect()?.backup(&mut Library::open(folder)?, &mut show)?;
    show_failures(&report.failed);
    println!("PDF subidos: {}.", report.uploaded);
    println!(
        "Metadata: {}.",
        if report.database {
            "subida"
        } else {
            "sin cambios"
        }
    );
    Ok(())
}

fn restore(folder: &Path) -> Result<(), Box<dyn Error>> {
    let drive = connect()?;
    let report = if Library::exists(folder) {
        drive.download_missing(&mut Library::open(folder)?, &mut show)?
    } else {
        let copies = drive.copies()?;
        for copy in &copies {
            println!(
                "«{}», del {}",
                copy.name,
                copy.saved_at.format("%Y-%m-%d %H:%M UTC")
            );
        }
        let copy = copies
            .first()
            .ok_or("no hay ninguna biblioteca en Google Drive")?;
        println!("Se restaura la primera.");
        drive.restore(copy, folder, &mut show)?.1
    };
    show_failures(&report.failed);
    println!("PDF bajados: {}.", report.downloaded);
    Ok(())
}

fn session_file() -> Result<PathBuf, Box<dyn Error>> {
    let home = env::home_dir().ok_or("no se encuentra la carpeta del usuario")?;
    Ok(home.join(".config/kento/google.json"))
}

fn connect() -> Result<Drive, Box<dyn Error>> {
    let session = Session::load(&session_file()?)?.ok_or("falta iniciar sesión con `login`")?;
    Ok(Drive::connect(session, DriveConfig::default())?)
}

fn show(progress: Progress<'_>) {
    let Progress {
        name,
        number,
        total,
        bytes,
        size,
    } = progress;
    if bytes == size {
        println!("{number}/{total}  {name}");
    }
}

fn show_failures(failed: &[(FileRecord, DriveError)]) {
    for (file, error) in failed {
        eprintln!("«{}»: {}", file.original_name, with_causes(error));
    }
}

fn with_causes(error: &dyn Error) -> String {
    match error.source() {
        Some(cause) => format!("{error}: {}", with_causes(cause)),
        None => error.to_string(),
    }
}
