//! El programa entero, como se usa en la terminal. Los PDF los lee Poppler, y Google es el
//! de mentira de `kento-drive-sync`.

#[allow(dead_code)]
#[path = "../../drive_sync/tests/drive/google.rs"]
mod google;
#[path = "../../extractor/tests/extract/pdf.rs"]
mod pdf;

use std::{
    error::Error,
    fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpStream,
    path::PathBuf,
    process::{Command, Stdio},
};

use google::Google;
use reqwest::Url;
use serde_json::json;
use tempfile::TempDir;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

/// Lo que se ve al ejecutar una orden.
struct Seen {
    ok: bool,
    /// Lo que sale por pantalla, errores incluidos.
    text: String,
}

/// Una terminal con su propia carpeta de usuario.
struct Terminal {
    home: TempDir,
}

impl Terminal {
    fn new() -> TestResult<Self> {
        Ok(Self {
            home: tempfile::tempdir()?,
        })
    }

    fn command(&self, line: &[&str]) -> Command {
        let mut command = Command::new(env!("CARGO_BIN_EXE_kento"));
        command
            .args(line)
            .current_dir(self.home.path())
            .env("HOME", self.home.path())
            .env_remove("KENTO_LIBRARY");
        command
    }

    fn run(&self, line: &[&str]) -> TestResult<Seen> {
        self.answer(line, "")
    }

    /// Ejecuta una orden y contesta eso a lo que pregunte.
    fn answer(&self, line: &[&str], answer: &str) -> TestResult<Seen> {
        run(&mut self.command(line), answer)
    }

    /// Ejecuta una orden que tiene que salir bien.
    fn ok(&self, line: &[&str]) -> TestResult<String> {
        let seen = self.run(line)?;
        assert!(seen.ok, "{line:?}: {}", seen.text);
        Ok(seen.text)
    }

    /// Ejecuta una orden que tiene que fallar.
    fn fails(&self, line: &[&str]) -> TestResult<String> {
        let seen = self.run(line)?;
        assert!(!seen.ok, "{line:?}: {}", seen.text);
        Ok(seen.text)
    }

    fn article(&self, name: &str, title: &str, doi: &str) -> TestResult<PathBuf> {
        let page = [
            (20, title),
            (11, "Ana Paz"),
            (10, doi),
            (12, "Resumen"),
            (10, "Se midió el mercurio en los relaves de tres lagunas."),
        ];
        let path = self.home.path().join(name);
        fs::write(&path, pdf::write(&[], &[&page]))?;
        Ok(path)
    }

    /// Una biblioteca con dos artículos del mismo DOI.
    fn with_two_versions() -> TestResult<Self> {
        let terminal = Self::new()?;
        terminal.article("preprint.pdf", "Relaves en Puno", "doi:10.1234/relaves")?;
        terminal.article(
            "final.pdf",
            "Mercurio en lagunas de Puno",
            "doi:10.1234/relaves",
        )?;
        terminal.ok(&["add", "--offline", "preprint.pdf", "final.pdf"])?;
        Ok(terminal)
    }
}

fn run(command: &mut Command, answer: &str) -> TestResult<Seen> {
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    if let Some(mut stdin) = child.stdin.take() {
        // Puede terminar sin haber preguntado nada.
        let _ = stdin.write_all(answer.as_bytes());
    }
    let output = child.wait_with_output()?;
    let text = [output.stdout, output.stderr].concat();
    Ok(Seen {
        ok: output.status.success(),
        text: String::from_utf8(text)?,
    })
}

fn assert_contains(text: &str, expected: &[&str]) {
    for expected in expected {
        assert!(text.contains(expected), "falta «{expected}» en:\n{text}");
    }
}

