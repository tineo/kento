use kento_core::{Contributor, Doi, Issn, ItemData, ItemType, PartialDate};
use serde_json::Value;

use super::markup::one_line;
use crate::names::calm_field;

/// Lee una obra de `/works/{id}`.
pub fn read(work: &Value) -> ItemData {
    let place = &work["primary_location"];
    let source = &place["source"];
    let mut data = ItemData::new(item_type(work));
    data.title = text(&work["title"]);
    data.abstract_text = abstract_text(&work["abstract_inverted_index"]);
    data.language = text(&work["language"]);
    data.date = date(work);
    data.volume = text(&work["biblio"]["volume"]);
    data.issue = text(&work["biblio"]["issue"]);
    data.pages = pages(&work["biblio"]);
    data.doi = text(&work["doi"]).and_then(|doi| Doi::parse(&doi).ok());
    data.authors = work["authorships"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(contributor)
        .collect();
    // Un repositorio no es una revista: es donde está depositada la obra.
    if source["type"] == "repository" {
        if data.item_type == ItemType::Thesis {
            data.institution = text(&source["host_organization_name"]);
            data.repository_url = text(&place["landing_page_url"]);
        }
    } else {
        data.container_title = text(&source["display_name"]);
        data.publisher = text(&source["host_organization_name"]);
        data.issn = text(&source["issn_l"]).and_then(|issn| Issn::parse(&issn).ok());
    }
    data
}

fn item_type(work: &Value) -> ItemType {
    match work["type"].as_str().unwrap_or_default() {
        "article" if work["primary_location"]["source"]["type"] == "conference" => {
            ItemType::ConferencePaper
        }
        "article" | "review" | "letter" | "editorial" => ItemType::Article,
        "preprint" => ItemType::Preprint,
        "dissertation" => ItemType::Thesis,
        "book" => ItemType::Book,
        "book-chapter" | "reference-entry" => ItemType::BookChapter,
        "report" => ItemType::Report,
        _ => ItemType::Other,
    }
}

/// OpenAlex guarda de cada palabra las posiciones que ocupa en el texto.
fn abstract_text(index: &Value) -> Option<String> {
    let mut words: Vec<(u64, &str)> = index
        .as_object()?
        .iter()
        .flat_map(|(word, positions)| {
            let positions = positions.as_array().into_iter().flatten();
            positions.filter_map(move |position| Some((position.as_u64()?, word.as_str())))
        })
        .collect();
    words.sort_unstable();
    let words: Vec<&str> = words.into_iter().map(|(_, word)| word).collect();
    let text = one_line(&words.join(" "));
    (!text.is_empty()).then_some(text)
}

/// Cuando solo conoce el año, OpenAlex pone el 1 de enero.
fn date(work: &Value) -> Option<PartialDate> {
    let date = work["publication_date"].as_str().unwrap_or_default();
    let mut parts = date.splitn(3, '-').map(str::parse::<u16>);
    if let (Some(Ok(year)), Some(Ok(month)), Some(Ok(day))) =
        (parts.next(), parts.next(), parts.next())
        && (month, day) != (1, 1)
        && let (Ok(month), Ok(day)) = (u8::try_from(month), u8::try_from(day))
        && let Ok(date) = PartialDate::new(year, Some(month), Some(day))
    {
        return Some(date);
    }
    let year = u16::try_from(work["publication_year"].as_u64()?).ok()?;
    PartialDate::new(year, None, None).ok()
}

fn pages(biblio: &Value) -> Option<String> {
    let first = text(&biblio["first_page"])?;
    Some(match text(&biblio["last_page"]) {
        Some(last) if last != first => format!("{first}-{last}"),
        _ => first,
    })
}

/// El nombre tal como firmó. Si es «Apellido, Nombre», viene ya separado.
fn contributor(authorship: &Value) -> Option<Contributor> {
    let name = text(&authorship["raw_author_name"])
        .or_else(|| text(&authorship["author"]["display_name"]))?;
    // «Pereira, David; id_orcid 0000-0002-6492-6035», «Anonymous,»
    let name = name.split(';').next()?.trim_matches([',', ' ']);
    let mut parts = name.split(',').map(str::trim);
    if let (Some(family), Some(given)) = (parts.next(), parts.next())
        // «Zarauza, José, -1948»: hay catálogos que añaden las fechas.
        && !given.contains(|c: char| c.is_ascii_digit())
        && !given.is_empty()
    {
        return Contributor::person(Some(&calm_field(given)), &calm_field(family)).ok();
    }
    Contributor::literal(name).ok()
}

fn text(value: &Value) -> Option<String> {
    let text = one_line(value.as_str()?);
    (!text.is_empty()).then_some(text)
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use kento_core::{Contributor, Doi, Issn, ItemData, ItemType, PartialDate};
    use serde_json::json;

    use super::read;

    #[test]
    fn an_article() -> Result<(), Box<dyn Error>> {
        let work = json!({
            "doi": "https://doi.org/10.1000/ejemplo.1",
            "title": "Minería informal en <i>Puno</i>",
            "type": "article",
            "publication_year": 2020,
            "publication_date": "2020-05-27",
            "language": "es",
            "authorships": [
                {"raw_author_name": "QUISPE MAMANI, José", "author": {"display_name": "José Quispe"}},
                {"raw_author_name": null, "author": {"display_name": "Ana Paz"}},
                {"raw_author_name": "Zarauza, José, -1948", "author": {}},
                {"raw_author_name": "Pereira, David; id_orcid 0000-0002-6492-6035", "author": {}},
                {"raw_author_name": ", Rosa Núñez", "author": {}}
            ],
            "primary_location": {
                "landing_page_url": "https://doi.org/10.1000/ejemplo.1",
                "source": {"display_name": "Revista de Ingeniería", "issn_l": "2434-561X",
                           "type": "journal", "host_organization_name": "UNA"}
            },
            "biblio": {"volume": "12", "issue": "3", "first_page": "45", "last_page": "58"},
            "abstract_inverted_index": {"el": [1, 3], "Estudia": [0], "agua": [2], "lago.": [4]}
        });
        assert_eq!(
            read(&work),
            ItemData {
                title: Some("Minería informal en Puno".into()),
                abstract_text: Some("Estudia el agua el lago.".into()),
                language: Some("es".into()),
                date: Some(PartialDate::new(2020, Some(5), Some(27))?),
                container_title: Some("Revista de Ingeniería".into()),
                volume: Some("12".into()),
                issue: Some("3".into()),
                pages: Some("45-58".into()),
                publisher: Some("UNA".into()),
                doi: Some(Doi::parse("10.1000/ejemplo.1")?),
                issn: Some(Issn::parse("2434-561X")?),
                authors: vec![
                    Contributor::person(Some("José"), "Quispe Mamani")?,
                    Contributor::literal("Ana Paz")?,
                    Contributor::person(Some("José"), "Zarauza")?,
                    Contributor::person(Some("David"), "Pereira")?,
                    Contributor::literal("Rosa Núñez")?,
                ],
                ..ItemData::new(ItemType::Article)
            }
        );
        Ok(())
    }

    #[test]
    fn a_thesis_in_a_repository() {
        let work = json!({
            "doi": null, "title": "Una tesis", "type": "dissertation",
            "publication_year": 2026, "publication_date": "2026-01-01", "language": null,
            "authorships": [],
            "primary_location": {
                "landing_page_url": "https://hdl.handle.net/10316/122879",
                "source": {"display_name": "Estudo Geral", "type": "repository",
                           "host_organization_name": "University of Coimbra"}
            },
            "biblio": {"volume": null, "first_page": "7", "last_page": "7"},
            "abstract_inverted_index": null
        });
        let data = read(&work);
        assert_eq!(data.institution.as_deref(), Some("University of Coimbra"));
        assert_eq!(
            data.repository_url.as_deref(),
            Some("https://hdl.handle.net/10316/122879")
        );
        assert_eq!((data.container_title, data.publisher), (None, None));
        assert_eq!(data.pages.as_deref(), Some("7"));
        assert_eq!(
            data.date.map(|date| (date.year(), date.month())),
            Some((2026, None))
        );
    }

    #[test]
    fn missing_everything() {
        assert_eq!(
            read(&json!({"title": null})),
            ItemData::new(ItemType::Other)
        );
    }
}
