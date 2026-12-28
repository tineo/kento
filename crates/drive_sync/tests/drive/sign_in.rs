use std::{
    fs,
    io::{Read, Write},
    net::TcpStream,
    thread,
    time::{Duration, Instant},
};

use kento_drive_sync::{Drive, DriveConfig, DriveError, GoogleApp, Session, SignIn};
use reqwest::Url;

use crate::{
    Bench, TestResult,
    google::{Google, SCOPE},
};

/// Lo que haría el navegador al volver de la página de Google.
struct Browser {
    address: String,
    state: String,
}

impl Browser {
    /// Abre la página, con lo que Google apunta quién pregunta y adónde tiene que volver.
    fn open(sign_in: &SignIn, google: &Google) -> TestResult<Self> {
        let url = Url::parse(sign_in.url())?;
        assert_eq!(url.path(), "/auth");
        let param = |name: &str| -> TestResult<String> {
            let value = url.query_pairs().find(|(key, _)| key == name);
            Ok(value.ok_or_else(|| format!("falta {name}"))?.1.into_owned())
        };
        assert_eq!(param("client_id")?, "app");
        assert_eq!(param("response_type")?, "code");
        assert_eq!(param("scope")?, SCOPE);
        assert_eq!(param("code_challenge_method")?, "S256");
        let redirect = param("redirect_uri")?;
        google.world().sign_in = Some((param("code_challenge")?, redirect.clone()));
        Ok(Self {
            address: redirect
                .strip_prefix("http://")
                .ok_or("no es local")?
                .to_owned(),
            state: param("state")?,
        })
    }

    fn visit(&self, path: &str) -> TestResult<String> {
        let mut stream = TcpStream::connect(&self.address)?;
        write!(
            stream,
            "GET {path} HTTP/1.1\r\nHost: {}\r\n\r\n",
            self.address
        )?;
        let mut page = String::new();
        stream.read_to_string(&mut page)?;
        Ok(page)
    }

    fn come_back(&self, params: &str) -> TestResult<String> {
        self.visit(&format!("/?state={}&{params}", self.state))
    }
}

/// Inicia sesión mientras el navegador hace lo suyo. Devuelve también la última página.
fn sign_in(
    google: &Google,
    browse: impl FnOnce(&Browser) -> TestResult<String> + Send,
) -> TestResult<(Result<Session, DriveError>, String)> {
    let sign_in = google.app()?.sign_in()?;
    let browser = Browser::open(&sign_in, google)?;
    thread::scope(|scope| {
        let browsing = scope.spawn(|| browse(&browser).map_err(|error| error.to_string()));
        let session = sign_in.wait(Duration::from_secs(10));
        let page = browsing.join().map_err(|_| "falló el navegador")??;
        Ok((session, page))
    })
}

#[test]
fn a_permission_becomes_a_lasting_session() -> TestResult {
    let google = Google::start()?;
    let (session, page) = sign_in(&google, |browser| browser.come_back("code=codigo&scope=x"))?;
    assert!(page.starts_with("HTTP/1.1 200 OK"), "{page}");
    assert!(page.contains("Ya puedes cerrar esta pestaña"), "{page}");

    let folder = tempfile::tempdir()?;
    let path = folder.path().join("kento/sesion.json");
    assert!(Session::load(&path)?.is_none());
    session?.save(&path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
    }

    let session = Session::load(&path)?.ok_or("no se guardó")?;
    let config = DriveConfig {
        api_url: google.url.clone(),
        ..DriveConfig::default()
    };
    let mut bench = Bench::with_two_pdfs()?;
    let report = Drive::connect(session, config)?.backup(&mut bench.library, &mut |_| {})?;
    assert_eq!(report.uploaded, 2);

    // Una sesión nueva sustituye a la anterior, y un archivo roto se nota.
    google.session()?.save(&path)?;
    assert!(Session::load(&path)?.is_some());
    fs::write(&path, "{}")?;
    assert!(matches!(Session::load(&path), Err(DriveError::File { .. })));
    Ok(())
}

