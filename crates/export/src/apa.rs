//! Citas y referencias en APA, sexta y séptima edición, para quien escribe en español.
//!
//! Sale en JSON porque aún falta algo que solo sabe quien las pone en un documento: si dos
//! obras citadas se distinguen con una letra (2020a y 2020b), cuál es la primera mención y
//! hasta dónde hay que alargar un «et al.».

use std::borrow::Cow;

use kento_core::{Contributor, Item, ItemData, ItemType, PartialDate, ReviewStatus, canonical_key};
use percent_encoding::{AsciiSet, CONTROLS, utf8_percent_encode};
use serde_json::{Value, json};
use unicode_normalization::UnicodeNormalization;

use crate::{Reference, cited, link, thesis};

/// La versión de este formato. El panel de un documento puede llevar meses pegado allí.
const VERSION: u8 = 1;

/// Cuántos apellidos se llegan a nombrar para que dos «et al.» no se confundan.
const MOST_NAMED: usize = 5;

/// Las partículas que en un nombre de pila se dejan enteras: «María de los Ángeles», «M. de
/// los Á.».
const PARTICLES: &[&str] = &[
    "da", "das", "de", "del", "den", "der", "di", "do", "dos", "du", "e", "el", "la", "las", "los",
    "van", "von", "y",
];

/// Con lo que puede empezar un título sin que cuente para ordenarlo.
const ARTICLES: &[&str] = &[
    "a", "an", "as", "el", "la", "las", "lo", "los", "o", "os", "the", "um", "uma", "un", "una",
    "unas", "unos",
];

/// Lo que no puede ir tal cual en un enlace.
const UNSAFE: &AsciiSet = &CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'<')
    .add(b'>')
    .add(b'\\')
    .add(b'^')
    .add(b'`')
    .add(b'{')
    .add(b'|')
    .add(b'}');
/// En un DOI, además, lo que cortaría la dirección.
const UNSAFE_IN_DOI: &AsciiSet = &UNSAFE.add(b'#').add(b'%').add(b'?');

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Edition {
    Sixth,
    Seventh,
}

/// Un trozo de una referencia y cómo va: `i`, en cursiva; `t`, es el título; `y`, el año, que
/// puede llevar una letra detrás; `u`, una dirección.
type Piece = (String, &'static str);

pub(crate) fn document(references: &[Reference]) -> String {
    let mut works: Vec<_> = references.iter().map(|one| &one.item).collect();
    works.sort_by_cached_key(|item| order(&item.data));
    let works: Vec<Value> = works.into_iter().map(work).collect();
    json!({"kento": VERSION, "works": works}).to_string()
}

fn work(item: &Item) -> Value {
    let data = &item.data;
    let people: Vec<_> = data.authors.iter().map(cited).collect();
    let initials = match people.first().map(Cow::as_ref) {
        Some(Contributor::Person {
            given: Some(given), ..
        }) => initials(given),
        _ => String::new(),
    };
    let surnames: Vec<&str> = people.iter().map(|person| surname(person)).collect();
    // Los PDF que tiene, y no su número: el mismo PDF es la misma obra en cualquier biblioteca.
    let codes = item.files.iter().map(|file| {
        let mut code = file.sha256.to_string();
        code.truncate(12);
        code
    });
    let mut work = json!({
        "codes": codes.collect::<Vec<_>>(),
        "title": title(data),
        "kind": data.item_type.label(),
        "draft": item.review_status == ReviewStatus::Draft,
        "year": year(data),
        // Para distinguirla de otras: los primeros apellidos y las iniciales del primer autor.
        "people": surnames.iter().take(MOST_NAMED + 1).map(|name| letters(name)).collect::<Vec<_>>(),
        "initials": initials,
        "names": if surnames.is_empty() { vec![untitled_author(data)] } else { named(&surnames) },
        // La sexta edición nombra a todos la primera vez, si no pasan de cinco.
        "first": (3..=5).contains(&surnames.len()).then(|| all(&surnames)),
        "link": address(data),
        "apa7": reference(data, Edition::Seventh),
        "apa6": reference(data, Edition::Sixth),
    });
    flatten(&mut work);
    work["order"] = order(data).into();
    work
}

/// Todo en una línea: un salto dentro de un título partiría en dos el párrafo donde va.
fn flatten(value: &mut Value) {
    match value {
        Value::String(text) if text.contains(char::is_whitespace) => {
            let mut flat = String::with_capacity(text.len());
            for c in text
                .chars()
                .map(|c| if c.is_whitespace() { ' ' } else { c })
            {
                if c != ' ' || !flat.ends_with(' ') {
                    flat.push(c);
                }
            }
            *text = flat;
        }
        Value::Array(values) => values.iter_mut().for_each(flatten),
        Value::Object(fields) => fields.values_mut().for_each(flatten),
        _ => {}
    }
}

// En el texto ---------------------------------------------------------------------------------

fn surname(person: &Contributor) -> &str {
    match person {
        Contributor::Person { family: name, .. } | Contributor::Literal { name, .. } => name,
    }
}

/// Cómo se nombra a los autores, de la forma más corta a la más larga. La primera es la
/// normal; las demás, para cuando valdría para dos obras.
fn named(surnames: &[&str]) -> Vec<String> {
    // «Et al.» es plural: no puede quedarse en lugar de uno solo.
    let most = surnames.len().saturating_sub(2);
    let mut forms: Vec<String> = (1..=most.min(MOST_NAMED))
        .map(|count| match &surnames[..count] {
            [only] => format!("{only} et al."),
            several => format!("{}, et al.", several.join(", ")),
        })
        .collect();
    if most <= MOST_NAMED {
        forms.push(all(surnames));
    }
    forms
}

fn all(surnames: &[&str]) -> String {
    match surnames {
        [] => String::new(),
        [only] => (*only).to_owned(),
        [rest @ .., last] => format!("{} {} {last}", rest.join(", "), and(last)),
    }
}

/// «y», o «e» delante del sonido «i»: «Paz e Ibáñez», pero «Paz y Hierro».
fn and(next: &str) -> &'static str {
    let key = canonical_key(next).unwrap_or_default();
    let mut sounds = key.trim_start_matches('h').chars();
    let begins_with_i = matches!(sounds.next(), Some('i' | 'y'));
    let is_vowel = |c| matches!(c, 'a' | 'e' | 'i' | 'o' | 'u' | ' ');
    if begins_with_i && !sounds.next().is_none_or(is_vowel) {
        "e"
    } else {
        "y"
    }
}

