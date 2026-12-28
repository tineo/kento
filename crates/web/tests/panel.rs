//! El panel de Google Docs, sobre un Google Docs de mentira.

use std::{
    error::Error,
    io::{Read, Write},
    num::NonZeroU64,
};

use base64::{Engine, prelude::BASE64_STANDARD};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use kento_core::{
    Contributor, ItemData, ItemType, LibraryPath, NewFile, PartialDate, Sha256, Store,
};
use kento_export::{Format, export};
use rquickjs::{CatchResultExt, Context, Function, Runtime};
use serde_json::{Value, json};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const GOOGLE_DOCS: &str = include_str!("docs/google_docs.js");

/// Un documento abierto en Google Docs, con el panel instalado.
struct Docs {
    context: Context,
}

impl Docs {
    /// Cada texto es un párrafo. Uno puede llevar el cursor, que es «|».
    fn open(paragraphs: &[&str], works: &[ItemData]) -> TestResult<Self> {
        let context = Context::full(&Runtime::new()?)?;
        let docs = Self { context };
        docs.context.with(|ctx| -> rquickjs::Result<()> {
            let globals = ctx.globals();
            globals.set("gzip", Function::new(ctx.clone(), gzip)?)?;
            globals.set("gunzip", Function::new(ctx.clone(), gunzip)?)
        })?;
        docs.load(GOOGLE_DOCS)?;
        docs.load(kento_web::DOCS_PANEL)?;
        let paragraphs = json!(paragraphs);
        docs.run(&format!(
            "Docs.open(new Tab({paragraphs}.map((text) => p(text))))"
        ))?;
        docs.bring(works)?;
        Ok(docs)
    }

    fn load(&self, source: &str) -> TestResult {
        self.context.with(|ctx| {
            let done = ctx.eval::<(), _>(source).catch(&ctx);
            done.map_err(|error| error.to_string().into())
        })
    }

    /// Lo que vale una expresión de JavaScript.
    fn run(&self, script: &str) -> TestResult<Value> {
        let json: String = self.context.with(|ctx| {
            let done = ctx
                .eval(format!("JSON.stringify({script}) ?? 'null'"))
                .catch(&ctx);
            done.map_err(|error| error.to_string())
        })?;
        Ok(serde_json::from_str(&json)?)
    }

    /// Hace algo en el documento, como lo haría quien lo escribe.
    fn act(&self, script: &str) -> TestResult {
        self.load(&format!("{{ {script} }}"))
    }

    /// Pega en el panel las obras que copia Kento.
    fn bring(&self, works: &[ItemData]) -> TestResult<Value> {
        let copied = Value::from(copied(works)?);
        self.run(&format!("saveWorks({copied})"))
    }

    /// Cita la obra que tenga ese título donde esté el cursor.
    fn cite(&self, title: &str) -> TestResult<Value> {
        self.cite_as(title, "", false)
    }

    fn cite_as(&self, title: &str, page: &str, narrative: bool) -> TestResult<Value> {
        let [title, page] = [title, page].map(Value::from);
        self.run(&format!(
            "insertCitation(readPanel().works.find((work) => work.title === {title}).code, \
             {page}, {narrative})"
        ))
    }

    /// Cita varias obras, cada una donde esté su marca.
    fn cite_all(&self, places: &[(&str, &str)]) -> TestResult {
        for (mark, title) in places {
            self.act(&format!("Docs.click({})", Value::from(*mark)))?;
            self.cite(title)?;
        }
        Ok(())
    }

    /// Pone el cursor justo detrás de ese texto.
    fn click_after(&self, text: &str) -> TestResult {
        self.act(&format!("Docs.clickAfter({})", Value::from(text)))
    }

    fn update(&self, edition: &str) -> TestResult<Value> {
        self.run(&format!("updateDocument('{edition}')"))
    }

    /// Los párrafos, con las cursivas entre asteriscos y los títulos con almohadilla.
    fn text(&self) -> TestResult<Vec<String>> {
        let text = self.run("Docs.paragraphs().map(shown)")?;
        Ok(serde_json::from_value(text)?)
    }
}

fn gzip(text: String) -> String {
    let mut gzip = GzEncoder::new(Vec::new(), Compression::default());
    let done = gzip.write_all(text.as_bytes()).and_then(|()| gzip.finish());
    BASE64_STANDARD.encode(done.unwrap_or_default())
}

fn gunzip(packed: String) -> String {
    let packed = BASE64_STANDARD.decode(packed).unwrap_or_default();
    let mut text = String::new();
    let _ = GzDecoder::new(&packed[..]).read_to_string(&mut text);
    text
}

/// Lo que copia Kento de una biblioteca con esas obras. El PDF de cada una depende de su orden.
fn copied(works: &[ItemData]) -> TestResult<String> {
    let mut store = Store::open_in_memory()?;
    let mut ids = Vec::new();
    for (i, data) in works.iter().enumerate() {
        let id = store.create_item(data)?;
        store.add_file(
            id,
            &NewFile {
                sha256: Sha256::parse(&format!("{:012x}{}", i + 1, "0".repeat(52)))?,
                size_bytes: NonZeroU64::MIN,
                relative_path: LibraryPath::parse(&format!("{i}.pdf"))?,
                original_name: format!("{i}.pdf"),
            },
        )?;
        ids.push(id);
    }
    Ok(export(&store, &ids, Format::Apa)?.text)
}

/// Un libro. Los autores, como «Ana Paz; Luis Zea».
fn book(authors: &str, year: u16, title: &str) -> TestResult<ItemData> {
    let authors = authors.split("; ").map(|author| {
        let (given, family) = author.split_once(' ').unwrap_or(("", author));
        Contributor::person(Some(given), family)
    });
    Ok(ItemData {
        title: Some(title.to_owned()),
        date: Some(PartialDate::new(year, None, None)?),
        authors: authors.collect::<Result<_, _>>()?,
        ..ItemData::new(ItemType::Book)
    })
}