#[test]
fn it_explains_itself() -> TestResult {
    let terminal = Terminal::new()?;
    let help = terminal.ok(&[])?;
    assert_contains(&help, &["Uso: kento", "add PDF...", "backup", "~/Kento"]);
    assert_eq!(terminal.ok(&["--help"])?, help);
    let version = concat!("kento ", env!("CARGO_PKG_VERSION"), "\n");
    assert_eq!(terminal.ok(&["--version"])?, version);
    assert_contains(
        &terminal.fails(&["borrar"])?,
        &["no existe la orden «borrar»"],
    );

    // Mirar no crea nada: solo `add`.
    assert_contains(
        &terminal.fails(&["list"])?,
        &["todavía no hay una biblioteca", "kento add"],
    );
    assert_eq!(fs::read_dir(terminal.home.path())?.count(), 0);
    Ok(())
}

#[test]
fn a_paper_goes_from_the_pdf_to_the_library() -> TestResult {
    let terminal = Terminal::new()?;
    terminal.article(
        "relaves.pdf",
        "Mercurio en lagunas de Puno",
        "doi:10.1234/relaves",
    )?;
    fs::write(terminal.home.path().join("notas.txt"), "no soy un PDF")?;

    let seen = terminal.run(&[
        "add",
        "--offline",
        "relaves.pdf",
        "notas.txt",
        "relaves.pdf",
    ])?;
    assert!(!seen.ok, "uno no se pudo añadir");
    assert_contains(
        &seen.text,
        &[
            "Biblioteca nueva",
            "Obra 1: Mercurio en lagunas de Puno",
            "«notas.txt» no es un PDF",
            "Ya estaba: es la obra 1.",
            "sin añadir: 1 de 3",
        ],
    );
    assert!(terminal.home.path().join("Kento/kento.db").exists());

    let list = terminal.ok(&["list"])?;
    assert_contains(
        &list,
        &[
            "1   Mercurio en lagunas de Puno",
            "Obras: 1. Por confirmar: 1.",
        ],
    );
    assert_contains(
        &terminal.ok(&["search", "relaves", "laguna"])?,
        &["Mercurio en lagunas"],
    );
    assert_contains(
        &terminal.ok(&["search", "volcanes"])?,
        &["Nada con «volcanes»"],
    );

    let show = terminal.ok(&["show", "1"])?;
    assert_contains(
        &show,
        &[
            "sin confirmar",
            "10.1234/relaves [pdf]",
            "relaves.pdf (sin respaldar)",
        ],
    );
    assert_contains(&terminal.fails(&["show", "9"])?, &["no existe la obra 9"]);
    let nothing = terminal.fails(&["use", "1", "título", "crossref"])?;
    assert_contains(&nothing, &["crossref no dice nada de «título»"]);
    assert_contains(
        &terminal.ok(&["use", "1", "titulo", "pdf"])?,
        &["Mercurio en lagunas"],
    );

    let edited = terminal.ok(&["edit", "1", "autores", "Paz Soto, Ana; OMS"])?;
    assert_contains(&edited, &["Paz Soto, Ana; OMS [a mano]"]);
    assert_contains(
        &terminal.ok(&["edit", "1", "tipo", "ponencia"])?,
        &["tipo", "ponencia"],
    );
    assert_contains(
        &terminal.fails(&["edit", "1", "fecha", "ayer"])?,
        &["2021-05-30"],
    );
    assert_contains(&terminal.ok(&["edit", "1", "volumen", ""])?, &["(vacío)"]);

    assert_contains(&terminal.ok(&["confirm", "1"])?, &["Obra 1 confirmada"]);
    assert_contains(
        &terminal.ok(&["list"])?,
        &["1 ✓ Mercurio", "Por confirmar: 0."],
    );
    terminal.ok(&["reopen", "1"])?;
    assert_contains(&terminal.ok(&["show", "1"])?, &["sin confirmar"]);
    Ok(())
}