/// Sin autor, su lugar lo ocupa el título.
fn untitled_author(data: &ItemData) -> String {
    if stands_alone(data) {
        title(data).to_owned()
    } else {
        format!("“{}”", title(data))
    }
}

fn year(data: &ItemData) -> String {
    let year = data.date.map(PartialDate::year);
    year.map_or_else(|| "s. f.".to_owned(), |year| year.to_string())
}

// En la bibliografía --------------------------------------------------------------------------

fn reference(data: &ItemData, edition: Edition) -> Vec<Piece> {
    let plain = |text: &str| (text.to_owned(), "");
    let authors = listed(&data.authors, edition);
    let date = vec![plain("("), (year(data), "y"), plain(")")];
    let source = source(data, edition).into_iter();
    let parts: Vec<Vec<Piece>> = if authors.is_empty() {
        [heading(data, edition), date]
            .into_iter()
            .chain(source)
            .collect()
    } else {
        let start = [vec![(authors, "")], date, heading(data, edition)];
        start.into_iter().chain(source).collect()
    };

    let mut pieces: Vec<Piece> = Vec::new();
    for mut part in parts {
        // Cada parte acaba en punto, salvo que ya acabe en uno o en un signo que hace de punto.
        let closed =
            (part.last()).is_some_and(|(text, _)| text.ends_with(['.', '?', '!', '…', ':']));
        part.push(plain(if closed { " " } else { ". " }));
        pieces.extend(part);
    }
    match where_to_find(data) {
        // Tras una dirección no va punto: parecería parte de ella.
        Some(address) => {
            if edition == Edition::Sixth && data.doi.is_none() {
                pieces.push(plain("Recuperado de "));
            }
            pieces.push((address, "u"));
        }
        None => {
            if let Some((last, _)) = pieces.last_mut() {
                last.truncate(last.trim_end().len());
            }
        }
    }
    joined(pieces)
}

