//! El panel de Google Docs y la ventana que abre de Kento: el panel, en un navegador de mentira, y
//! Kento, de verdad.

mod bench;

use std::{fs, net::TcpListener, time::Duration};

use aws_lc_rs::aead::{AES_256_GCM, Aad, Nonce, RandomizedNonceKey};
use base64::{Engine, prelude::BASE64_STANDARD};
use bench::{Bench, TestResult, free_port, visit};
use kento_drive_sync::DriveConfig;
use reqwest::{
    Method, StatusCode,
    blocking::{Client, RequestBuilder},
    header::HOST,
};
use rquickjs::{CatchResultExt, Context, Function, Runtime};
use serde_json::{Value, json};

/// Más de lo que hace falta esperar para que valga un clic.
const A_MOMENT: &str = "browser.wait(1000)";

/// Lo que hace un navegador para descifrar.
fn decrypt(key: Vec<u8>, nonce: Vec<u8>, extra: String, mut data: Vec<u8>) -> Option<String> {
    let key = RandomizedNonceKey::new(&AES_256_GCM, &key).ok()?;
    let nonce = Nonce::try_assume_unique_for_key(&nonce).ok()?;
    let text = key.open_in_place(nonce, Aad::from(extra), &mut data).ok()?;
    String::from_utf8(text.to_vec()).ok()
}

/// Un documento con el panel, recién abierto y sin obras.
struct Browser {
    context: Context,
}

impl Browser {
    /// `code` es el código del panel.
    fn open(code: &str, options: &Value) -> TestResult<Self> {
        let browser = Self {
            context: Context::full(&Runtime::new()?)?,
        };
        let client = Client::new();
        let kento = move |address: String, from: String| {
            let answer = || -> TestResult<(u16, String)> {
                let request = visit(&client, &address)?.header("sec-fetch-site", from);
                let response = request.send()?;
                Ok((response.status().as_u16(), response.text()?))
            };
            json!(answer().unwrap_or_default()).to_string()
        };
        browser.context.with(|ctx| -> rquickjs::Result<()> {
            let globals = ctx.globals();
            globals.set("kento", Function::new(ctx.clone(), kento)?)?;
            globals.set("decrypt", Function::new(ctx.clone(), decrypt)?)
        })?;
        let source = include_str!("docs/browser.js");
        let code = json!(code);
        browser.act(&format!(
            "{source}\nconst browser = new Browser({code}, {options});"
        ))?;
        Ok(browser)
    }

    /// Hace algo, y espera a que termine.
    fn act(&self, script: &str) -> TestResult {
        self.context.with(|ctx| {
            let done = ctx.eval::<(), _>(script).catch(&ctx);
            done.map_err(|error| error.to_string())?;
            ctx.drain_jobs().map_err(|error| error.to_string())
        })?;
        Ok(())
    }

    /// Lo que vale una expresión de JavaScript.
    fn get(&self, script: &str) -> TestResult<Value> {
        let json: String = self.context.with(|ctx| {
            let done = ctx
                .eval(format!("JSON.stringify({script}) ?? 'null'"))
                .catch(&ctx);
            done.map_err(|error| error.to_string())
        })?;
        Ok(serde_json::from_str(&json)?)
    }

    /// Pulsa «Traer de Kento» en el panel, y espera a que se pueda contestar en la ventana.
    fn ask(&self) -> TestResult {
        self.act("browser.press(browser.panel, 'from-kento')")?;
        self.act(A_MOMENT)
    }

    /// Pulsa un botón de la ventana de Kento, y dice si se podía.
    fn press(&self, button: &str) -> TestResult<bool> {
        let pressed = self.get(&format!("browser.press(browser.kento, '{button}')"))?;
        self.act("")?;
        Ok(pressed == true)
    }

    fn assert_shown(&self, page: &str, expected: &str) -> TestResult {
        let shown = self.get(&format!("browser.{page}.shown"))?;
        assert!(
            shown.as_str().is_some_and(|text| text.contains(expected)),
            "falta «{expected}» en: {shown}"
        );
        Ok(())
    }

    /// Nada ha llegado al documento, ni hay en la ventana qué pulsar.
    fn assert_nothing_was_asked(&self) -> TestResult {
        assert!(!self.press("all")? && !self.press("confirmed")?);
        assert_eq!(self.get("browser.saved")?, json!([]));
        Ok(())
    }
}