#[test]
fn a_citation_goes_where_the_cursor_is() -> TestResult {
    let works = [book("Ana Paz", 2020, "Agua")?];
    for (before, after) in [
        ("Falta agua|.", "Falta agua (Paz, 2020)."),
        ("Falta agua |.", "Falta agua (Paz, 2020)."),
        ("Falta |agua.", "Falta (Paz, 2020) agua."),
        ("Falta agua.|", "Falta agua. (Paz, 2020)"),
        ("|", "(Paz, 2020)"),
        ("Dice «|agua».", "Dice «(Paz, 2020) agua»."),
        ("Un \"dato\"|", "Un \"dato\" (Paz, 2020)"),
    ] {
        let docs = Docs::open(&["Antes.", before, "Después."], &works)?;
        assert_eq!(docs.cite("Agua")?, json!({"citation": "(Paz, 2020)"}));
        assert_eq!(docs.text()?, ["Antes.", after, "Después."], "{before}");
        assert_eq!(docs.run("blue()")?, "", "se ve como un enlace");
    }
    Ok(())
}

#[test]
fn a_citation_takes_a_page_or_joins_the_sentence() -> TestResult {
    let works = [book("Ana Paz", 2020, "Agua")?];
    for (page, narrative, expected) in [
        ("45", false, "Dice (Paz, 2020, p. 45)"),
        (" 45-47 ", false, "Dice (Paz, 2020, pp. 45-47)"),
        ("45 y 47", false, "Dice (Paz, 2020, pp. 45 y 47)"),
        ("xii", false, "Dice (Paz, 2020, p. xii)"),
        ("párr. 3", false, "Dice (Paz, 2020, párr. 3)"),
        ("", true, "Dice Paz (2020)"),
        ("45", true, "Dice Paz (2020, p. 45)"),
    ] {
        let docs = Docs::open(&["Dice |"], &works)?;
        docs.cite_as("Agua", page, narrative)?;
        assert_eq!(docs.text()?, [expected]);
        // Al ponerlo al día no cambia: el enlace guarda la página y cómo se cita.
        docs.update("apa7")?;
        assert_eq!(docs.text()?[0], expected);
    }
    Ok(())
}

#[test]
fn a_citation_looks_like_the_text_around_it() -> TestResult {
    let docs = Docs::open(&["Dice algo|"], &[book("Ana Paz", 2020, "Agua")?])?;
    docs.act(
        "new Text(Docs.paragraphs()[0]).setFontFamily(0, 8, 'Garamond').setFontSize(0, 8, 13)
            .setItalic(5, 8, true).setLinkUrl(5, 8, 'https://ejemplo.pe')",
    )?;
    docs.cite("Agua")?;
    assert_eq!(docs.text()?, ["Dice *algo* (Paz, 2020)"]);
    let last = docs.run("Docs.paragraphs()[0].letters.at(-1)")?;
    assert_eq!(
        (&last["font"], &last["size"]),
        (&json!("Garamond"), &json!(13))
    );
    assert_eq!(
        (&last["color"], &last["underline"]),
        (&json!("#000000"), &json!(false))
    );
    // El espacio que pone delante no se queda con el enlace de la palabra anterior.
    let links = docs.run("links(Docs.paragraphs()[0])")?;
    let search = "https://scholar.google.com/scholar?q=Agua";
    assert_eq!(
        links,
        json!([["algo", "https://ejemplo.pe"], ["(Paz, 2020)", search]])
    );
    Ok(())
}