#[test]
fn the_library_can_be_anywhere() -> TestResult {
    let terminal = Terminal::new()?;
    terminal.article("a.pdf", "Relaves en Puno", "")?;
    terminal.ok(&["add", "a.pdf", "--offline", "--library", "otra carpeta"])?;
    terminal.fails(&["list"])?;
    let mut command = terminal.command(&["list"]);
    let seen = run(command.env("KENTO_LIBRARY", "otra carpeta"), "")?;
    assert_contains(&seen.text, &["Relaves en Puno"]);
    Ok(())
}

#[test]
fn two_versions_are_joined_only_after_asking() -> TestResult {
    let terminal = Terminal::with_two_versions()?;
    let pairs = terminal.ok(&["duplicates"])?;
    assert_contains(
        &pairs,
        &["mismo DOI", "kento merge 1 2", "kento distinct 1 2"],
    );

    for no in ["n\n", "\n", ""] {
        let seen = terminal.answer(&["merge", "2", "1"], no)?;
        assert_contains(
            &seen.text,
            &["No se puede deshacer", "No se ha tocado nada"],
        );
    }
    let seen = terminal.answer(&["merge", "2", "1"], "sí\n")?;
    assert_contains(&seen.text, &["Unidas en la obra 2"]);
    let show = terminal.ok(&["show", "2"])?;
    assert_contains(&show, &["Mercurio en lagunas", "preprint.pdf", "final.pdf"]);
    assert_contains(
        &terminal.ok(&["duplicates"])?,
        &["No hay obras que parezcan la misma"],
    );
    assert_contains(
        &terminal.fails(&["merge", "2", "2", "--yes"])?,
        &["consigo misma"],
    );

    let terminal = Terminal::with_two_versions()?;
    terminal.ok(&["distinct", "1", "2"])?;
    assert_contains(&terminal.ok(&["duplicates"])?, &["No hay obras"]);
    terminal.ok(&["merge", "1", "2", "--yes"])?;
    assert_contains(&terminal.fails(&["show", "2"])?, &["no existe la obra 2"]);
    Ok(())
}

#[test]
fn without_poppler_it_says_how_to_get_it() -> TestResult {
    let terminal = Terminal::new()?;
    terminal.article("a.pdf", "Relaves en Puno", "")?;
    let mut command = terminal.command(&["add", "--offline", "a.pdf", "a.pdf"]);
    let seen = run(command.env("PATH", terminal.home.path()), "")?;
    assert!(!seen.ok);
    assert_contains(
        &seen.text,
        &[
            "Poppler",
            "brew install poppler",
            "apt install poppler-utils",
        ],
    );
    assert_eq!(
        seen.text.matches("pdftotext").count(),
        1,
        "una vez basta: {}",
        seen.text
    );
    Ok(())
}

/// Se abre, atiende a quien trae la clave y se cierra con Ctrl-C.
#[cfg(unix)]
#[test]
fn the_interface_opens_and_closes() -> TestResult {
    let terminal = Terminal::new()?;
    // Sin PATH no encuentra un navegador que abrir de verdad.
    let mut child = terminal
        .command(&["ui"])
        .env("PATH", terminal.home.path())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut output = BufReader::new(child.stdout.take().ok_or("sin salida")?);
    let mut line = String::new();
    while !line.starts_with("http") {
        line.clear();
        assert!(output.read_line(&mut line)? > 0, "no dio ninguna dirección");
    }
    let address = Url::parse(line.trim())?;
    let mut stream = TcpStream::connect((
        address.host_str().ok_or("sin equipo")?,
        address.port().ok_or("sin puerto")?,
    ))?;
    let key = address.query().ok_or("sin clave")?;
    let host = address.authority();
    write!(
        stream,
        "GET /?{key} HTTP/1.1\r\nHost: {host}\r\nConnection: close\r\n\r\n"
    )?;
    let mut answer = String::new();
    stream.read_to_string(&mut answer)?;
    assert!(answer.starts_with("HTTP/1.1 303"), "{answer}");
    assert!(terminal.home.path().join("Kento/kento.db").exists());

    let stopped = Command::new("kill")
        .args(["-INT", &child.id().to_string()])
        .status()?;
    assert!(stopped.success());
    assert!(child.wait()?.success(), "Ctrl-C no es un error");
    Ok(())
}

