use super::{ItemData, ItemType, text_enum};

text_enum!(
    /// De dónde sale una propuesta de metadata.
    Source {
        Crossref = "crossref",
        OpenAlex = "openalex",
        Arxiv = "arxiv",
        Pdf = "pdf",
    }
);

/// Lo que una fuente dice de una obra.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Proposal {
    pub source: Source,
    pub data: ItemData,
}

impl Proposal {
    /// Junta las propuestas en un borrador. Manda la primera, y las siguientes
    /// solo completan lo que falte.
    pub fn merge(proposals: &[Self]) -> ItemData {
        let mut proposals = proposals.iter().map(|proposal| &proposal.data);
        let mut draft = proposals
            .next()
            .cloned()
            .unwrap_or_else(|| ItemData::new(ItemType::Other));
        for data in proposals {
            draft.fill_gaps(data);
        }
        draft
    }

    /// Reúne dos listas, la más fiable primero. De una fuente que esté en las dos, vale lo
    /// que dice la primera.
    pub fn combine(mut first: Vec<Self>, second: Vec<Self>) -> Vec<Self> {
        for proposal in second {
            if first.iter().all(|known| known.source != proposal.source) {
                first.push(proposal);
            }
        }
        first.sort_by_key(|proposal| proposal.source);
        first
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::{Proposal, Source};
    use crate::domain::{
        ArxivId, Contributor, Doi, Handle, Isbn, Issn, ItemData, ItemType, PartialDate,
    };

    /// Todos los campos con valor. `n` los hace distintos entre sí.
    fn complete(item_type: ItemType, n: u8) -> Result<ItemData, Box<dyn Error>> {
        let text = |field: &str| Some(format!("{field} {n}"));
        Ok(ItemData {
            item_type,
            title: text("título"),
            abstract_text: text("resumen"),
            language: text("idioma"),
            date: Some(PartialDate::new(2020, Some(n), None)?),
            container_title: text("revista"),
            volume: text("volumen"),
            issue: text("número"),
            pages: text("páginas"),
            publisher: text("editorial"),
            doi: Some(Doi::parse(&format!("10.1/{n}"))?),
            arxiv_id: Some(ArxivId::parse(&format!("1706.0376{n}"))?),
            handle: Some(Handle::parse(&format!("1/{n}"))?),
            isbn: Some(Isbn::parse("9780262033848")?),
            issn: Some(Issn::parse("0028-0836")?),
            institution: text("institución"),
            faculty: text("facultad"),
            degree: text("grado"),
            repository_url: text("url"),
            authors: vec![Contributor::person(Some("Ana"), &format!("Paz {n}"))?],
            advisors: vec![Contributor::literal(&format!("Asesor {n}"))?],
        })
    }

    #[test]
    fn json_keeps_every_field() -> Result<(), Box<dyn Error>> {
        for data in [
            complete(ItemType::Thesis, 1)?,
            ItemData::new(ItemType::Other),
        ] {
            let json = serde_json::to_string(&data)?;
            assert_eq!(serde_json::from_str::<ItemData>(&json)?, data, "{json}");
        }
        Ok(())
    }

    #[test]
    fn json_cannot_smuggle_invalid_values() {
        for (field, value) in [
            ("doi", r#""no es un doi""#),
            ("date", "[2020, 13, null]"),
            ("authors", r#"[{"literal": " "}]"#),
            ("item_type", r#""blog""#),
        ] {
            let json = format!(r#"{{"item_type": "article", "{field}": {value}}}"#);
            assert!(serde_json::from_str::<ItemData>(&json).is_err(), "{json}");
        }
    }

    #[test]
    fn the_first_proposal_wins_and_the_rest_fill_its_gaps() -> Result<(), Box<dyn Error>> {
        let (first, second) = (
            complete(ItemType::Article, 1)?,
            complete(ItemType::Other, 2)?,
        );
        let merge = |data: [&ItemData; 2]| {
            Proposal::merge(&data.map(|data| Proposal {
                source: Source::Pdf,
                data: data.clone(),
            }))
        };
        assert_eq!(merge([&first, &second]), first);

        // A la vacía le falta todo, así que recibe todos los campos de la otra.
        let empty = ItemData::new(ItemType::Article);
        let filled = ItemData {
            item_type: ItemType::Article,
            ..second.clone()
        };
        assert_eq!(merge([&empty, &second]), filled);
        assert_eq!(Proposal::merge(&[]), ItemData::new(ItemType::Other));
        Ok(())
    }
}