/// Un Kento con esas obras, y si están confirmadas.
fn kento(works: &[(&str, bool)]) -> TestResult<Bench> {
    let bench = Bench::start()?.enter()?;
    for (n, (title, is_confirmed)) in (1..).zip(works) {
        bench.add(&format!("{n}.pdf"), title)?;
        if *is_confirmed {
            bench.post(&format!("/api/works/{n}/confirm"))?;
        }
    }
    bench.wait_for_the_door()?;
    Ok(bench)
}

const WORKS: [(&str, bool); 2] = [("Agua", true), ("Oro", false)];

/// Un documento con el panel de ese Kento.
fn document(kento: &Bench) -> TestResult<Browser> {
    Browser::open(&kento.panel()?, &json!({}))
}

/// Un clic en el panel y otro en la ventana.
#[test]
fn works_go_from_kento_to_the_panel() -> TestResult {
    let kento = kento(&WORKS)?;
    let browser = document(&kento)?;
    browser.ask()?;
    browser.assert_shown("panel", "Sigue en la ventana de Kento.")?;
    browser.assert_shown("kento", "Llevar mis 2 obras")?;
    assert_eq!(browser.get("browser.messages")?, json!([]), "sin preguntar");

    assert!(browser.press("all")?);
    assert_eq!(browser.get("browser.saved")?, json!([["Agua", "Oro"]]));
    assert_eq!(browser.get("browser.handle.closed")?, true);
    browser.assert_shown("panel", "Ya puedes citar tus 2 obras.")
}

#[test]
fn only_the_confirmed_ones_can_go() -> TestResult {
    let kento = kento(&WORKS)?;
    let browser = document(&kento)?;
    browser.ask()?;
    browser.assert_shown("kento", "Llevar solo las confirmadas (1)")?;
    assert!(browser.press("confirmed")?);
    assert_eq!(browser.get("browser.saved")?, json!([["Agua"]]));
    Ok(())
}

/// Si están confirmadas todas, o ninguna, no hay nada que elegir.
#[test]
fn there_is_nothing_to_choose_with_one_work() -> TestResult {
    for work in WORKS {
        let kento = kento(&[work])?;
        let browser = document(&kento)?;
        browser.ask()?;
        browser.assert_shown("kento", "Llevar mi obra")?;
        assert!(!browser.press("confirmed")?);
    }
    Ok(())
}

/// La ventana la puede abrir cualquier web, también otra aplicación hecha en Google. Aunque se le
/// acepte, no se entera de nada.
#[test]
fn only_a_panel_of_this_library_can_read_the_works() -> TestResult {
    let kento = kento(&WORKS)?;
    let browser = document(&kento)?;
    browser.act(&format!(
        "const heard = [];
         const web = new Tag();
         web.addEventListener('message', ({{ data }}) => heard.push(data));
         browser.open('http://juego.localhost:{}/google-docs', web, 'https://malo.example');",
        kento.door
    ))?;
    browser.act(A_MOMENT)?;
    assert_eq!(
        browser.get("heard")?,
        json!([]),
        "ni que Kento está abierto"
    );
    assert!(browser.press("all")?);

    let heard = browser.get("heard")?;
    let sealed = BASE64_STANDARD.decode(heard[0].as_str().ok_or("no llegó nada")?)?;
    assert!(sealed.len() > 200);
    for word in ["Agua", "kento", "title"] {
        let word = word.as_bytes();
        assert!(!sealed.windows(word.len()).any(|bytes| bytes == word));
    }
    Ok(())
}

/// Con dos bibliotecas, cada documento trae las de la suya.
#[test]
fn a_panel_from_another_library_is_told() -> TestResult {
    let kento = kento(&WORKS)?;
    // Con los dos abiertos, en ese puerto contesta el primero.
    let other = Bench::with(DriveConfig::default(), kento.door)?.enter()?;
    let browser = document(&other)?;
    browser.ask()?;
    assert!(browser.press("all")?);
    browser.assert_shown("panel", "Kento tiene abierta otra biblioteca.")?;
    assert_eq!(browser.get("browser.saved")?, json!([]));
    Ok(())
}