#[test]
fn neighbouring_citations_share_the_parentheses() -> TestResult {
    let works = [
        book("Ana Paz", 2019, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
        book("Ana Paz", 2021, "Oro")?,
    ];
    let docs = Docs::open(&["Hay más|. Otra cosa."], &works)?;
    docs.cite("Zinc")?;
    docs.cite("Agua")?;
    let together = "Hay más (Zea, 2021; Paz, 2019). Otra cosa.";
    assert_eq!(docs.text()?, [together], "sin mover el cursor");

    let docs = Docs::open(&["Hay más|. Otra cosa."], &works)?;
    docs.cite("Zinc")?;
    // Detrás de la que hay, delante o en medio: Google no dice dónde queda el cursor.
    for (place, title, expected) in [
        (
            "2021)",
            "Agua",
            "Hay más (Zea, 2021; Paz, 2019). Otra cosa.",
        ),
        (
            "más ",
            "Oro",
            "Hay más (Zea, 2021; Paz, 2019; Paz, 2021). Otra cosa.",
        ),
    ] {
        docs.click_after(place)?;
        docs.cite(title)?;
        assert_eq!(docs.text()?, [expected]);
    }
    // Al ponerlas al día van en el orden de la bibliografía, y el autor repetido solo una vez.
    docs.update("apa7")?;
    assert_eq!(
        docs.text()?[0],
        "Hay más (Paz, 2019, 2021; Zea, 2021). Otra cosa."
    );
    // La que forma parte de la frase no se mete en ningún paréntesis.
    docs.click_after("(Paz")?;
    docs.cite_as("Zinc", "", true)?;
    let expected = "Hay más (Paz, 2019, 2021; Zea, 2021) Zea (2021). Otra cosa.";
    assert_eq!(docs.text()?[0], expected);
    docs.update("apa7")?;
    assert_eq!(docs.text()?[0], expected);
    Ok(())
}

#[test]
fn without_a_cursor_it_says_what_to_do() -> TestResult {
    let docs = Docs::open(&["Sin cursor."], &[book("Ana Paz", 2020, "Agua")?])?;
    let answer = docs.cite("Agua")?;
    let problem = answer["problem"].as_str().unwrap_or_default();
    assert!(problem.starts_with("Haz clic en el documento"), "{problem}");
    let unknown = docs.run("insertCitation('0', '', false)")?;
    assert!(unknown["problem"].is_string(), "{unknown}");
    assert_eq!(docs.text()?, ["Sin cursor."]);
    Ok(())
}

/// Lo que se ve la primera vez, y al volver a pulsar.
#[test]
fn the_bibliography_has_what_is_cited_and_nothing_else() -> TestResult {
    let mut thesis = book("César Quispe", 2021, "Un sistema web")?;
    thesis.item_type = ItemType::Thesis;
    thesis.institution = Some("Universidad de Lima".into());
    thesis.repository_url = Some("https://ejemplo.pe/1".into());
    let works = [
        book("Luis Zea", 2021, "Zinc")?,
        thesis,
        book("Ana Paz", 2020, "Agua")?,
        book("Eva Rey", 2000, "Sin citar")?,
    ];
    let docs = Docs::open(&["Uno ①.", "Dos ② y tres ③."], &works)?;
    docs.act("Docs.paragraphs()[0].setLineSpacing(2)")?;
    assert_eq!(docs.update("apa7")?["cited"], 0);
    assert_eq!(docs.text()?.len(), 2, "sin citas, no hay nada que poner");

    docs.cite_all(&[("①", "Zinc"), ("②", "Un sistema web"), ("③", "Zinc")])?;
    let answer = docs.update("apa7")?;
    assert_eq!(answer, json!({"edition": "apa7", "cited": 2, "notes": []}));
    let written = [
        "Uno (Zea, 2021).",
        "Dos (Quispe, 2021) y tres (Zea, 2021).",
        "# Referencias",
        "Quispe, C. (2021). *Un sistema web* [Tesis, Universidad de Lima]. https://ejemplo.pe/1",
        "Zea, L. (2021). *Zinc*.",
    ];
    assert_eq!(docs.text()?, written);
    assert_eq!(docs.run("blue()")?, "");

    // Con sangría francesa y el interlineado del texto.
    let style = docs.run("Docs.paragraphs()[3].style")?;
    let expected = json!({
        "heading": "NORMAL", "alignment": "LEFT", "start": 36, "first": 0, "end": 0, "spacing": 2,
    });
    assert_eq!(style, expected);
    // El título lleva a la obra, y la dirección también.
    let links = docs.run("links(Docs.paragraphs()[3])")?;
    let web = "https://ejemplo.pe/1";
    assert_eq!(links, json!([["Un sistema web", web], [web, web]]));

    // Pulsar otra vez no escribe nada: ni ensucia el historial ni pisa lo que se esté escribiendo.
    docs.act("Docs.freeze()")?;
    docs.update("apa7")?;
    assert_eq!(docs.text()?, written);
    Ok(())
}

/// En las tesis van antes que los anexos, y a menudo ya está puesto el título.
#[test]
fn the_bibliography_goes_under_its_title() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
    ];
    for title in [
        "REFERENCIAS BIBLIOGRÁFICAS",
        "VI. Referencias",
        "5.3 Bibliografía consultada:",
        "Capítulo VI: Referencias bibliográficas",
        "Lista de referencias",
    ] {
        let index = "Referencias";
        let docs = Docs::open(&[index, "Uno ① y dos ②.", title, "", "ANEXOS"], &works)?;
        docs.cite_all(&[("①", "Zinc"), ("②", "Agua")])?;
        docs.update("apa7")?;
        let expected = [
            // Esta es la del índice.
            index,
            "Uno (Zea, 2021) y dos (Paz, 2020).",
            title,
            "Paz, A. (2020). *Agua*.",
            "Zea, L. (2021). *Zinc*.",
            "",
            "ANEXOS",
        ];
        assert_eq!(docs.text()?, expected);
    }
    Ok(())
}

/// Una línea del índice no es el título, aunque sea lo único que diga «Referencias».
#[test]
fn the_table_of_contents_is_not_taken_for_the_title() -> TestResult {
    let docs = Docs::open(
        &["Referencias", "Uno |."],
        &[book("Ana Paz", 2020, "Agua")?],
    )?;
    docs.cite("Agua")?;
    docs.update("apa7")?;
    let expected = [
        "Referencias",
        "Uno (Paz, 2020).",
        "# Referencias",
        "Paz, A. (2020). *Agua*.",
    ];
    assert_eq!(docs.text()?, expected);
    Ok(())
}

#[test]
fn the_bibliography_follows_the_citations() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
        book("Eva Rey", 2000, "Oro")?,
    ];
    let docs = Docs::open(&["Uno ①.", "Dos ②.", "Tres ③."], &works)?;
    docs.cite_all(&[("①", "Agua"), ("③", "Zinc")])?;
    docs.update("apa7")?;
    // Quien escribe le cambia la letra, y a la nueva se le pone la misma.
    docs.act(
        "for (const paragraph of Docs.paragraphs().slice(4)) {
            const text = paragraph.editAsText();
            text.setFontFamily(0, text.getText().length - 1, 'Garamond');
            paragraph.setIndentStart(20);
        }",
    )?;
    docs.cite_all(&[("②", "Oro")])?;
    docs.update("apa7")?;
    let bibliography = |docs: &Docs| Ok::<_, Box<dyn Error>>(docs.text()?.split_off(4));
    let [paz, rey, zea] = [
        "Paz, A. (2020). *Agua*.",
        "Rey, E. (2000). *Oro*.",
        "Zea, L. (2021). *Zinc*.",
    ];
    assert_eq!(bibliography(&docs)?, [paz, rey, zea]);
    let style = "[Docs.paragraphs()[5]].map(({ style, letters }) =>
        [style.start, letters.every(({ font }) => font === 'Garamond')])[0]";
    assert_eq!(docs.run(style)?, json!([20, true]));

    // Se borran las citas de la primera y de la última, que cierra el documento.
    docs.act("for (const i of [0, 2]) Docs.paragraphs()[i].setText('Nada.')")?;
    docs.update("apa7")?;
    assert_eq!(
        bibliography(&docs)?,
        [rey, ""],
        "el último párrafo no se puede quitar"
    );
    docs.act("Docs.paragraphs()[1].setText('Nada.')")?;
    docs.update("apa7")?;
    assert_eq!(
        docs.text()?,
        ["Nada.", "Nada.", "Nada.", "# Referencias", ""]
    );
    Ok(())
}

