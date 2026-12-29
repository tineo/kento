//! `kento`, la biblioteca desde la terminal.

mod args;
mod drive;
mod outside;
mod text;
mod works;

use std::{
    env,
    error::Error,
    ffi::OsString,
    io::{self, Write},
    path::{Path, PathBuf},
    process::ExitCode,
    sync::Arc,
};

use args::{Args, Command};
use kento_web::{Options, PANEL_PORT, Server};

type Result<T = ()> = std::result::Result<T, Box<dyn Error>>;

fn main() -> ExitCode {
    let mut out = io::stdout().lock();
    let result = args::parse(env::args_os().skip(1))
        .map_err(Into::into)
        .and_then(|args| run(args, &mut out));
    match result {
        Ok(()) => ExitCode::SUCCESS,
        // Quien leía ya no quiere más, como en `kento list | head`.
        Err(error) if is_broken_pipe(error.as_ref()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = out.flush();
            eprintln!("kento: {}", text::with_causes(error.as_ref()));
            ExitCode::FAILURE
        }
    }
}

fn run(args: Args, out: &mut dyn Write) -> Result {
    let root = root(args.library)?;
    let existing = || works::library(&root);
    match args.command {
        Command::Help => write!(out, "{}", args::HELP)?,
        Command::Version => writeln!(out, "kento {}", env!("CARGO_PKG_VERSION"))?,
        Command::Ui { port, browser } => ui(&root, port, browser, out)?,
        Command::Add { pdfs, offline } => works::add(&root, &pdfs, offline, out)?,
        Command::List => works::list(&existing()?, out)?,
        Command::Search(words) => works::search(&existing()?, &words, out)?,
        Command::Open(item) => works::open(&existing()?, item, out)?,
        Command::Show(item) => works::show(&existing()?, item, out)?,
        Command::Use {
            item,
            field,
            source,
        } => works::use_proposal(&mut existing()?, item, field, source, out)?,
        Command::Edit { item, field, value } => {
            works::edit(&mut existing()?, item, field, &value, out)?;
        }
        Command::Confirm(item) => works::confirm(&mut existing()?, item, out)?,
        Command::Reopen(item) => works::reopen(&mut existing()?, item, out)?,
        Command::Refresh(items) => works::refresh(&mut existing()?, &items, out)?,
        Command::Remove { item, sure } => works::remove(&mut existing()?, item, sure, out)?,
        Command::Duplicates => works::duplicates(&existing()?, out)?,
        Command::Merge {
            keep,
            discard,
            sure,
        } => works::merge(&mut existing()?, keep, discard, sure, out)?,
        Command::Distinct(a, b) => works::distinct(&mut existing()?, a, b, out)?,
        Command::Export { what, format } => works::export(&existing()?, what, format, out)?,
        Command::Login {
            credentials,
            browser,
        } => drive::login(&credentials, browser, out)?,
        Command::Backup => drive::backup(&mut existing()?, out)?,
        Command::Restore(copy) => drive::restore(&root, copy, out)?,
    }
    Ok(())
}

/// Abre la biblioteca en el navegador, y la atiende hasta que se pulse Ctrl-C.
fn ui(root: &Path, port: u16, browser: Option<OsString>, out: &mut dyn Write) -> Result {
    let server = Server::bind(
        root,
        Options {
            port,
            panel_port: PANEL_PORT,
            extractor: Arc::new(works::online()?),
            session_file: drive::session_file()?,
            drive: drive::config(),
        },
    )?;
    writeln!(
        out,
        "Kento se abre en el navegador. Si no se abre solo, o si cierras la pestaña, ve a esta\n\
         dirección:\n\n{}\n\nPara cerrarlo, pulsa Ctrl-C.",
        server.url()
    )?;
    out.flush()?;
    outside::browse(&server.entry_url(), browser);
    Ok(server.run()?)
}

fn root(chosen: Option<PathBuf>) -> Result<PathBuf> {
    if let Some(root) = chosen.or_else(|| env::var_os("KENTO_LIBRARY").map(Into::into)) {
        return Ok(root);
    }
    let home = env::home_dir().ok_or("no se encuentra tu carpeta de usuario")?;
    Ok(home.join("Kento"))
}

fn is_broken_pipe(error: &(dyn Error + 'static)) -> bool {
    let error = error.downcast_ref::<io::Error>();
    error.is_some_and(|error| error.kind() == io::ErrorKind::BrokenPipe)
}