/// Los autores con el apellido delante: «Quispe Tineo, C. A., y Paz, A.».
fn listed(authors: &[Contributor], edition: Edition) -> String {
    let names = authors.iter().map(|person| match cited(person).as_ref() {
        Contributor::Person {
            given: Some(given),
            family,
            ..
        } => format!("{family}, {}", initials(given)),
        whole => whole.to_string(),
    });
    let names: Vec<String> = names.collect();
    // Si pasan de tantos, van los primeros y el último.
    let most = match edition {
        Edition::Seventh => 20,
        Edition::Sixth => 7,
    };
    match names.as_slice() {
        [] => String::new(),
        [only] => only.clone(),
        [first @ .., last] if names.len() > most => {
            format!("{}, … {last}", first[..most - 1].join(", "))
        }
        [rest @ .., last] => format!("{}, {} {last}", rest.join(", "), and(last)),
    }
}

/// «C. A.» de «César Augusto», y «J.-P.» de «Jean-Paul».
fn initials(given: &str) -> String {
    let mut spaced = String::with_capacity(given.len());
    for c in given.nfc() {
        // «C.A.» son dos nombres.
        if c.is_alphabetic() && spaced.ends_with('.') {
            spaced.push(' ');
        }
        spaced.push(c);
    }
    let words = spaced.split_whitespace().filter_map(|word| {
        if PARTICLES.contains(&word) {
            return Some(word.to_owned());
        }
        let letters = word.split(['-', '‐', '‑']).filter_map(|part| {
            let letter = part.chars().find(|c| c.is_alphabetic())?;
            Some(format!("{}.", letter.to_uppercase()))
        });
        let letters: Vec<String> = letters.collect();
        (!letters.is_empty()).then(|| letters.join("-"))
    });
    words.collect::<Vec<_>>().join(" ")
}

fn title(data: &ItemData) -> &str {
    data.title.as_deref().unwrap_or("[Sin título]")
}

/// Si es una obra entera, y no parte de una revista o de un libro. Va en cursiva.
fn stands_alone(data: &ItemData) -> bool {
    match data.item_type {
        ItemType::Article | ItemType::BookChapter => false,
        ItemType::ConferencePaper => data.container_title.is_none(),
        _ => true,
    }
}

/// El título y lo que lo acompaña entre paréntesis o corchetes.
fn heading(data: &ItemData, edition: Edition) -> Vec<Piece> {
    let look = if stands_alone(data) { "it" } else { "t" };
    let volume = data.volume.as_deref();
    let note = match data.item_type {
        ItemType::Thesis => {
            let name = thesis::name_in(None, thesis::level(data));
            // Si está en un repositorio, la universidad va con ella; si no, es quien la guarda.
            let school = data.institution.as_ref().filter(|_| is_online(data));
            let name = [Some(name), school.map(String::as_str)];
            let name: Vec<&str> = name.into_iter().flatten().collect();
            let name = name.join(", ");
            Some(match edition {
                Edition::Seventh => format!("[{name}]"),
                Edition::Sixth => format!("({name})"),
            })
        }
        ItemType::Report => (data.issue.as_ref()).map(|number| format!("(Informe n.º {number})")),
        ItemType::Preprint if edition == Edition::Seventh => {
            data.arxiv_id.as_ref().map(|id| format!("(arXiv:{id})"))
        }
        ItemType::Book => volume.map(|volume| format!("(Vol. {volume})")),
        _ => None,
    };
    let mut heading = vec![(title(data).to_owned(), look)];
    heading.extend(note.map(|note| (format!(" {note}"), "")));
    heading
}