/// El título suele ir centrado, en grande y en negrita; las referencias, como el texto.
#[test]
fn the_bibliography_looks_like_the_text_and_not_like_its_title() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
    ];
    let docs = Docs::open(&["Uno ① y dos ②.", "Referencias", "Anexos"], &works)?;
    docs.cite_all(&[("①", "Zinc"), ("②", "Agua")])?;
    docs.act(
        "const [cited, title] = Docs.paragraphs();
        cited.style = { heading: 'NORMAL', alignment: 'JUSTIFY', start: 0, first: 20, end: 20, spacing: 1.5 };
        cited.letters.splice(3, 0, { object: '[nota]' });
        for (const letter of cited.letters) Object.assign(letter, { font: 'Garamond', size: 12 });
        title.style = { heading: 'HEADING1', alignment: 'CENTER', start: 0, first: 0, end: 0, spacing: 1 };
        for (const letter of title.letters) Object.assign(letter, { font: 'Arial', size: 20, bold: true });",
    )?;
    docs.update("apa7")?;
    let looks = "Docs.paragraphs().slice(2, 4).map(({ style, letters }) => (
        { ...style, looks: [...new Set(letters.map(({ font, size, bold }) => [font, size, bold].join()))] }))";
    let like_the_text = json!({
        "heading": "NORMAL", "alignment": "LEFT", "start": 36, "first": 0, "end": 0, "spacing": 1.5,
        "looks": ["Garamond,12,false"],
    });
    assert_eq!(docs.run(looks)?, json!([like_the_text, like_the_text]));
    assert_eq!(
        docs.text()?[1..],
        [
            "# **Referencias**",
            "Paz, A. (2020). *Agua*.",
            "Zea, L. (2021). *Zinc*.",
            "Anexos",
        ]
    );
    Ok(())
}

/// Hay quien la numera: las nuevas entran en la misma lista.
#[test]
fn the_bibliography_can_be_a_list() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
        book("Eva Rey", 2000, "Oro")?,
    ];
    let docs = Docs::open(&["Uno ①, dos ② y tres ③."], &works)?;
    docs.cite_all(&[("①", "Agua")])?;
    docs.update("apa7")?;
    docs.act(
        "const { children } = Docs.tabs[0].body;
        const item = new ListItem('');
        Object.assign(item, { letters: children[2].letters, parent: children[2].parent });
        children[2] = item;",
    )?;
    docs.cite_all(&[("②", "Zinc")])?;
    docs.update("apa7")?;
    docs.cite_all(&[("③", "Oro")])?;
    docs.update("apa7")?;
    let expected = [
        "- Paz, A. (2020). *Agua*.",
        "- Rey, E. (2000). *Oro*.",
        "- Zea, L. (2021). *Zinc*.",
    ];
    assert_eq!(docs.text()?[2..], expected);
    Ok(())
}

/// Si alguien corta la bibliografía y la pega en otro sitio, allí se queda.
#[test]
fn the_bibliography_can_be_moved() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
        book("Eva Rey", 2000, "Oro")?,
    ];
    let docs = Docs::open(&["Uno ① y dos ②.", "Anexos"], &works)?;
    docs.cite_all(&[("①", "Agua"), ("②", "Zinc")])?;
    docs.update("apa7")?;
    docs.act(
        "const { children } = Docs.tabs[0].body; children.splice(1, 0, ...children.splice(2, 3))",
    )?;
    docs.click_after("Uno ")?;
    docs.cite("Oro")?;
    docs.update("apa7")?;
    let expected = [
        "Uno (Paz, 2020; Rey, 2000) y dos (Zea, 2021).",
        "# Referencias",
        "Paz, A. (2020). *Agua*.",
        "Rey, E. (2000). *Oro*.",
        "Zea, L. (2021). *Zinc*.",
        "Anexos",
    ];
    assert_eq!(docs.text()?, expected);
    Ok(())
}

#[test]
fn works_that_could_be_confused_are_told_apart() -> TestResult {
    let three = |last: &str, title: &str| book(&format!("Ana Paz; Luis Zea; {last}"), 2020, title);
    for (works, expected) in [
        // Mismos autores y año: una letra, en el orden de la bibliografía.
        (
            vec![
                book("Ana Paz", 2020, "Zinc")?,
                book("Ana Paz", 2020, "El agua")?,
                book("Ana Paz", 2021, "Oro")?,
            ],
            vec!["(Paz, 2020b)", "(Paz, 2020a)", "(Paz, 2021)"],
        ),
        // El mismo «et al.» para dos obras: se nombra a quien las distingue.
        (
            vec![three("Eva Rey", "Zinc")?, three("Eva Sol", "Agua")?],
            vec!["(Paz, Zea y Rey, 2020)", "(Paz, Zea y Sol, 2020)"],
        ),
        (
            vec![
                three("Eva Rey; X Uno", "Zinc")?,
                book("Ana Paz; Eva Sol; X Dos; X Tres", 2020, "Agua")?,
            ],
            vec!["(Paz, Zea, et al., 2020)", "(Paz, Sol, et al., 2020)"],
        ),
        // Comparten a los dos primeros: hay que llegar al tercero, aunque la otra vaya entera.
        (
            vec![
                three("Eva Rey", "Zinc")?,
                three("Eva Sol; X Uno; X Dos", "Agua")?,
            ],
            vec!["(Paz, Zea y Rey, 2020)", "(Paz, Zea, Sol, et al., 2020)"],
        ),
        (
            vec![three("Eva Rey", "Zinc")?, three("Eva Rey", "Agua")?],
            vec!["(Paz et al., 2020b)", "(Paz et al., 2020a)"],
        ),
        (
            vec![
                three("Eva Rey", "Zinc")?,
                three("Eva Rey; Ivo Sol", "Agua")?,
            ],
            vec!["(Paz, Zea y Rey, 2020)", "(Paz, Zea, Rey y Sol, 2020)"],
        ),
        // Si ya las distinguen las iniciales, el «et al.» se queda corto.
        (
            vec![
                three("Eva Rey", "Zinc")?,
                book("Luis Paz; Eva Zea; Ivo Sol", 2020, "Agua")?,
            ],
            vec!["(A. Paz et al., 2020)", "(L. Paz et al., 2020)"],
        ),
        // Dos personas con el mismo apellido, aunque sean de otro año.
        (
            vec![
                book("Ana Paz", 2020, "Zinc")?,
                book("Luis Paz; Eva Rey", 2021, "Agua")?,
            ],
            vec!["(A. Paz, 2020)", "(L. Paz y Rey, 2021)"],
        ),
        // La misma, que unas veces firma con un nombre y otras con dos.
        (
            vec![book("A. Paz", 2020, "Zinc")?, {
                let mut other = book("Ana Paz", 2021, "Agua")?;
                other.authors = vec![Contributor::person(Some("Ana María"), "Paz")?];
                other
            }],
            vec!["(Paz, 2020)", "(Paz, 2021)"],
        ),
    ] {
        let marks = ["①", "②", "③"];
        let paragraphs: Vec<String> = marks[..works.len()]
            .iter()
            .map(|mark| format!("Uno {mark}"))
            .collect();
        let paragraphs: Vec<&str> = paragraphs.iter().map(String::as_str).collect();
        let docs = Docs::open(&paragraphs, &works)?;
        for (mark, work) in marks.iter().zip(&works) {
            docs.cite_all(&[(mark, work.title.as_deref().unwrap_or_default())])?;
        }
        docs.update("apa7")?;
        let expected: Vec<String> = expected
            .iter()
            .map(|citation| format!("Uno {citation}"))
            .collect();
        assert_eq!(docs.text()?[..works.len()], expected);
    }
    Ok(())
}