/// Como en `kento list | head`: que nadie siga leyendo no es un error.
#[test]
fn a_closed_pipe_is_not_an_error() -> TestResult {
    let terminal = Terminal::new()?;
    let mut child = terminal
        .command(&["help"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    drop(child.stdout.take());
    let output = child.wait_with_output()?;
    assert_eq!(String::from_utf8(output.stderr)?, "");
    assert!(output.status.success());
    Ok(())
}

#[test]
fn a_work_is_removed_only_after_asking() -> TestResult {
    let terminal = Terminal::with_two_versions()?;
    let seen = terminal.answer(&["remove", "1"], "n\n")?;
    let lines = [
        "1   Relaves en Puno",
        "su PDF (preprint.pdf)",
        "No se ha tocado nada.",
    ];
    assert_contains(&seen.text, &lines);
    assert_contains(&terminal.ok(&["list"])?, &["Obras: 2."]);

    let seen = terminal.answer(&["remove", "1"], "sí\n")?;
    assert_contains(&seen.text, &["¿Borrarla? [s/N]", "Borrada la obra 1."]);
    assert_contains(&terminal.ok(&["list"])?, &["Obras: 1."]);
    assert!(terminal.home.path().join("preprint.pdf").exists());
    assert_contains(&terminal.fails(&["remove", "1"])?, &["no existe la obra 1"]);
    terminal.ok(&["remove", "2", "--yes"])?;
    assert_contains(&terminal.ok(&["list"])?, &["Obras: 0."]);
    Ok(())
}

/// Las referencias van a un archivo, y los avisos tienen que quedar fuera de él.
#[test]
fn references_are_exported_apart_from_the_notes() -> TestResult {
    let terminal = Terminal::with_two_versions()?;
    terminal.ok(&["edit", "1", "autores", "Ana Paz Soto"])?;
    terminal.ok(&["edit", "2", "autores", "Quispe, José"])?;
    terminal.ok(&["confirm", "2"])?;
    let export = |line: &[&str]| -> TestResult<(String, String)> {
        let output = terminal.command(line).output()?;
        assert!(output.status.success());
        Ok((
            String::from_utf8(output.stdout)?,
            String::from_utf8(output.stderr)?,
        ))
    };

    let (references, notes) = export(&["export"])?;
    assert!(
        references.starts_with("@article{anarelaves,\n"),
        "{references}"
    );
    assert_eq!(references.matches("\n@").count(), 1, "{references}");
    assert!(references.ends_with("}\n"), "{references}");
    assert_contains(
        &notes,
        &[
            "Les falta algún dato para citarlas: 1, 2.",
            "del apellido: 1.",
        ],
    );

    let (confirmed, _) = export(&["export", "--confirmed"])?;
    assert_eq!(confirmed, export(&["export", "2"])?.0);
    assert_contains(
        &confirmed,
        &["@article{quispemercurio,", "doi = {10.1234/relaves}"],
    );
    let (json, _) = export(&["export", "2", "--csl"])?;
    let json: serde_json::Value = serde_json::from_str(&json)?;
    assert_eq!(json[0]["DOI"], "10.1234/relaves");
    assert_contains(&terminal.fails(&["export", "9"])?, &["no existe la obra 9"]);
    Ok(())
}

/// Lo que no se puede leer también se guarda, y se reconoce por el nombre del archivo.
#[test]
fn a_protected_pdf_is_added_without_metadata() -> TestResult {
    let terminal = Terminal::new()?;
    fs::write(terminal.home.path().join("clave.pdf"), pdf::protected())?;
    let seen = terminal.ok(&["add", "--offline", "clave.pdf"])?;
    let lines = [
        "Obra 1: clave.pdf (sin título)",
        "Aviso: El PDF está protegido con contraseña.",
    ];
    assert_contains(&seen, &lines);
    assert_contains(&terminal.ok(&["list"])?, &["clave.pdf (sin título)"]);
    terminal.ok(&["edit", "1", "titulo", "Relaves"])?;
    assert_contains(&terminal.ok(&["list"])?, &["    1   Relaves"]);
    Ok(())
}

#[test]
fn a_library_goes_to_drive_and_comes_back() -> TestResult {
    let google = Google::start()?;
    let terminal = Terminal::with_two_versions()?;
    let online = |line: &[&str]| -> TestResult<Seen> {
        run(
            terminal.command(line).env("KENTO_DRIVE_URL", &google.url),
            "",
        )
    };
    assert_contains(
        &online(&["backup"])?.text,
        &["falta iniciar sesión", "kento login"],
    );
    login(&terminal, &google)?;

    let seen = online(&["backup"])?;
    assert_contains(
        &seen.text,
        &["preprint.pdf", "PDF subidos: 2. Metadata: subida."],
    );
    assert_contains(
        &online(&["backup"])?.text,
        &["PDF subidos: 0. Metadata: sin cambios."],
    );
    assert_contains(&terminal.ok(&["show", "1"])?, &["respaldado en Drive"]);

    let seen = online(&["restore", "--library", "nueva"])?;
    assert_contains(&seen.text, &["1. Kento, del 2026-", "PDF bajados: 2."]);
    let list = terminal.ok(&["list", "--library", "nueva"])?;
    assert_eq!(list, terminal.ok(&["list"])?);
    // Con la biblioteca ya ahí, solo baja lo que falte.
    assert_contains(
        &online(&["restore", "--library", "nueva"])?.text,
        &["PDF bajados: 0."],
    );
    let seen = online(&["restore", "2", "--library", "nueva"])?;
    assert_contains(&seen.text, &["ya hay una biblioteca"]);
    let seen = online(&["restore", "2", "--library", "otra"])?;
    assert_contains(&seen.text, &["no hay ninguna copia con ese número"]);
    Ok(())
}

/// Inicia sesión haciendo también de navegador.
fn login(terminal: &Terminal, google: &Google) -> TestResult {
    let app = json!({"installed": {
        "client_id": "app",
        "client_secret": "secreto",
        "auth_uri": format!("{}/auth", google.url),
        "token_uri": format!("{}/token", google.url),
    }});
    fs::write(
        terminal.home.path().join("credenciales.json"),
        app.to_string(),
    )?;
    // Sin PATH no encuentra un navegador que abrir de verdad.
    let mut child = terminal
        .command(&["login", "credenciales.json"])
        .env("PATH", terminal.home.path())
        .stdout(Stdio::piped())
        .spawn()?;
    let mut output = BufReader::new(child.stdout.take().ok_or("sin salida")?);
    let mut line = String::new();
    while !line.starts_with("http") {
        line.clear();
        assert!(output.read_line(&mut line)? > 0, "no dio ninguna dirección");
    }

    let url = Url::parse(line.trim())?;
    let param = |name: &str| -> TestResult<String> {
        let mut pairs = url.query_pairs();
        let value = pairs.find_map(|(key, value)| (key == name).then(|| value.into_owned()));
        Ok(value.ok_or_else(|| format!("falta {name}"))?)
    };
    let redirect = param("redirect_uri")?;
    google.world().sign_in = Some((param("code_challenge")?, redirect.clone()));
    let mut stream = TcpStream::connect(redirect.trim_start_matches("http://"))?;
    let path = format!("/?state={}&code=codigo", param("state")?);
    write!(stream, "GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n")?;
    let mut page = String::new();
    stream.read_to_string(&mut page)?;

    let mut rest = String::new();
    output.read_to_string(&mut rest)?;
    assert!(child.wait()?.success());
    assert_contains(&rest, &["Sesión iniciada"]);
    assert!(
        terminal
            .home
            .path()
            .join(".config/kento/google.json")
            .exists()
    );
    Ok(())
}