/// Dónde apareció: la revista, el libro, la editorial o la universidad.
fn source(data: &ItemData, edition: Edition) -> Vec<Vec<Piece>> {
    let plain = |text: String| (text, "");
    let italic = |text: &str| (text.to_owned(), "i");
    let container = data.container_title.as_deref();
    let volume = data.volume.as_deref();
    let publisher = match data.item_type {
        ItemType::Article => None,
        ItemType::Thesis => (data.institution.as_deref()).filter(|_| !is_online(data)),
        ItemType::Report => data.publisher.as_deref().or(data.institution.as_deref()),
        ItemType::Preprint | ItemType::Other => container.or(data.publisher.as_deref()),
        _ => data.publisher.as_deref(),
    };
    let archive = data.arxiv_id.as_ref().map(|_| "arXiv");
    let publisher = publisher.or(archive.filter(|_| data.item_type == ItemType::Preprint));
    let pages = data.pages.as_deref().map(pages).unwrap_or_default();

    let mut source = Vec::new();
    match (data.item_type, container) {
        (ItemType::Article, Some(journal)) => {
            let mut part = vec![italic(journal)];
            match (volume, data.issue.as_deref()) {
                (Some(volume), issue) => {
                    part.extend([plain(", ".to_owned()), italic(volume)]);
                    part.extend(issue.map(|issue| plain(format!("({issue})"))));
                }
                (None, Some(issue)) => part.push(plain(format!(", ({issue})"))),
                (None, None) => {}
            }
            if !pages.is_empty() {
                // Las revistas que solo salen en internet numeran artículos, no páginas.
                let is_number = pages.strip_prefix(['e', 'E']).is_some_and(|rest| {
                    !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit())
                });
                let article = if is_number && edition == Edition::Seventh {
                    "Artículo "
                } else {
                    ""
                };
                part.push(plain(format!(", {article}{pages}")));
            }
            source.push(part);
        }
        (ItemType::BookChapter | ItemType::ConferencePaper, Some(book)) => {
            let several = pages.contains(['-', ',']);
            let pages = (!pages.is_empty())
                .then(|| format!("{} {pages}", if several { "pp." } else { "p." }));
            let volume = volume.map(|volume| format!("Vol. {volume}"));
            let place: Vec<String> = [volume, pages].into_iter().flatten().collect();
            let mut part = vec![plain("En ".to_owned()), italic(book)];
            if !place.is_empty() {
                part.push(plain(format!(" ({})", place.join(", "))));
            }
            source.push(part);
        }
        _ => {}
    }
    // Si la publica su propio autor, no se repite.
    let author = data.authors.first().map(ToString::to_string);
    let is_author = |name: &str| {
        data.authors.len() == 1 && author.as_deref().and_then(canonical_key) == canonical_key(name)
    };
    source.extend(
        publisher
            .filter(|name| !is_author(name))
            .map(|name| vec![plain(name.to_owned())]),
    );
    source
}

/// «45-58», aunque llegue con otra raya.
fn pages(text: &str) -> String {
    let ends = text.split(['-', '–', '—', '‐', '‑', '−']).map(str::trim);
    let ends: Vec<&str> = ends.filter(|end| !end.is_empty()).collect();
    ends.join("-")
}

fn is_online(data: &ItemData) -> bool {
    where_to_find(data).is_some()
}

/// La dirección como se escribe en la referencia.
fn where_to_find(data: &ItemData) -> Option<String> {
    let doi = data.doi.as_ref();
    doi.map(|doi| format!("https://doi.org/{doi}"))
        .or_else(|| link(data))
}

/// La misma dirección como enlace, si lo es.
fn address(data: &ItemData) -> Option<String> {
    if let Some(doi) = &data.doi {
        let doi = utf8_percent_encode(doi.as_str(), UNSAFE_IN_DOI);
        return Some(format!("https://doi.org/{doi}"));
    }
    let link =
        link(data).filter(|link| link.starts_with("https://") || link.starts_with("http://"));
    link.map(|link| utf8_percent_encode(&link, UNSAFE).to_string())
}

/// Une los trozos seguidos que van igual.
fn joined(pieces: Vec<Piece>) -> Vec<Piece> {
    let mut joined: Vec<Piece> = Vec::with_capacity(pieces.len());
    for (text, look) in pieces {
        match joined.last_mut() {
            Some((last, same)) if *same == look => last.push_str(&text),
            _ => joined.push((text, look)),
        }
    }
    joined
}

// El orden ------------------------------------------------------------------------------------

/// Un texto que, comparado letra a letra, deja las referencias en el orden de APA: por autores,
/// y las del mismo por año y título. «Nada» va siempre delante: quien firma solo, antes que él
/// mismo con otros, y lo que no tiene fecha, antes que lo que la tiene.
fn order(data: &ItemData) -> String {
    let names = data.authors.iter().take(20).map(|author| {
        let author = cited(author);
        match author.as_ref() {
            Contributor::Person {
                given: Some(given),
                family,
                ..
            } => {
                let initials = canonical_key(&initials(given)).unwrap_or_default();
                format!("{} {initials}", letters(family))
            }
            whole => letters(without_article(&whole.to_string())),
        }
    });
    // Los separadores ordenan solos: fin de los autores, otro autor, otra inicial, otra letra.
    let mut names = names.collect::<Vec<_>>().join("\n");
    let title = letters(without_article(title(data)));
    if names.is_empty() {
        names.clone_from(&title);
    }
    let year = data.date.map(|date| date.year().to_string());
    format!("{names}\t{}\t{title}", year.unwrap_or_default())
}