/// La letra va también en la bibliografía, y desaparece cuando ya no hace falta.
#[test]
fn letters_come_and_go() -> TestResult {
    let mut undated = book("Eva Rey", 2020, "Uno")?;
    undated.date = None;
    let mut other = undated.clone();
    other.title = Some("Dos".into());
    let works = [
        book("Ana Paz", 2020, "Zinc")?,
        book("Ana Paz", 2020, "Agua")?,
        undated,
        other,
    ];
    let docs = Docs::open(&["Uno ①, dos ②, tres ③, cuatro ④."], &works)?;
    docs.cite_all(&[("①", "Zinc"), ("②", "Agua"), ("③", "Uno"), ("④", "Dos")])?;
    docs.update("apa7")?;
    let expected = [
        "Uno (Paz, 2020b), dos (Paz, 2020a), tres (Rey, s. f.-b), cuatro (Rey, s. f.-a).",
        "# Referencias",
        "Paz, A. (2020a). *Agua*.",
        "Paz, A. (2020b). *Zinc*.",
        "Rey, E. (s. f.-a). *Dos*.",
        "Rey, E. (s. f.-b). *Uno*.",
    ];
    assert_eq!(docs.text()?, expected);
    docs.act("Docs.erase('(Paz, 2020b)')")?;
    docs.update("apa7")?;
    let expected = [
        "Uno , dos (Paz, 2020), tres (Rey, s. f.-b), cuatro (Rey, s. f.-a).",
        "# Referencias",
        "Paz, A. (2020). *Agua*.",
        "Rey, E. (s. f.-a). *Dos*.",
        "Rey, E. (s. f.-b). *Uno*.",
    ];
    assert_eq!(docs.text()?, expected);
    Ok(())
}

/// La sexta edición nombra a todos la primera vez, y se puede cambiar de una a otra.
#[test]
fn the_edition_can_be_changed() -> TestResult {
    let mut article = book("Ana Paz; Luis Zea; Eva Rey", 2020, "Agua")?;
    article.item_type = ItemType::Article;
    article.container_title = Some("Gaceta".into());
    article.repository_url = Some("https://ejemplo.pe/1".into());
    let docs = Docs::open(&["Uno ① y dos ②.", "Tres ③."], &[article])?;
    docs.cite_all(&[("①", "Agua"), ("②", "Agua")])?;
    docs.act("Docs.click('③')")?;
    docs.cite_as("Agua", "7", true)?;
    let seventh = [
        "Uno (Paz et al., 2020) y dos (Paz et al., 2020).",
        "Tres Paz et al. (2020, p. 7).",
        "# Referencias",
        "Paz, A., Zea, L., y Rey, E. (2020). Agua. *Gaceta*. https://ejemplo.pe/1",
    ];
    let sixth = [
        "Uno (Paz, Zea y Rey, 2020) y dos (Paz et al., 2020).",
        "Tres Paz et al. (2020, p. 7).",
        "# Referencias",
        "Paz, A., Zea, L., y Rey, E. (2020). Agua. *Gaceta*. Recuperado de https://ejemplo.pe/1",
    ];
    for (edition, expected) in [
        ("apa7", &seventh),
        ("apa6", &sixth),
        ("apa7", &seventh),
        ("apa6", &sixth),
    ] {
        docs.update(edition)?;
        assert_eq!(docs.text()?, *expected);
        assert_eq!(docs.run("readPanel().edition")?, edition, "se recuerda");
    }
    // Lo que se cita después sigue en la edición elegida.
    docs.click_after("Tres ")?;
    docs.cite("Agua")?;
    assert!(
        docs.text()?[1].starts_with("Tres (Paz, Zea y Rey, 2020) Paz"),
        "{:?}",
        docs.text()?
    );
    Ok(())
}