#[test]
fn only_the_expected_answer_counts() -> TestResult {
    let google = Google::start()?;
    let (session, _) = sign_in(&google, |browser| {
        // Los navegadores abren conexiones que no usan y piden el icono de la página.
        let _idle = TcpStream::connect(&browser.address)?;
        for path in [
            "/favicon.ico",
            "/?code=codigo",
            "/?state=otro&code=robado",
            "/?state=otro&error=access_denied",
        ] {
            let page = browser.visit(path)?;
            assert!(page.starts_with("HTTP/1.1 404"), "{path}: {page}");
        }
        browser.come_back("code=codigo")
    })?;
    assert!(session.is_ok());
    Ok(())
}

#[test]
fn without_permission_there_is_no_session() -> TestResult {
    let google = Google::start()?;
    let (session, page) = sign_in(&google, |browser| browser.come_back("error=access_denied"))?;
    assert!(matches!(session, Err(DriveError::Denied)));
    assert!(page.contains("No se dio permiso"), "{page}");

    let (session, _) = sign_in(&google, |browser| browser.come_back("error=server_error"))?;
    assert!(matches!(session, Err(DriveError::Refused(error)) if error == "server_error"));

    // Aceptó, pero sin marcar el acceso a Drive.
    google.world().granted = "openid".into();
    let (session, _) = sign_in(&google, |browser| browser.come_back("code=codigo"))?;
    assert!(matches!(session, Err(DriveError::Denied)));

    let (session, _) = sign_in(&google, |browser| browser.come_back("code=caducado"))?;
    assert!(matches!(session, Err(DriveError::Expired)));

    let start = Instant::now();
    let waited = google.app()?.sign_in()?.wait(Duration::from_millis(1));
    assert!(matches!(waited, Err(DriveError::TimedOut)));
    assert!(start.elapsed() < Duration::from_secs(5));
    Ok(())
}

#[test]
fn every_attempt_uses_new_secrets() -> TestResult {
    let google = Google::start()?;
    let first = google.app()?.sign_in()?;
    let second = google.app()?.sign_in()?;
    let secrets = |sign_in: &SignIn| -> TestResult<Vec<String>> {
        let url = Url::parse(sign_in.url())?;
        let pairs = url.query_pairs();
        let secrets = pairs.filter(|(key, _)| key == "state" || key == "code_challenge");
        Ok(secrets.map(|(_, value)| value.into_owned()).collect())
    };
    let (first, second) = (secrets(&first)?, secrets(&second)?);
    // 256 bits en base64.
    assert!(first.iter().chain(&second).all(|secret| secret.len() == 43));
    assert!(first.iter().all(|secret| !second.contains(secret)));
    Ok(())
}

#[test]
fn other_kinds_of_credentials_are_rejected() {
    for json in [
        "",
        "{}",
        r#"{"web": {"client_id": "a", "client_secret": "b", "auth_uri": "c", "token_uri": "d"}}"#,
        r#"{"installed": {"client_id": "a"}}"#,
        r#"{"type": "service_account"}"#,
    ] {
        assert!(
            matches!(GoogleApp::from_json(json), Err(DriveError::BadCredentials)),
            "{json}"
        );
    }
}

/// Google puede anular un token antes de tiempo.
#[test]
fn a_cancelled_access_is_renewed() -> TestResult {
    let google = Google::start()?;
    let drive = google.drive()?;
    let mut bench = Bench::with_two_pdfs()?;
    drive.copies()?;
    google.world().access += 1;
    assert_eq!(drive.backup(&mut bench.library, &mut |_| {})?.uploaded, 2);
    bench.assert_backed_up(&google, "renovado")
}

/// Un token vale una hora, y una biblioteca grande puede tardar más en subir.
#[test]
fn the_access_is_renewed_before_it_expires() -> TestResult {
    let renewals = |expires_in| -> TestResult<(usize, usize)> {
        let google = Google::start()?;
        google.world().expires_in = expires_in;
        Bench::with_two_pdfs()?.backup(&google)??;
        let world = google.world();
        let tokens = world
            .log
            .iter()
            .filter(|line| line.contains("/token"))
            .count();
        Ok((tokens, world.log.len() - tokens))
    };
    let (tokens, others) = renewals(3599)?;
    assert_eq!(tokens, 1);
    // Con menos de un minuto de vida, no da para la siguiente petición.
    assert_eq!(renewals(59)?, (others, others));
    Ok(())
}
