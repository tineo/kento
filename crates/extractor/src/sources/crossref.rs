use kento_core::{Contributor, Doi, Isbn, Issn, ItemData, ItemType, PartialDate};
use serde_json::Value;

use super::markup::{one_line, paragraphs};
use crate::names::calm_field;

/// Lee el `message` de una respuesta de `/works/{doi}`.
///
/// Todos los campos son opcionales y llegan con formas distintas según la editorial,
/// así que se lee cada uno por su cuenta: uno raro no echa a perder los demás.
pub fn read(work: &Value) -> ItemData {
    let mut data = ItemData::new(item_type(work));
    data.title = title(work);
    data.abstract_text = work["abstract"]
        .as_str()
        .map(paragraphs)
        .filter(|text| !text.is_empty());
    data.language = text(&work["language"]);
    data.date = ["issued", "published", "approved", "posted"]
        .iter()
        .find_map(|field| date(&work[field]["date-parts"][0]));
    data.container_title = text(&work["container-title"]);
    data.volume = text(&work["volume"]);
    data.issue = text(&work["issue"]);
    data.pages = text(&work["page"]).or_else(|| text(&work["article-number"]));
    data.publisher = text(&work["publisher"]);
    data.doi = text(&work["DOI"]).and_then(|doi| Doi::parse(&doi).ok());
    data.isbn = strings(&work["ISBN"]).find_map(|isbn| Isbn::parse(isbn).ok());
    data.issn = strings(&work["ISSN"]).find_map(|issn| Issn::parse(issn).ok());
    data.authors = authors(work);
    if data.item_type == ItemType::Thesis {
        data.institution = text(&work["institution"][0]["name"]);
        data.degree = text(&work["degree"]);
    }
    data
}

fn item_type(work: &Value) -> ItemType {
    match work["type"].as_str().unwrap_or_default() {
        "journal-article" => ItemType::Article,
        "posted-content" if work["subtype"] == "preprint" => ItemType::Preprint,
        "proceedings-article" => ItemType::ConferencePaper,
        "dissertation" => ItemType::Thesis,
        "book" | "monograph" | "edited-book" | "reference-book" => ItemType::Book,
        "book-chapter" | "book-section" | "book-part" | "reference-entry" => ItemType::BookChapter,
        "report" | "report-component" => ItemType::Report,
        _ => ItemType::Other,
    }
}

/// El subtítulo va aparte, pero en el PDF y en las citas van juntos.
fn title(work: &Value) -> Option<String> {
    let title = text(&work["title"])?;
    match text(&work["subtitle"]) {
        Some(subtitle) if !title.contains(&subtitle) => Some(format!("{title}: {subtitle}")),
        _ => Some(title),
    }
}

/// `[2015, 5, 27]`, `[2015]` o, cuando no la saben, `[null]`.
fn date(parts: &Value) -> Option<PartialDate> {
    let part = |i: usize| parts[i].as_u64();
    let year = u16::try_from(part(0)?).ok()?;
    let month = part(1).and_then(|month| u8::try_from(month).ok());
    let day = part(2).and_then(|day| u8::try_from(day).ok());
    // Si el mes o el día no son posibles, al menos queda el año.
    PartialDate::new(year, month, day)
        .or_else(|_| PartialDate::new(year, None, None))
        .ok()
}

/// Quienes firman.
///
/// Casi la mitad de las revistas peruanas mandan la universidad de cada autor como si fuera
/// un autor más. Se nota en que hay dos primeros: una persona y una institución.
fn authors(work: &Value) -> Vec<Contributor> {
    let is_person = |author: &Value| text(&author["family"]).is_some();
    let has_first = |person: bool| {
        list(&work["author"])
            .any(|author| author["sequence"] == "first" && is_person(author) == person)
    };
    let has_workplaces = has_first(true) && has_first(false);
    list(&work["author"])
        .filter(|author| !has_workplaces || is_person(author) || is_team(author))
        .filter_map(contributor)
        .collect()
}

/// Un colectivo que sí firma, como «The POP Trial Investigators» o «Grupo Rímac».
fn is_team(author: &Value) -> bool {
    const TEAMS: &[&str] = &[
        "collaborat",
        "colaborac",
        "consort",
        "consorc",
        "group",
        "grupo",
        "investigators",
        "investigadores",
        "team",
        "equipo",
        "network",
        "committee",
        "comité",
        "colectivo",
    ];
    let name = text(&author["name"]).unwrap_or_default().to_lowercase();
    let mentions = |start: &&str| name.split_whitespace().any(|word| word.starts_with(*start));
    TEAMS.iter().any(mentions) && !name.contains("univers")
}

/// Una persona, con el apellido ya separado, o una institución. Hay entradas vacías.
fn contributor(author: &Value) -> Option<Contributor> {
    let field = |name: &str| author[name].as_str().map(one_line);
    // A veces el apellido trae la coma que lo separaba del nombre.
    let name = |part: &str| field(part).map(|name| calm_field(name.trim_end_matches([',', ' '])));
    if let Some(family) = name("family")
        && let Ok(person) = Contributor::person(name("given").as_deref(), &family)
    {
        return Some(person);
    }
    Contributor::literal(&field("name").or_else(|| field("given"))?).ok()
}

/// Un campo de texto, o el primero si es una lista.
fn text(value: &Value) -> Option<String> {
    strings(value).map(one_line).find(|text| !text.is_empty())
}