#[test]
fn what_was_corrected_by_hand_is_respected() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
        book("Eva Rey", 2000, "Oro")?,
    ];
    let docs = Docs::open(&["Uno ①.", "Dos ②.", "Tres ③."], &works)?;
    docs.cite_all(&[("①", "Agua"), ("②", "Zinc"), ("③", "Oro")])?;
    docs.update("apa7")?;
    docs.act("Docs.type('(Pa', 'x')")?;
    docs.act("Docs.erase('ax')")?;
    docs.act("Docs.type('(P', 'az y otros')")?;
    docs.act("Docs.type('Zinc', ' puro')")?;
    // Corrige además el autor en Kento: lo demás sí tiene que cambiar.
    let mut works = works;
    for work in &mut works {
        work.authors.push(Contributor::person(Some("Ivo"), "Sol")?);
    }
    docs.bring(&works)?;
    let answer = docs.update("apa7")?;
    let expected = [
        "Uno (Paz y otrosz, 2020).",
        "Dos (Zea y Sol, 2021).",
        "Tres (Rey y Sol, 2000).",
        "# Referencias",
        "Paz, A., y Sol, I. (2020). *Agua*.",
        "Rey, E., y Sol, I. (2000). *Oro*.",
        "Zea, L. (2021). *Zinc puro*.",
    ];
    assert_eq!(docs.text()?, expected);
    assert_eq!(
        answer["notes"],
        json!([
            "1 cita corregida a mano: la dejé como está.",
            "1 referencia corregida a mano: la dejé como está.",
        ])
    );
    // Ni siquiera al dejar de citarla se borra lo que alguien escribió.
    docs.act("Docs.erase('(Zea y Sol, 2021)')")?;
    docs.update("apa7")?;
    assert_eq!(docs.text()?[4..], expected[4..]);
    Ok(())
}

/// Al quitar una obra de un paréntesis se borra solo una parte, y el resto se recompone.
#[test]
fn part_of_a_citation_can_be_erased() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
        book("Eva Rey", 2000, "Oro")?,
    ];
    for (erased, expected) in [
        ("; Zea, 2021", "(Paz, 2020; Rey, 2000)"),
        ("Zea, 2021)", "(Paz, 2020; Rey, 2000)"),
        ("Paz, 2020; ", "(Rey, 2000; Zea, 2021)"),
        ("(Paz, 2020; ", "(Rey, 2000; Zea, 2021)"),
        ("Rey, 2000", "(Paz, 2020; Zea, 2021)"),
        (")", "(Paz, 2020; Rey, 2000; Zea, 2021)"),
    ] {
        let docs = Docs::open(&["Uno ◆●■."], &works)?;
        docs.cite_all(&[("◆", "Agua"), ("●", "Oro"), ("■", "Zinc")])?;
        docs.update("apa7")?;
        assert_eq!(docs.text()?[0], "Uno (Paz, 2020; Rey, 2000; Zea, 2021).");
        docs.act(&format!("Docs.erase({})", Value::from(erased)))?;
        let answer = docs.update("apa7")?;
        assert_eq!(
            docs.text()?[0],
            format!("Uno {expected}."),
            "sin «{erased}»"
        );
        assert_eq!(answer["notes"], json!([]));
        let references = docs
            .text()?
            .iter()
            .filter(|line| line.contains(")."))
            .count()
            - 1;
        assert_eq!(references, expected.split("; ").count(), "sin «{erased}»");
    }
    Ok(())
}

/// Lo que se corrige en Kento llega a lo que ya estaba citado, aunque cambie de sitio en la lista.
#[test]
fn corrections_in_kento_reach_the_document() -> TestResult {
    let mut works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
        book("Eva Rey", 2000, "Oro")?,
    ];
    let docs = Docs::open(&["Uno ①, dos ② y tres ③."], &works)?;
    docs.cite_all(&[("①", "Agua"), ("②", "Zinc"), ("③", "Oro")])?;
    docs.update("apa7")?;
    works[0] = book("Ana Zurita", 2022, "El agua")?;
    works[1].doi = kento_core::Doi::parse("10.1234/zinc").ok();
    docs.bring(&works)?;
    docs.update("apa7")?;
    let expected = [
        "Uno (Zurita, 2022), dos (Zea, 2021) y tres (Rey, 2000).",
        "# Referencias",
        "Rey, E. (2000). *Oro*.",
        "Zea, L. (2021). *Zinc*. https://doi.org/10.1234/zinc",
        "Zurita, A. (2022). *El agua*.",
    ];
    assert_eq!(docs.text()?, expected);
    // El enlace de la cita también cambia, aunque diga lo mismo.
    let links = docs.run("links(Docs.paragraphs()[0])")?;
    assert_eq!(
        links[1],
        json!(["(Zea, 2021)", "https://doi.org/10.1234/zinc"])
    );
    Ok(())
}

/// Dos obras que en Kento se unen en una son una también en el documento.
#[test]
fn works_joined_in_kento_are_joined_here() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Ana Paz", 2021, "Agua (v2)")?,
    ];
    let docs = Docs::open(&["Uno ① y dos ②."], &works)?;
    docs.cite_all(&[("①", "Agua"), ("②", "Agua (v2)")])?;
    docs.update("apa7")?;
    let mut joined: Value = serde_json::from_str(&copied(&works)?)?;
    let gone = joined["works"]
        .as_array_mut()
        .and_then(|works| (!works.is_empty()).then(|| works.remove(0)));
    let code = gone
        .map(|work| work["codes"][0].clone())
        .ok_or("sin obras")?;
    joined["works"][0]["codes"]
        .as_array_mut()
        .ok_or("sin códigos")?
        .push(code);
    docs.run(&format!("saveWorks({})", Value::from(joined.to_string())))?;
    docs.update("apa7")?;
    let expected = [
        "Uno (Paz, 2021) y dos (Paz, 2021).",
        "# Referencias",
        "Paz, A. (2021). *Agua (v2)*.",
        "",
    ];
    assert_eq!(docs.text()?, expected);
    Ok(())
}

