use kento_core::{ArxivId, Contributor, Doi, ItemData, ItemType, PartialDate};
use roxmltree::{Document, Node};

use super::{SourceError, markup::one_line};

const ATOM: &str = "http://www.w3.org/2005/Atom";
const ARXIV: &str = "http://arxiv.org/schemas/atom";

/// Lee la respuesta Atom de `/api/query`. Si el artículo no existe, llega sin entradas.
pub fn read(feed: &str) -> Result<Option<ItemData>, SourceError> {
    let document = Document::parse(feed).map_err(|_| SourceError::Unreadable)?;
    let Some(entry) = child(document.root_element(), ATOM, "entry") else {
        return Ok(None);
    };
    let text = |namespace, name| {
        let text = one_line(child(entry, namespace, name)?.text()?);
        (!text.is_empty()).then_some(text)
    };
    // Los errores también llegan como una entrada, con otro tipo de `id`.
    let id = text(ATOM, "id").and_then(|id| ArxivId::parse(&id).ok());
    let id = id.ok_or(SourceError::Unreadable)?;

    let mut data = ItemData::new(ItemType::Preprint);
    data.arxiv_id = Some(id);
    data.title = text(ATOM, "title");
    data.abstract_text = text(ATOM, "summary");
    data.date = text(ATOM, "published").and_then(|date| first_version(&date));
    // El de la versión publicada, si el autor lo añadió después.
    data.doi = text(ARXIV, "doi").and_then(|doi| Doi::parse(&doi).ok());
    data.authors = entry
        .children()
        .filter(|node| node.has_tag_name((ATOM, "author")))
        .filter_map(|author| {
            Contributor::literal(&one_line(child(author, ATOM, "name")?.text()?)).ok()
        })
        .collect();
    Ok(Some(data))
}

fn child<'a, 'input>(
    node: Node<'a, 'input>,
    namespace: &str,
    name: &str,
) -> Option<Node<'a, 'input>> {
    node.children()
        .find(|child| child.has_tag_name((namespace, name)))
}

/// `2017-06-12T17:57:34Z`
fn first_version(date: &str) -> Option<PartialDate> {
    let mut parts = date.get(..10)?.split('-');
    let year = parts.next()?.parse().ok()?;
    let month = parts.next()?.parse().ok()?;
    let day = parts.next()?.parse().ok()?;
    PartialDate::new(year, Some(month), Some(day)).ok()
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use kento_core::{ArxivId, Contributor, Doi, ItemData, ItemType, PartialDate};

    use super::read;

    fn feed(entry: &str) -> String {
        format!(
            r#"<?xml version='1.0' encoding='UTF-8'?>
               <feed xmlns:arxiv="http://arxiv.org/schemas/atom" xmlns="http://www.w3.org/2005/Atom">
                 <id>https://arxiv.org/api/x</id><title>arXiv Query: id_list=1706.03762</title>{entry}
               </feed>"#
        )
    }

    #[test]
    fn a_preprint() -> Result<(), Box<dyn Error>> {
        let entry = "<entry>
            <id>http://arxiv.org/abs/1706.03762v7</id>
            <title>Attention Is All\n  You Need</title>
            <updated>2023-08-02T00:41:18Z</updated>
            <summary>  The dominant sequence transduction models &amp; more.\n</summary>
            <published>2017-06-12T17:57:34Z</published>
            <arxiv:doi>10.1000/Publicado</arxiv:doi>
            <author><name>Ashish Vaswani</name></author>
            <author><name>Noam Shazeer</name></author>
          </entry>";
        let expected = ItemData {
            title: Some("Attention Is All You Need".into()),
            abstract_text: Some("The dominant sequence transduction models & more.".into()),
            date: Some(PartialDate::new(2017, Some(6), Some(12))?),
            doi: Some(Doi::parse("10.1000/publicado")?),
            arxiv_id: Some(ArxivId::parse("1706.03762")?),
            authors: vec![
                Contributor::literal("Ashish Vaswani")?,
                Contributor::literal("Noam Shazeer")?,
            ],
            ..ItemData::new(ItemType::Preprint)
        };
        assert_eq!(read(&feed(entry))?, Some(expected));
        Ok(())
    }

    #[test]
    fn an_unknown_id_and_an_error() -> Result<(), Box<dyn Error>> {
        assert_eq!(read(&feed(""))?, None);
        let error = "<entry><id>https://arxiv.org/api/errors#incorrect_id_format_for_abc</id>
                     <title>Error</title><summary>incorrect id format for abc</summary></entry>";
        assert!(read(&feed(error)).is_err());
        assert!(read("<html>mantenimiento").is_err());
        Ok(())
    }
}