/// Con Kento cerrado, otro usuario de este equipo puede contestar en su puerto. Y si después lo
/// suelta, su página se queda en medio y puede pedirle las obras a Kento.
#[test]
fn whoever_is_in_the_middle_cannot_put_works() -> TestResult {
    let (mine, other) = (kento(&WORKS)?, kento(&WORKS)?);
    let sealed = |kento: &Bench| -> TestResult<Value> {
        let works = kento.knock("de-antes.localhost", "/google-docs/works")?;
        Ok(kento.ok(works)?["all"]["sealed"].take())
    };
    let tries = [
        r#"'{"kento":1,"works":[]}'"#.to_owned(),
        "null".to_owned(),
        "''".to_owned(),
        "{ works: 'x' }".to_owned(),
        sealed(&other)?.to_string(),
        sealed(&mine)?.to_string(),
        "all.sealed.slice(0, -4)".to_owned(),
        "all.sealed.slice(0, 40) + 'AAAA' + all.sealed.slice(44)".to_owned(),
    ];
    // Lo que manda la página de quien está en medio, a la que Kento le dio `all`.
    let send = |data: &str| -> TestResult<Browser> {
        let browser = document(&mine)?;
        browser.act(&format!(
            "const http = browser.http;
             const script = \"fetch('/google-docs/works').then((answer) => answer.json()).then(({{ all }}) => opener.postMessage(\" + {data} + \", '*'));\";
             browser.http = (address, from) => {{
               if (address.endsWith('/x.js')) return [200, script];
               return address.endsWith('works') ? http(address, from) : [200, '<script type=\"module\" src=\"/x.js\"></script>'];
             }};",
            data = json!(data)
        ))?;
        browser.ask()?;
        Ok(browser)
    };
    for data in tries {
        let browser = send(&data)?;
        assert_eq!(browser.get("browser.messages.length")?, 1, "{data}");
        assert_eq!(browser.get("browser.saved")?, json!([]), "{data}");
        browser.assert_shown("panel", "Kento tiene abierta otra biblioteca.")?;
    }
    // Lo único que puede hacer es dejar pasar lo que dio Kento.
    let browser = send("all.sealed")?;
    assert_eq!(browser.get("browser.saved")?, json!([["Agua", "Oro"]]));
    Ok(())
}

/// Una página puede dejar en el navegador un programa que siga contestando por su web cuando ya no
/// hay nadie detrás. También la de otro programa que usara el puerto de Kento.
#[test]
fn nothing_is_left_of_whoever_answered_before() -> TestResult {
    let kento = kento(&WORKS)?;
    let browser = document(&kento)?;
    browser.act(
        "const answer = () => [200, 'Soy otro'];
         browser.http = () => {
           browser.workers[browser.site] = answer;
           return answer();
         };",
    )?;
    browser.ask()?;
    browser.assert_shown("kento", "Soy otro")?;
    browser.act("delete browser.http")?;
    browser.ask()?;
    browser.assert_shown("kento", "Llevar mis 2 obras")
}

/// En mitad de un doble clic, otra web puede abrir la ventana justo debajo del ratón, o quitarse
/// de encima de ella.
#[test]
fn a_click_that_was_not_for_kento_does_not_count() -> TestResult {
    let kento = kento(&WORKS)?;
    let browser = document(&kento)?;
    browser.act("browser.press(browser.panel, 'from-kento')")?;
    browser.assert_shown("kento", "Llevar mis 2 obras")?;
    assert!(!browser.press("all")?, "recién abierta");
    browser.act("browser.wait(500)")?;
    assert!(!browser.press("all")?, "medio segundo después");

    browser.act(A_MOMENT)?;
    browser.act("browser.kento.fire('focus')")?;
    assert!(!browser.press("all")?, "recién puesta delante");
    // Quien pulsa sin parar, como en un juego, todavía no ha leído la pregunta.
    for press in ["pointerdown", "keydown"] {
        for _ in 0..4 {
            browser.act("browser.wait(500)")?;
            browser.act(&format!("browser.kento.fire('{press}')"))?;
        }
        assert!(!browser.press("all")?, "sin parar de pulsar: {press}");
    }
    assert_eq!(browser.get("browser.messages")?, json!([]));
    browser.act(A_MOMENT)?;
    assert!(browser.press("all")?);

    // Quien la abre puede llevar el teclado a lo que tenga `id`, con `#id` en la dirección.
    let targets = "browser.kento.inside.filter(({ kind, id }) => kind === 'button' && id).length";
    assert_eq!(browser.get(targets)?, 0);
    Ok(())
}

/// Al panel también le puede escribir cualquiera.
#[test]
fn the_panel_only_listens_to_the_window_it_opened() -> TestResult {
    let kento = kento(&WORKS)?;
    let browser = document(&kento)?;
    browser.ask()?;
    browser.act(
        "const tell = (origin, source, data) => browser.panel.fire('message', { origin, source, data });
         const { sealed } = JSON.parse(browser.http(browser.site + '/google-docs/works', 'same-origin')[1]).all;
         tell(browser.site, { close() {} }, sealed);
         tell('http://otra.localhost:8080', browser.handle, sealed);
         tell('https://malo.example', browser.handle, sealed);",
    )?;
    assert_eq!(browser.get("browser.saved")?, json!([]));
    browser.act("tell(browser.site, browser.handle, sealed)")?;
    assert_eq!(browser.get("browser.saved.length")?, 1);
    Ok(())
}