/// Una obra borrada en Kento sigue citada: no se ofrece, pero no se pierde.
#[test]
fn works_removed_from_kento_stay_cited() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
    ];
    let docs = Docs::open(&["Uno ① y dos ②."], &works)?;
    docs.cite_all(&[("①", "Agua"), ("②", "Zinc")])?;
    let listed = docs.bring(&works[..1])?;
    assert_eq!(listed["works"].as_array().map(Vec::len), Some(1));
    let answer = docs.update("apa7")?;
    assert_eq!(
        (&answer["cited"], &answer["notes"]),
        (&json!(2), &json!([]))
    );
    assert_eq!(docs.text()?[3], "Zea, L. (2021). *Zinc*.");
    Ok(())
}

/// Un texto traído de otro documento puede citar obras que este no conoce.
#[test]
fn unknown_works_are_left_alone() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
    ];
    let docs = Docs::open(&["Uno ◆● y dos ■."], &works)?;
    docs.cite_all(&[("◆", "Agua"), ("●", "Zinc"), ("■", "Agua")])?;
    docs.update("apa7")?;
    let before = docs.text()?;
    // Otro documento, donde solo se tiene la primera.
    docs.act("Docs.properties = {}")?;
    docs.bring(&works[..1])?;
    let answer = docs.update("apa7")?;
    assert_eq!(docs.text()?, before, "ni la cita ni su referencia se tocan");
    let note = "1 obra citada no está en tu lista: tráela otra vez de Kento.";
    assert_eq!(
        (&answer["cited"], &answer["notes"]),
        (&json!(1), &json!([note]))
    );
    Ok(())
}

#[test]
fn citations_are_found_all_over_the_document() -> TestResult {
    let works = [
        book("Ana Paz; Luis Zea; Eva Rey", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
        book("Eva Rey", 2000, "Oro")?,
        book("Ivo Sol", 1999, "Uranio")?,
    ];
    let docs = Docs::open(&[], &works)?;
    let saved = "const { properties } = Docs;";
    docs.act(&format!(
        "{saved}
        const image = p('Una imagen ② al lado');
        image.letters.splice(3, 0, {{ object: '[imagen]' }});
        const note = new Footnote([p('En la nota ④')]);
        Docs.open(
            new Tab(
                [contents(p('Referencias')), new ListItem('Uno ①'), table(row(cell(p('')), cell(p('Celda ③')), cell(p('Referencias')))), image],
                [note],
                [new Tab([p('Otra pestaña ⑤')])],
            ),
            new Tab([p('La última ⑥')]),
        );
        Docs.properties = properties;"
    ))?;
    docs.cite_all(&[
        ("①", "Agua"),
        ("②", "Agua"),
        ("③", "Zinc"),
        ("④", "Oro"),
        ("⑤", "Uranio"),
        ("⑥", "Agua"),
    ])?;
    docs.update("apa6")?;
    let expected = [
        // Lo que dice el índice no es el título de la bibliografía.
        "Referencias",
        "- Uno (Paz, Zea y Rey, 2020)",
        "",
        "Celda (Zea, 2021)",
        "Referencias",
        "Una[imagen] imagen (Paz et al., 2020) al lado",
        "# Referencias",
        "Paz, A., Zea, L., y Rey, E. (2020). *Agua*.",
        "Rey, E. (2000). *Oro*.",
        "Sol, I. (1999). *Uranio*.",
        "Zea, L. (2021). *Zinc*.",
        "En la nota (Rey, 2000)",
        "Otra pestaña (Sol, 1999)",
        "La última (Paz et al., 2020)",
    ];
    assert_eq!(docs.text()?, expected);
    Ok(())
}

#[test]
fn the_panel_opens_from_its_menu() -> TestResult {
    let docs = Docs::open(&[""], &[])?;
    docs.act("onOpen()")?;
    let menu = json!({"name": "Kento", "items": [["Abrir el panel", "openPanel"]]});
    assert_eq!(docs.run("Docs.menu")?, menu);
    docs.act("openPanel()")?;
    assert_eq!(docs.run("Docs.shown.title")?, "Kento");
    let html = docs.run("Docs.shown.html")?;
    assert!(
        html.as_str()
            .is_some_and(|html| html.starts_with("<!doctype html>")),
        "{html}"
    );
    // Se escribe dentro de un texto de JavaScript: con esto, dejaría de serlo.
    let page = include_str!("../assets/docs/panel.html");
    assert!(!page.contains('`') && !page.contains("${"));
    Ok(())
}

#[test]
fn only_what_kento_copies_is_accepted() -> TestResult {
    let works = [book("Ana Paz", 2020, "Agua")?];
    let docs = Docs::open(&["|"], &works)?;
    let before = docs.run("readPanel()")?;
    for (text, expected) in [
        ("", "Eso no son tus obras."),
        ("hola", "Eso no son tus obras."),
        ("null", "Eso no son tus obras."),
        (r#"{"kento": 1}"#, "Eso no son tus obras."),
        (
            r#"{"kento": 2, "works": []}"#,
            "Kento y este panel son de versiones distintas.",
        ),
    ] {
        let answer = docs.run(&format!("saveWorks({})", Value::from(text)))?;
        let problem = answer["problem"].as_str().unwrap_or_default();
        assert!(problem.starts_with(expected), "{text}: {problem}");
    }
    assert_eq!(docs.run("readPanel()")?, before);
    let work = &before["works"][0];
    let expected = json!({
        "code": "000000000001", "title": "Agua", "kind": "libro", "draft": true,
        "year": "2020", "names": "Paz", "first": null, "authors": "Paz",
    });
    assert_eq!(*work, expected);
    Ok(())
}

/// Google guarda poco en cada documento. Lo que no cabe se dice, y no estropea lo que había.
#[test]
fn a_large_library_fits_or_is_refused() -> TestResult {
    let docs = Docs::open(&["|"], &[book("Ana Paz", 2020, "Agua")?])?;
    // Lo que ocupa cada obra lo pone su título, que aquí no se puede comprimir.
    let library = |count: u32, letters: u32| {
        format!(
            "saveWorks((() => {{
                let seed = 7;
                const noise = () => (seed = Math.imul(seed, 48271) >>> 0).toString(36);
                const title = () => {{
                    let title = '';
                    while (title.length < {letters}) title += noise();
                    return title;
                }};
                const works = Array.from({{ length: {count} }}, (_, i) => (
                    {{ codes: [i.toString(16)], title: title(), names: ['A'], year: '2020' }}));
                return JSON.stringify({{ kento: 1, works }});
            }})())"
        )
    };
    let answer = docs.run(&library(300, 1000))?;
    assert_eq!(answer["works"].as_array().map(Vec::len), Some(300));
    let parts = "Object.keys(Docs.properties).length";
    assert!(docs.run(parts)?.as_u64() > Some(20), "va en partes");

    let answer = docs.run(&library(600, 1000))?;
    let problem = answer["problem"].as_str().unwrap_or_default();
    assert!(problem.starts_with("Son demasiadas obras"), "{answer}");
    assert_eq!(docs.run("readPanel().works.length")?, 300);

    // Al traer menos, las de antes no se quedan ocupando sitio.
    docs.bring(&[])?;
    assert_eq!(
        docs.run("Object.keys(Docs.properties)")?,
        json!(["edition", "works0"])
    );
    assert_eq!(docs.run("readPanel().works.length")?, 0);
    Ok(())
}