/// Solo letras y cifras, sin tildes. La eñe va detrás de toda la ene.
fn letters(text: &str) -> String {
    let text: String = text.nfc().collect();
    let parts = text.split(['ñ', 'Ñ']);
    let parts = parts.map(|part| canonical_key(part).unwrap_or_default().replace(' ', ""));
    parts.collect::<Vec<_>>().join("n~")
}

fn without_article(text: &str) -> &str {
    match text.split_once(' ') {
        Some((first, rest)) if ARTICLES.contains(&first.to_lowercase().as_str()) => rest,
        _ => text,
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use kento_core::{Contributor, Doi, ItemData, ItemType, PartialDate};

    use super::{Edition, address, and, initials, named, order, reference};

    type TestResult = Result<(), Box<dyn Error>>;

    fn text(text: &str) -> Option<String> {
        Some(text.to_owned())
    }

    /// Una obra de Ana Paz, de 2020.
    fn by_ana(item_type: ItemType) -> Result<ItemData, Box<dyn Error>> {
        Ok(ItemData {
            title: text("El agua en Puno"),
            date: Some(PartialDate::new(2020, Some(5), None)?),
            authors: vec![Contributor::person(Some("Ana"), "Paz")?],
            ..ItemData::new(item_type)
        })
    }

    /// Con las cursivas entre asteriscos.
    fn shown(data: &ItemData, edition: Edition) -> String {
        let pieces = reference(data, edition).into_iter();
        let shown = pieces.map(|(text, look)| match look {
            "i" | "it" => format!("*{text}*"),
            _ => text,
        });
        shown.collect()
    }

    #[test]
    fn each_kind_of_work_has_its_form() -> TestResult {
        let web = "https://ejemplo.pe/1";
        for (data, seventh, sixth) in [
            (
                ItemData {
                    container_title: text("Gaceta"),
                    volume: text("12"),
                    issue: text("3"),
                    pages: text("45 – 58"),
                    doi: Doi::parse("10.1234/x").ok(),
                    repository_url: text(web),
                    publisher: text("No sale"),
                    ..by_ana(ItemType::Article)?
                },
                "Paz, A. (2020). El agua en Puno. *Gaceta*, *12*(3), 45-58. https://doi.org/10.1234/x",
                "Paz, A. (2020). El agua en Puno. *Gaceta*, *12*(3), 45-58. https://doi.org/10.1234/x",
            ),
            (
                ItemData {
                    container_title: text("Gaceta"),
                    volume: text("12"),
                    pages: text("e0209899"),
                    repository_url: text(web),
                    ..by_ana(ItemType::Article)?
                },
                "Paz, A. (2020). El agua en Puno. *Gaceta*, *12*, Artículo e0209899. https://ejemplo.pe/1",
                "Paz, A. (2020). El agua en Puno. *Gaceta*, *12*, e0209899. Recuperado de https://ejemplo.pe/1",
            ),
            (
                ItemData {
                    title: text("¿Hay agua en Puno?"),
                    container_title: text("Gaceta"),
                    issue: text("3"),
                    ..by_ana(ItemType::Article)?
                },
                "Paz, A. (2020). ¿Hay agua en Puno? *Gaceta*, (3).",
                "Paz, A. (2020). ¿Hay agua en Puno? *Gaceta*, (3).",
            ),
            (
                ItemData {
                    language: text("en"),
                    institution: text("Universidad de Lima"),
                    degree: text("Master of Science"),
                    repository_url: text(web),
                    ..by_ana(ItemType::Thesis)?
                },
                "Paz, A. (2020). *El agua en Puno* [Tesis de maestría, Universidad de Lima]. https://ejemplo.pe/1",
                "Paz, A. (2020). *El agua en Puno* (Tesis de maestría, Universidad de Lima). Recuperado de https://ejemplo.pe/1",
            ),
            (
                ItemData {
                    institution: text("Universidad de Lima"),
                    degree: text("Ingeniera Civil"),
                    ..by_ana(ItemType::Thesis)?
                },
                "Paz, A. (2020). *El agua en Puno* [Tesis de pregrado]. Universidad de Lima.",
                "Paz, A. (2020). *El agua en Puno* (Tesis de pregrado). Universidad de Lima.",
            ),
            (
                ItemData {
                    container_title: text("Los ríos del Perú"),
                    volume: text("2"),
                    pages: text("7"),
                    publisher: text("Ariel"),
                    ..by_ana(ItemType::BookChapter)?
                },
                "Paz, A. (2020). El agua en Puno. En *Los ríos del Perú* (Vol. 2, p. 7). Ariel.",
                "Paz, A. (2020). El agua en Puno. En *Los ríos del Perú* (Vol. 2, p. 7). Ariel.",
            ),
            (
                ItemData {
                    volume: text("2"),
                    publisher: text("Ana Paz"),
                    ..by_ana(ItemType::Book)?
                },
                "Paz, A. (2020). *El agua en Puno* (Vol. 2).",
                "Paz, A. (2020). *El agua en Puno* (Vol. 2).",
            ),
            (
                ItemData {
                    issue: text("4"),
                    publisher: text("Minagri"),
                    authors: vec![Contributor::literal("Autoridad Nacional del Agua")?],
                    ..by_ana(ItemType::Report)?
                },
                "Autoridad Nacional del Agua. (2020). *El agua en Puno* (Informe n.º 4). Minagri.",
                "Autoridad Nacional del Agua. (2020). *El agua en Puno* (Informe n.º 4). Minagri.",
            ),
            (
                ItemData {
                    arxiv_id: kento_core::ArxivId::parse("1706.03762").ok(),
                    ..by_ana(ItemType::Preprint)?
                },
                "Paz, A. (2020). *El agua en Puno* (arXiv:1706.03762). arXiv. https://arxiv.org/abs/1706.03762",
                "Paz, A. (2020). *El agua en Puno*. arXiv. Recuperado de https://arxiv.org/abs/1706.03762",
            ),
            (
                ItemData {
                    publisher: text("Santillana"),
                    date: None,
                    authors: Vec::new(),
                    ..by_ana(ItemType::Book)?
                },
                "*El agua en Puno*. (s. f.). Santillana.",
                "*El agua en Puno*. (s. f.). Santillana.",
            ),
        ] {
            assert_eq!(shown(&data, Edition::Seventh), seventh);
            assert_eq!(shown(&data, Edition::Sixth), sixth);
        }
        Ok(())
    }

    #[test]
    fn long_lists_of_authors_are_cut_as_each_edition_says() -> TestResult {
        let signed_by = |count: u8| -> Result<ItemData, Box<dyn Error>> {
            let authors = (0..count).map(|n| {
                let surname = format!("A{}", char::from(b'a' + n));
                Contributor::person(Some("X"), &surname)
            });
            Ok(ItemData {
                authors: authors.collect::<Result<_, _>>()?,
                ..by_ana(ItemType::Book)?
            })
        };
        let authors = |count, edition| -> Result<String, Box<dyn Error>> {
            let shown = shown(&signed_by(count)?, edition);
            Ok(shown.split(" (2020)").next().unwrap_or_default().to_owned())
        };
        let seven = "Aa, X., Ab, X., Ac, X., Ad, X., Ae, X., Af, X., y Ag, X.";
        assert_eq!(authors(7, Edition::Sixth)?, seven);
        let eight = "Aa, X., Ab, X., Ac, X., Ad, X., Ae, X., Af, X., … Ah, X.";
        assert_eq!(authors(8, Edition::Sixth)?, eight);
        assert!(authors(20, Edition::Seventh)?.ends_with("As, X., y At, X."));
        assert!(authors(21, Edition::Seventh)?.ends_with("As, X., … Au, X."));
        Ok(())
    }

    #[test]
    fn given_names_become_initials() {
        for (given, expected) in [
            ("César Augusto", "C. A."),
            ("Jean-Paul", "J.-P."),
            ("J.-P.", "J.-P."),
            ("C.A.", "C. A."),
            ("Ángel", "Á."),
            ("A\u{301}ngel", "Á."),
            ("María de los Ángeles", "M. de los Á."),
            ("ana maría", "A. M."),
            ("Robert C.", "R. C."),
            ("«Lalo»", "L."),
        ] {
            assert_eq!(initials(given), expected, "{given}");
        }
    }

    #[test]
    fn y_becomes_e_before_an_i() {
        for (next, expected) in [
            ("Ibáñez", "e"),
            ("Hidalgo", "e"),
            ("Ísola", "e"),
            ("Ynga", "e"),
            ("Hierro", "y"),
            ("Iorio", "y"),
            ("Yupanqui", "y"),
            ("Paz", "y"),
            ("I", "y"),
        ] {
            assert_eq!(and(next), expected, "{next}");
        }
    }

    #[test]
    fn et_al_never_stands_for_only_one() {
        assert_eq!(named(&["A"]), ["A"]);
        assert_eq!(named(&["A", "Ibarra"]), ["A e Ibarra"]);
        assert_eq!(named(&["A", "B", "C"]), ["A et al.", "A, B y C"]);
        assert_eq!(
            named(&["A", "B", "C", "D"]),
            ["A et al.", "A, B, et al.", "A, B, C y D"]
        );
        let many = vec!["A"; 3000];
        assert_eq!(named(&many).len(), 5);
    }

    #[test]
    fn references_follow_the_order_of_the_manual() -> TestResult {
        let work = |people: &[(&str, &str)], year: Option<u16>, title: &str| {
            let people = people.iter();
            let people = people.map(|(given, family)| Contributor::person(Some(given), family));
            Ok::<_, Box<dyn Error>>(ItemData {
                title: text(title),
                date: year
                    .map(|year| PartialDate::new(year, None, None))
                    .transpose()?,
                authors: people.collect::<Result<_, _>>()?,
                ..ItemData::new(ItemType::Article)
            })
        };
        let expected = [
            work(&[("J.", "Brown")], Some(2020), "B")?,
            work(&[("A.", "Browning")], Some(2001), "B")?,
            work(&[("L.", "Cano")], Some(2001), "B")?,
            work(&[("L.", "Caña")], Some(2001), "B")?,
            work(&[("L.", "Capa")], Some(2001), "B")?,
            // Sin tilde, sin espacios y sin mayúsculas: «delacruz».
            work(&[("L.", "De la Cruz")], Some(2001), "B")?,
            work(&[("L.", "del Águila")], Some(2001), "B")?,
            // Quien firma solo va antes que él mismo con otros, sea del año que sea.
            work(&[("A.", "Paz")], None, "Sin fecha")?,
            work(&[("A.", "Paz")], Some(1999), "Z")?,
            work(&[("A.", "Paz")], Some(2020), "El agua")?,
            work(&[("A.", "Paz")], Some(2020), "Cultivos")?,
            work(&[("A.", "Paz"), ("B.", "Zea")], Some(1980), "A")?,
            work(&[("A. B.", "Paz")], Some(1970), "A")?,
            // Sin autor, por el título.
            work(&[], Some(1960), "Un puente")?,
            work(&[("Z.", "Quispe")], Some(1960), "A")?,
        ];
        let mut sorted = expected.to_vec();
        sorted.reverse();
        sorted.sort_by_cached_key(order);
        let shown = |works: &[ItemData]| -> Vec<String> {
            let works = works.iter();
            works.map(|data| shown(data, Edition::Seventh)).collect()
        };
        assert_eq!(shown(&sorted), shown(&expected));
        Ok(())
    }

    #[test]
    fn links_are_safe_to_follow() -> TestResult {
        let doi = Doi::parse("10.1002/(sici)1097<693::aid-asi4>3.0.co;2-o#a?b")?;
        let mut data = ItemData {
            doi: Some(doi),
            ..by_ana(ItemType::Article)?
        };
        assert_eq!(
            address(&data).as_deref(),
            Some("https://doi.org/10.1002/(sici)1097%3C693::aid-asi4%3E3.0.co;2-o%23a%3Fb")
        );
        data.doi = None;
        for (url, expected) in [
            (
                "https://ejemplo.pe/una tesis",
                Some("https://ejemplo.pe/una%20tesis"),
            ),
            (
                "https://ejemplo.pe/%C3%B1?a=1#b",
                Some("https://ejemplo.pe/%C3%B1?a=1#b"),
            ),
            ("javascript:alert(1)", None),
            ("ejemplo.pe/1", None),
        ] {
            data.repository_url = text(url);
            assert_eq!(address(&data).as_deref(), expected);
        }
        Ok(())
    }
}