/// La primera puede haberse quedado detrás, donde no se ve.
#[test]
fn asking_again_opens_another_window() -> TestResult {
    let kento = kento(&WORKS)?;
    let browser = document(&kento)?;
    browser.ask()?;
    browser.act("const [first, site] = [browser.handle, browser.site]")?;
    browser.ask()?;
    assert_eq!(browser.get("first !== browser.handle")?, true);
    assert_eq!(browser.get("first.closed")?, true);
    assert_eq!(browser.get("site !== browser.site")?, true);
    assert!(browser.press("all")?);
    assert_eq!(browser.get("browser.saved.length")?, 1);
    Ok(())
}

/// Mientras se actualiza la bibliografía, el panel no puede pedir otra cosa. Al terminar vale lo
/// último que se eligió.
#[test]
fn works_that_arrive_in_the_middle_of_something_wait() -> TestResult {
    let kento = kento(&WORKS)?;
    let browser = document(&kento)?;
    browser.ask()?;
    assert!(browser.press("all")?);
    browser.act("browser.slow = true; browser.panel.getElementById('update').fire('click')")?;
    for choice in ["all", "confirmed"] {
        browser.act("browser.press(browser.panel, 'renew')")?;
        browser.ask()?;
        assert!(browser.press(choice)?);
        browser.act(A_MOMENT)?;
    }
    assert_eq!(browser.get("browser.saved.length")?, 1);

    browser.act("browser.answer()")?;
    browser.act(A_MOMENT)?;
    assert_eq!(
        browser.get("browser.saved")?,
        json!([["Agua", "Oro"], ["Agua"]])
    );
    browser.assert_shown("panel", "Ya puedes citar tu obra.")
}

#[test]
fn what_goes_wrong_is_explained() -> TestResult {
    let empty = kento(&[])?;
    let browser = document(&empty)?;
    browser.ask()?;
    browser.assert_shown("kento", "Todavía no tienes ninguna obra")?;
    browser.assert_nothing_was_asked()?;

    let kento = kento(&WORKS)?;
    for (answer, expected) in [
        ("[0, '']", "Kento se ha cerrado"),
        ("[200, '{\"all\"']", "Kento se ha cerrado"),
    ] {
        let browser = document(&kento)?;
        browser.act(&format!(
            "const http = browser.http;
             browser.http = (address, from) => (address.endsWith('works') ? {answer} : http(address, from));"
        ))?;
        browser.ask()?;
        browser.assert_shown("kento", expected)?;
        browser.assert_nothing_was_asked()?;
    }

    // El panel se cierra con la pregunta delante.
    let browser = document(&kento)?;
    browser.ask()?;
    browser.act("browser.inside.opener = null")?;
    assert!(browser.press("all")?);
    browser.assert_shown("kento", "El panel se ha cerrado")?;

    // Alguien escribe la dirección a mano.
    browser.act("browser.open(browser.site + '/google-docs', null)")?;
    browser.act(A_MOMENT)?;
    browser.assert_shown("kento", "Esta ventana la abre el panel")?;
    browser.assert_nothing_was_asked()?;

    let blocked = Browser::open(&kento.panel()?, &json!({"blocked": true}))?;
    blocked.act("browser.press(browser.panel, 'from-kento')")?;
    blocked.assert_shown("panel", "El navegador no dejó abrir la ventana de Kento.")
}

/// Lo que falla se cuenta en Kento, con la carpeta de la biblioteca. En la puerta no, porque la oye
/// cualquier programa del equipo.
#[test]
fn a_failure_does_not_say_where_the_library_is() -> TestResult {
    let kento = kento(&WORKS)?;
    let browser = document(&kento)?;
    let database = kento.folder.path().join("Kento/kento.db");
    fs::remove_file(&database)?;
    fs::create_dir(&database)?;
    let folder = kento.folder.path().to_str().ok_or("carpeta ilegible")?;
    let (_, inside) = kento.refused(kento.request(Method::GET, "/api/works"))?;
    assert!(inside.contains(folder), "{inside}");

    let works = kento.knock("hoy.localhost", "/google-docs/works")?;
    let (status, outside) = kento.refused(works)?;
    assert_eq!(status, 500);
    assert!(!outside.contains(folder), "{outside}");
    browser.ask()?;
    browser.assert_shown("kento", "Kento no pudo leer tus obras")?;
    browser.assert_nothing_was_asked()
}