/// Quien toque a mano la dirección de un enlace no estropea lo demás.
#[test]
fn a_broken_link_does_not_stop_the_update() -> TestResult {
    let docs = Docs::open(&["Uno ① y dos ②."], &[book("Ana Paz", 2020, "Agua")?])?;
    docs.act("Docs.click('①')")?;
    docs.cite_as("Agua", "45", false)?;
    docs.act(
        "for (const letter of Docs.paragraphs()[0].letters) {
            if (letter.link) letter.link = letter.link.replace('p=45', 'p=%E0%A4%A');
        }",
    )?;
    docs.cite_all(&[("②", "Agua")])?;
    let answer = docs.update("apa7")?;
    assert_eq!(answer["cited"], 1);
    assert_eq!(docs.text()?.len(), 3);
    Ok(())
}

/// Quien escribe toca las citas de muchas formas sin querer cambiar lo que dicen.
#[test]
fn touching_a_citation_is_not_correcting_it() -> TestResult {
    let works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
    ];
    // Una palabra en negrita.
    let docs = Docs::open(&["Uno |."], &works)?;
    docs.cite("Agua")?;
    docs.act("Docs.paragraphs()[0].editAsText().setBold(5, 7, true)")?;
    let answer = docs.update("apa7")?;
    assert_eq!(docs.text()?[0], "Uno (**Paz**, 2020).");
    assert_eq!(answer["notes"], json!([]));

    // El paréntesis que cierra, borrado al citar otra detrás.
    let docs = Docs::open(&["Uno |."], &works)?;
    docs.cite("Agua")?;
    docs.act("Docs.erase(')')")?;
    docs.click_after("2020")?;
    docs.cite("Zinc")?;
    assert_eq!(docs.text()?[0], "Uno (Paz, 2020 (Zea, 2021).");
    docs.update("apa7")?;
    assert_eq!(docs.text()?[0], "Uno (Paz, 2020) (Zea, 2021).");
    Ok(())
}

/// El aspecto que se le dé a una cita se conserva cuando cambia lo que dice.
#[test]
fn a_rewritten_citation_keeps_its_looks() -> TestResult {
    let mut works = [book("Ana Paz", 2020, "Agua")?];
    let docs = Docs::open(&["Uno |."], &works)?;
    docs.cite("Agua")?;
    docs.act(
        "const text = Docs.paragraphs()[0].editAsText();
        text.setFontFamily(4, 14, 'Garamond').setForegroundColor(4, 14, '#333333').setItalic(4, 14, true)",
    )?;
    works[0] = book("Ana Paz", 2022, "Agua")?;
    docs.bring(&works)?;
    docs.update("apa7")?;
    assert_eq!(docs.text()?[0], "Uno *(Paz, 2022)*.");
    let looks = "[...new Set(Docs.paragraphs()[0].letters.slice(4, 15).map(({ font, color }) => `${font} ${color}`))]";
    assert_eq!(docs.run(looks)?, json!(["Garamond #333333"]));
    Ok(())
}

/// Una cita corregida no se lleva por delante a la que tiene pegada.
#[test]
fn a_corrected_citation_does_not_freeze_its_neighbour() -> TestResult {
    let mut works = [
        book("Ana Paz", 2020, "Agua")?,
        book("Luis Zea", 2021, "Zinc")?,
    ];
    let docs = Docs::open(&["Uno ◆ ●."], &works)?;
    docs.cite_all(&[("◆", "Agua")])?;
    docs.act("Docs.type('(', 'véase ')")?;
    docs.cite_all(&[("●", "Zinc")])?;
    assert_eq!(docs.text()?[0], "Uno (véase Paz, 2020) (Zea, 2021).");
    // Pegadas del todo.
    docs.act("Docs.paragraphs()[0].letters.splice(21, 1)")?;
    works[1] = book("Luis Zea", 2022, "Zinc")?;
    docs.bring(&works)?;
    docs.update("apa7")?;
    assert_eq!(docs.text()?[0], "Uno (véase Paz, 2020)(Zea, 2022).");
    Ok(())
}

/// Con páginas, el autor se repite: «(Paz, 2019, p. 4, 2021)» no se entendería.
#[test]
fn years_are_not_joined_when_there_are_pages() -> TestResult {
    let works = [
        book("Ana Paz", 2019, "Agua")?,
        book("Ana Paz", 2021, "Oro")?,
    ];
    let docs = Docs::open(&["Uno |."], &works)?;
    docs.cite_as("Agua", "4", false)?;
    docs.cite("Oro")?;
    docs.cite_as("Agua", "9", false)?;
    docs.update("apa7")?;
    let expected = "Uno (Paz, 2019, p. 4; Paz, 2019, p. 9; Paz, 2021).";
    assert_eq!(docs.text()?[0], expected);
    Ok(())
}
