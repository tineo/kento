//! Lo que se abre con otro programa: los PDF y, en el navegador, las direcciones.

#[cfg(unix)]
use std::os::unix::process::CommandExt;
use std::{
    env,
    ffi::{OsStr, OsString},
    io,
    process::{Command, Stdio},
};

use crate::Result;

const MAC: bool = cfg!(target_os = "macos");

/// Abre un archivo o una dirección con el programa que le toque en este equipo.
pub fn open(target: &OsStr) -> Result {
    launch(Command::new(if MAC { "open" } else { "xdg-open" }).arg(target))
}

/// Abre una dirección en el navegador elegido, con la opción o con la variable. Si no se eligió
/// ninguno, en el de siempre.
///
/// Que no se pueda no es el final, porque la dirección ya está en la terminal.
pub fn browse(address: &str, chosen: Option<OsString>) {
    let chosen = chosen.or_else(|| env::var_os("KENTO_BROWSER"));
    let Some(name) = chosen.filter(|name| !name.is_empty()) else {
        let _ = open(address.as_ref());
        return;
    };
    if let Err(error) = launch(browser(&name, MAC).arg(address)) {
        eprintln!("kento: {error}");
    }
}

/// La orden que abre ese navegador: su programa o, en un Mac, su aplicación.
fn browser(name: &OsStr, mac: bool) -> Command {
    let lowercase = name.to_ascii_lowercase();
    let name = match (lowercase.to_str(), mac) {
        (Some("chrome"), false) => "google-chrome".as_ref(),
        (Some("chrome"), true) => "Google Chrome".as_ref(),
        (Some("firefox"), false) => "firefox".as_ref(),
        (Some("firefox"), true) => "Firefox".as_ref(),
        _ => name,
    };
    if !mac {
        return Command::new(name);
    }
    let mut command = Command::new("open");
    command.arg("-a").arg(name);
    command
}

/// Lo deja por su cuenta: en una terminal, Ctrl-C le llega a todo el grupo de Kento, y cerrar
/// Kento no debe cerrar el navegador.
fn launch(command: &mut Command) -> Result {
    #[cfg(unix)]
    command.process_group(0);
    command.stdin(Stdio::null()).stdout(Stdio::null());
    // Los navegadores escriben ahí de todo. En un Mac, `open` solo dice lo que falla.
    if !MAC {
        command.stderr(Stdio::null());
    }
    command.spawn().map_err(|error| {
        let program = command.get_program().display();
        match error.kind() {
            io::ErrorKind::NotFound => format!("no se encuentra el programa «{program}»"),
            _ => format!("no se pudo abrir con «{program}»: {error}"),
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::browser;

    #[test]
    fn each_system_has_its_name_for_a_browser() {
        for (name, program, application) in [
            ("chrome", "google-chrome", "Google Chrome"),
            ("Firefox", "firefox", "Firefox"),
            ("chromium", "chromium", "chromium"),
            ("/opt/Zen/zen", "/opt/Zen/zen", "/opt/Zen/zen"),
        ] {
            let linux = browser(name.as_ref(), false);
            assert_eq!(linux.get_program(), program);
            assert_eq!(linux.get_args().count(), 0);
            let mac = browser(name.as_ref(), true);
            assert_eq!(mac.get_program(), "open");
            assert_eq!(mac.get_args().collect::<Vec<_>>(), ["-a", application]);
        }
    }
}