/// Ahí puede llamar cualquiera, así que no hay más que la ventana y las obras, cifradas.
#[test]
fn there_is_nothing_else_behind_the_door() -> TestResult {
    let kento = kento(&WORKS)?;
    let get = |path: &str| kento.knock("hoy.localhost", path);
    let page = get("/google-docs")?.send()?;
    let policy = page.headers()["content-security-policy"].to_str()?;
    assert!(policy.contains("frame-ancestors 'none'"), "{policy}");
    assert_eq!(
        page.headers()["cross-origin-resource-policy"],
        "same-origin"
    );
    assert!(!page.text()?.contains(&kento.home));

    let home = &kento.home;
    for path in [
        "/",
        "/app.js",
        "/api/works",
        "/api/google-docs",
        "/files/1",
        &format!("{home}/"),
        &format!("{home}/api/works"),
        &kento.entry[kento.address.len()..],
    ] {
        assert_eq!(get(path)?.send()?.status(), StatusCode::NOT_FOUND, "{path}");
    }

    let works = || kento.ok(get("/google-docs/works")?);
    let (first, second) = (works()?, works()?);
    let expected = json!({
        "all": {"count": 2, "sealed": first["all"]["sealed"]},
        "confirmed": {"count": 1, "sealed": first["confirmed"]["sealed"]},
    });
    assert_eq!(first, expected);
    assert_ne!(first, second, "nunca se cifra igual dos veces");

    Ok(())
}

#[test]
fn only_the_window_can_ask_for_the_works() -> TestResult {
    let kento = kento(&WORKS)?;
    let status =
        |request: RequestBuilder| -> TestResult<u16> { Ok(request.send()?.status().as_u16()) };
    // Una web que apunte su propio nombre a este equipo, y los nombres que tiene siempre, donde otro
    // programa puede haber dejado algo.
    for name in ["malo.example", "127.0.0.1", "localhost", "malolocalhost"] {
        for path in ["/google-docs", "/google-docs/works"] {
            assert_eq!(status(kento.knock(name, path)?)?, 403, "{name}{path}");
        }
    }
    // Otra web puede abrir la ventana, pero no pedir lo de dentro, aunque no pueda leerlo: cada vez
    // que se pide, se lee la biblioteca entera.
    for (from, expected) in [
        ("cross-site", 403),
        ("same-site", 403),
        ("none", 403),
        ("same-origin", 200),
    ] {
        let ask = |path: &str| -> TestResult<u16> {
            let request = kento.knock("hoy.localhost", path)?;
            status(request.header("sec-fetch-site", from))
        };
        assert_eq!(ask("/google-docs")?, 200, "{from}");
        assert_eq!(ask("/google-docs/works")?, expected, "{from}");
    }
    Ok(())
}

/// Con dos Kento abiertos, atiende el primero; y al cerrarlo, el otro. El equipo se llama a sí mismo
/// de dos maneras, y un navegador puede usar cualquiera: hacen falta las dos.
#[test]
fn the_door_opens_as_soon_as_its_port_is_free() -> TestResult {
    // Un equipo puede no tener IPv6.
    let exists = |address: &&str| TcpListener::bind(format!("{address}:0")).is_ok();
    let addresses: Vec<_> = ["127.0.0.1", "[::1]"].into_iter().filter(exists).collect();
    for address in &addresses {
        let port = free_port();
        let busy = TcpListener::bind(format!("{address}:{port}"))?;
        let kento = Bench::with(DriveConfig::default(), port)?.enter()?;
        kento.add("a.pdf", "Agua")?;
        for address in &addresses {
            let half_open = kento
                .client
                .get(format!("http://{address}:{port}/google-docs"));
            let half_open = half_open.timeout(Duration::from_millis(300));
            assert!(half_open.send().is_err(), "{address} atiende a medias");
        }
        drop(busy);
        kento.wait_for_the_door()?;
        for address in &addresses {
            let page = kento
                .client
                .get(format!("http://{address}:{port}/google-docs"));
            let page = page.header(HOST, format!("hoy.localhost:{port}"));
            assert_eq!(page.send()?.status(), StatusCode::OK, "{address}");
        }
        let browser = document(&kento)?;
        browser.ask()?;
        browser.assert_shown("kento", "Llevar mi obra")?;
    }
    Ok(())
}