fn strings(value: &Value) -> impl Iterator<Item = &str> {
    value
        .as_str()
        .into_iter()
        .chain(list(value).filter_map(Value::as_str))
}

fn list(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use kento_core::{Contributor, Doi, Issn, ItemData, ItemType, PartialDate};
    use serde_json::json;

    use super::read;

    /// Así llegan muchos artículos peruanos: cada autor, con su universidad como otro más.
    #[test]
    fn the_university_of_an_author_is_not_an_author() -> Result<(), Box<dyn Error>> {
        let person = |given, family, sequence| json!({"given": given, "family": family, "sequence": sequence});
        let named = |name, sequence| json!({"name": name, "sequence": sequence});
        let ana = Contributor::person(Some("Ana"), "Paz Soto")?;
        let luis = Contributor::person(Some("Luis"), "Rey")?;
        let whole = Contributor::literal;
        let una = "Universidad Nacional del Altiplano, Puno – Perú";
        for (authors, expected) in [
            (
                vec![
                    named(una, "first"),
                    person("Ana", "Paz Soto", "first"),
                    person("Luis", "Rey", "additional"),
                    named(una, "additional"),
                ],
                vec![ana.clone(), luis.clone()],
            ),
            (
                vec![
                    named("Autoridad Nacional del Agua, Lima, Perú", "first"),
                    person("Ana", "Paz Soto,", "first"),
                ],
                vec![ana.clone()],
            ),
            // Un colectivo que firma, aunque la revista lo mande igual.
            (
                vec![
                    named("The POP Trial Investigators", "first"),
                    person("Ana", "Paz Soto", "first"),
                ],
                vec![whole("The POP Trial Investigators")?, ana.clone()],
            ),
            // Con un solo primero, firman todos.
            (
                vec![
                    person("Ana", "Paz Soto", "first"),
                    named("Instituto Geofísico del Perú", "additional"),
                ],
                vec![ana.clone(), whole("Instituto Geofísico del Perú")?],
            ),
            (vec![named(una, "first")], vec![whole(una)?]),
        ] {
            let work = json!({"type": "journal-article", "author": authors});
            assert_eq!(read(&work).authors, expected);
        }
        Ok(())
    }

    #[test]
    fn a_journal_article() -> Result<(), Box<dyn Error>> {
        let work = json!({
            "type": "journal-article",
            "DOI": "10.1000/Ejemplo.1",
            "title": ["Minería informal en <i>Puno</i>"],
            "subtitle": ["impacto\n   en el agua"],
            "author": [
                {"given": "JOSÉ", "family": "QUISPE MAMANI", "sequence": "first"},
                {"sequence": "additional", "affiliation": []},
                {"name": "Colectivo Agua", "sequence": "additional"}
            ],
            "container-title": ["Revista de Ingeniería &amp; Minas"],
            "volume": "12", "issue": "3", "page": "45-58",
            "publisher": "UNA",
            "issued": {"date-parts": [[2020, 5, 27]]},
            "ISSN": ["mal", "2434-561X"],
            "language": "es",
            "abstract": "<jats:p>Resultados.</jats:p>",
            "institution": [{"name": "No es una tesis"}]
        });
        assert_eq!(
            read(&work),
            ItemData {
                title: Some("Minería informal en Puno: impacto en el agua".into()),
                abstract_text: Some("Resultados.".into()),
                language: Some("es".into()),
                date: Some(PartialDate::new(2020, Some(5), Some(27))?),
                container_title: Some("Revista de Ingeniería & Minas".into()),
                volume: Some("12".into()),
                issue: Some("3".into()),
                pages: Some("45-58".into()),
                publisher: Some("UNA".into()),
                doi: Some(Doi::parse("10.1000/ejemplo.1")?),
                issn: Some(Issn::parse("2434-561X")?),
                authors: vec![
                    Contributor::person(Some("José"), "Quispe Mamani")?,
                    Contributor::literal("Colectivo Agua")?,
                ],
                ..ItemData::new(ItemType::Article)
            }
        );
        Ok(())
    }

    #[test]
    fn a_thesis_without_a_date() {
        let work = json!({
            "type": "dissertation",
            "title": ["Una tesis"],
            "issued": {"date-parts": [[null]]},
            "approved": {"date-parts": [[2019, 13]]},
            "institution": [{"name": "Universidad X"}, {"name": "Otra"}],
            "degree": ["Doctor en Física"]
        });
        let data = read(&work);
        assert_eq!(data.item_type, ItemType::Thesis);
        assert_eq!(data.institution.as_deref(), Some("Universidad X"));
        assert_eq!(data.degree.as_deref(), Some("Doctor en Física"));
        // El mes 13 no existe: queda el año.
        assert_eq!(
            data.date.map(|date| (date.year(), date.month())),
            Some((2019, None))
        );
    }

    #[test]
    fn unexpected_shapes_do_not_spoil_the_rest() {
        let work = json!({
            "type": "algo-nuevo", "title": "Suelto", "author": null, "volume": 12,
            "issued": null, "ISSN": {}, "abstract": 5, "article-number": "e101"
        });
        let expected = ItemData {
            title: Some("Suelto".into()),
            pages: Some("e101".into()),
            ..ItemData::new(ItemType::Other)
        };
        assert_eq!(read(&work), expected);
        assert_eq!(read(&json!(null)), ItemData::new(ItemType::Other));
    }
}
