//! Cómo se muestra cada cosa.

use std::error::Error;

use kento_core::{Contributor, Field, ItemSummary, ItemType, Source, canonical_key};

/// Cuánto puede ocupar una línea.
const WIDTH: usize = 80;

/// Cuántas personas se muestran de una lista. Hay artículos con miles de autores.
const PEOPLE: usize = 10;

pub const fn label(field: Field) -> &'static str {
    match field {
        Field::ItemType => "tipo",
        Field::Title => "título",
        Field::Authors => "autores",
        Field::Advisors => "asesores",
        Field::Date => "fecha",
        Field::Abstract => "resumen",
        Field::Language => "idioma",
        Field::ContainerTitle => "revista",
        Field::Volume => "volumen",
        Field::Issue => "número",
        Field::Pages => "páginas",
        Field::Publisher => "editorial",
        Field::Institution => "institución",
        Field::Faculty => "facultad",
        Field::Degree => "grado",
        Field::RepositoryUrl => "repositorio",
        Field::Doi => "doi",
        Field::ArxivId => "arxiv",
        Field::Handle => "handle",
        Field::Isbn => "isbn",
        Field::Issn => "issn",
    }
}

pub fn fields() -> impl Iterator<Item = &'static str> {
    Field::ALL.iter().map(|field| label(*field))
}

/// El dato que se llama así, con acentos o sin ellos.
pub fn field(name: &str) -> Option<Field> {
    let name = canonical_key(name)?;
    let named = |field: &&Field| canonical_key(label(**field)).as_ref() == Some(&name);
    Field::ALL.iter().find(named).copied()
}

pub const fn item_type(item_type: ItemType) -> &'static str {
    match item_type {
        ItemType::Article => "artículo",
        ItemType::Thesis => "tesis",
        ItemType::Preprint => "preprint",
        ItemType::ConferencePaper => "ponencia",
        ItemType::Book => "libro",
        ItemType::BookChapter => "capítulo",
        ItemType::Report => "informe",
        ItemType::Other => "otro",
    }
}

/// El valor de un dato, listo para leerlo.
pub fn value(field: Field, value: &str) -> String {
    match field {
        Field::ItemType => match ItemType::parse(value) {
            Some(known) => item_type(known).to_owned(),
            None => value.to_owned(),
        },
        Field::Authors | Field::Advisors => {
            let people: Vec<&str> = value.split("; ").collect();
            let shown = people[..people.len().min(PEOPLE)].join("; ");
            match people.len().saturating_sub(PEOPLE) {
                0 => shown,
                rest => format!("{shown}… y {rest} más"),
            }
        }
        _ => value.to_owned(),
    }
}

/// Lo contrario de [`value`]: un tipo de obra se escribe con el nombre que se muestra.
pub fn written(field: Field, text: &str) -> String {
    let named = |kind: &&ItemType| canonical_key(item_type(**kind)) == canonical_key(text);
    match (field, ItemType::ALL.iter().find(named)) {
        (Field::ItemType, Some(kind)) => kind.as_str().to_owned(),
        _ => text.to_owned(),
    }
}

pub fn sources(sources: &[Source]) -> String {
    let names: Vec<&str> = sources.iter().map(|source| source.as_str()).collect();
    names.join(", ")
}

pub fn title(item: &ItemSummary) -> &str {
    item.title.as_deref().unwrap_or("(sin título)")
}

/// «Vaswani y 7 más, 2017», con lo que se sepa.
pub fn byline(item: &ItemSummary) -> String {
    let name = |person: &Contributor| match person {
        Contributor::Person { family, .. } => family.clone(),
        other => other.to_string(),
    };
    let authors = match item.authors.as_slice() {
        [] => String::new(),
        [one] => name(one),
        [one, other] => format!("{} y {}", name(one), name(other)),
        [first, rest @ ..] => format!("{} y {} más", name(first), rest.len()),
    };
    match (authors.is_empty(), item.year) {
        (true, None) => "sin autor ni fecha".to_owned(),
        (true, Some(year)) => year.to_string(),
        (false, None) => authors,
        (false, Some(year)) => format!("{authors}, {year}"),
    }
}

/// Reparte un texto en líneas, de forma que quepan tras una sangría de `indent`.
pub fn wrap(text: &str, indent: usize) -> Vec<String> {
    let width = WIDTH - indent;
    let mut lines = vec![String::new()];
    for word in text.split_whitespace() {
        let line = lines.last_mut();
        match line {
            Some(line) if line.is_empty() => line.push_str(word),
            Some(line) if line.chars().count() + 1 + word.chars().count() <= width => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.to_owned()),
        }
    }
    lines
}

pub fn shorten(text: &str, length: usize) -> String {
    match text.char_indices().nth(length) {
        Some((end, _)) => format!("{}…", text[..end].trim_end()),
        None => text.to_owned(),
    }
}

/// Un error con todas sus causas.
pub fn with_causes(error: &dyn Error) -> String {
    match error.source() {
        Some(cause) => format!("{error}: {}", with_causes(cause)),
        None => error.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use kento_core::{BlankName, Contributor, Field, ItemId, ItemSummary, ItemType, ReviewStatus};

    use super::{byline, field, label, shorten, value, wrap};

    #[test]
    fn fields_are_found_by_what_is_shown() {
        for &known in Field::ALL {
            assert_eq!(field(label(known)), Some(known));
            assert_eq!(field(&label(known).to_uppercase()), Some(known));
        }
        assert_eq!(field("titulo"), Some(Field::Title));
        assert_eq!((field("color"), field("")), (None, None));
    }

    #[test]
    fn a_byline_says_what_is_known() -> Result<(), BlankName> {
        let ana = Contributor::person(Some("Ana"), "Paz")?;
        let who = Contributor::literal("OMS")?;
        for (authors, year, expected) in [
            (vec![], None, "sin autor ni fecha"),
            (vec![], Some(2021), "2021"),
            (vec![ana.clone()], None, "Paz"),
            (
                vec![ana.clone(), who.clone()],
                Some(2021),
                "Paz y OMS, 2021",
            ),
            (vec![who, ana.clone(), ana], Some(2021), "OMS y 2 más, 2021"),
        ] {
            let item = ItemSummary {
                id: ItemId(1),
                item_type: ItemType::Article,
                review_status: ReviewStatus::Draft,
                title: None,
                year,
                authors,
            };
            assert_eq!(byline(&item), expected);
        }
        Ok(())
    }

    #[test]
    fn long_lists_and_texts_are_cut() {
        let people: Vec<String> = (1..=13).map(|n| format!("P{n}")).collect();
        assert!(value(Field::Authors, &people.join("; ")).ends_with("P9; P10… y 3 más"));
        assert_eq!(value(Field::Authors, "Paz, Ana; OMS"), "Paz, Ana; OMS");
        assert_eq!(value(Field::ItemType, "thesis"), "tesis");
        // Un resumen hay que leerlo entero para darlo por bueno.
        let abstract_text = "palabra ".repeat(300);
        assert_eq!(value(Field::Abstract, &abstract_text), abstract_text);
        assert_eq!(
            (shorten("añadir más", 6), shorten("añadir", 6)),
            ("añadir…".into(), "añadir".into())
        );
    }

    #[test]
    fn text_is_wrapped_between_words() {
        assert_eq!(
            wrap("uno dos  tres\ncuatro", 70),
            ["uno dos", "tres", "cuatro"]
        );
        assert_eq!(wrap("", 0), [""]);
        // Una dirección larga no se parte: así se puede copiar.
        assert_eq!(wrap(&"x".repeat(200), 10).len(), 1);
    }
}
