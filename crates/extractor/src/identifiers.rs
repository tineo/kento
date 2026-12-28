//! Los identificadores que aparecen al comienzo de un PDF.

use kento_core::{ArxivId, Doi, Handle, Isbn, Issn};
use lazy_regex::regex;

use crate::poppler::PdfContent;

/// Más adelante, los identificadores ya no son de la obra sino de lo que cita.
const PAGES: usize = 3;

/// Lo encontrado, lo más probable primero. Un DOI o un arXiv pueden ser de otra
/// obra: quien los use debe comprobarlos, salvo los que se sabe que son propios.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Identifiers {
    pub dois: Vec<Doi>,
    pub arxiv_ids: Vec<ArxivId>,
    /// El que la editorial guardó en la metadata del archivo.
    pub own_doi: Option<Doi>,
    /// El del sello que arXiv imprime en el margen.
    pub own_arxiv_id: Option<ArxivId>,
    pub handle: Option<Handle>,
    pub isbn: Option<Isbn>,
    pub issn: Option<Issn>,
    pub repository_url: Option<String>,
}

/// Busca primero en la metadata del archivo, donde lo pone la editorial.
pub fn find(content: &PdfContent) -> Identifiers {
    let mut text = content.info.rest.clone();
    for page in content.pages.iter().take(PAGES) {
        text.push('\n');
        text.push_str(page);
    }

    let (own_arxiv_id, mut arxiv_ids) = arxiv_ids(&text);
    let mut dois = dois(&text);
    // arXiv también da un DOI a cada artículo: es su mismo identificador.
    dois.retain(|doi| match doi.as_str().strip_prefix("10.48550/arxiv.") {
        Some(id) => {
            push_new(&mut arxiv_ids, ArxivId::parse(id).ok());
            false
        }
        None => true,
    });

    let handle = regex!(r#"(?i)(?:hdl\.handle\.net/|\bhdl:\s?|/handle/)([\d.]+/[^\s"<>?#]+)"#)
        .captures_iter(&text)
        .find_map(|found| Handle::parse(trim_punctuation(found.get(1)?.as_str())).ok());
    Identifiers {
        repository_url: repository_url(&text)
            .or_else(|| Some(format!("https://hdl.handle.net/{}", handle.as_ref()?))),
        isbn: labelled(&text, regex!(r"(?i)\bISBN(?:-1[03])?\b[^\d\n]{0,20}"), isbn),
        issn: labelled(&text, regex!(r"(?i)\bISSN\b[^\d\n]{0,20}"), |s| {
            Issn::parse(
                regex!(r"^\d{4}[-\u{2010}-\u{2013}]?\d{3}[\dXx]")
                    .find(s)?
                    .as_str(),
            )
            .ok()
        }),
        own_doi: self::dois(&content.info.rest)
            .into_iter()
            .find(|doi| dois.contains(doi)),
        own_arxiv_id,
        dois,
        arxiv_ids,
        handle,
    }
}

fn dois(text: &str) -> Vec<Doi> {
    let mut found = Vec::new();
    for matched in regex!(r#"\b10\.\d{4,9}(?:\.\d+)*/[^\s"<>«»“”]*"#).find_iter(text) {
        let raw = matched.as_str();
        let alone = Doi::parse(trim_punctuation(raw)).ok();
        let joined = continued_on_next_line(raw, &text[matched.end()..])
            .and_then(|raw| Doi::parse(trim_punctuation(&raw)).ok());
        // Un punto al final suele cerrar la frase; una barra o un guion, no.
        let candidates = if raw.ends_with('.') {
            [alone, joined]
        } else {
            [joined, alone]
        };
        for candidate in candidates {
            push_new(&mut found, candidate);
        }
    }
    found
}

/// Un DOI largo se parte al llegar al margen, tras uno de estos signos.
fn continued_on_next_line(raw: &str, rest: &str) -> Option<String> {
    let next = rest.strip_prefix('\n')?.split_whitespace().next()?;
    let continues = raw.ends_with(['/', '-', '_', '.'])
        && next.starts_with(|c: char| c.is_ascii_digit() || c.is_ascii_lowercase());
    continues.then(|| format!("{raw}{next}"))
}

/// El del sello, si lo hay, y todos los que aparecen, con ese primero.
fn arxiv_ids(text: &str) -> (Option<ArxivId>, Vec<ArxivId>) {
    let read = |id: &str| ArxivId::parse(id).ok();
    // «arXiv:1706.03762v5 [cs.CL] 6 Dec 2017» o, hasta 2007, «arXiv:hep-th/9711200v3
    // 22 Jan 1998». Nadie cita así, de modo que es el del propio artículo.
    let stamp = regex!(r"arXiv:(\S+?v\d+)\s+(?:\[[\w.-]+\]\s+)?\d{1,2} [A-Z][a-z]{2} \d{4}")
        .captures(text)
        .and_then(|stamp| read(&stamp[1]));
    let mut found: Vec<ArxivId> = stamp.iter().cloned().collect();
    let any = regex!(
        r"(?i)\barxiv(?:\.org/(?:abs|pdf|html)/|:\s?)(\d{4}\.\d{4,5}|[a-z-]+(?:\.[a-z]{2})?/\d{7})"
    );
    for captures in any.captures_iter(text) {
        push_new(&mut found, read(&captures[1]));
    }
    (stamp, found)
}

/// La dirección de la obra en un repositorio institucional.
fn repository_url(text: &str) -> Option<String> {
    regex!(r#"(?i)\bhttps?://([^\s"<>/]+)(/[^\s"<>]*)?"#)
        .captures_iter(text)
        .find(|url| {
            let host = url[1].to_lowercase();
            let path = url.get(2).map_or("", |path| path.as_str());
            let is_repository = ["repositor", "dspace", "tesis", "teses", "theses"]
                .iter()
                .any(|word| host.contains(word));
            path.contains("/handle/") || (is_repository && path.len() > 1)
        })
        .map(|url| trim_punctuation(&url[0]).to_owned())
}

/// El primer valor válido que siga a una etiqueta.
fn labelled<T>(
    text: &str,
    label: &lazy_regex::Regex,
    read: impl Fn(&str) -> Option<T>,
) -> Option<T> {
    label
        .find_iter(text)
        .find_map(|label| read(&text[label.end()..]))
}

/// Un ISBN al comienzo de `text`, aunque lo siga otro número.
fn isbn(text: &str) -> Option<Isbn> {
    let run = regex!(r"^[\dXx \u{2010}-\u{2013}-]+").find(text)?.as_str();
    [13, 10].into_iter().find_map(|length| {
        let mut digits = run.char_indices().filter(|(_, c)| c.is_alphanumeric());
        let (last, _) = digits.nth(length - 1)?;
        Isbn::parse(&run[..=last]).ok()
    })
}

/// Quita la puntuación de la frase que quedó pegada al final. Un paréntesis solo
/// sobra si no se abrió dentro, porque algunos DOI los llevan.
fn trim_punctuation(mut text: &str) -> &str {
    loop {
        let unopened = |open: char, close: char| {
            text.ends_with(close) && text.matches(open).count() < text.matches(close).count()
        };
        let dangling = text.ends_with(['.', ',', ';', ':', '*', '\'', '’', '!', '?'])
            || unopened('(', ')')
            || unopened('[', ']')
            || unopened('{', '}');
        match text.char_indices().next_back() {
            Some((last, _)) if dangling => text = &text[..last],
            _ => return text,
        }
    }
}

fn push_new<T: PartialEq>(list: &mut Vec<T>, value: Option<T>) {
    if let Some(value) = value
        && !list.contains(&value)
    {
        list.push(value);
    }
}

#[cfg(test)]
mod tests {
    use super::{Identifiers, find};
    use crate::poppler::{Info, PdfContent};

    fn find_in(pages: &[&str]) -> Identifiers {
        find(&PdfContent {
            pages: pages.iter().map(|page| (*page).to_owned()).collect(),
            ..PdfContent::default()
        })
    }

    fn dois(text: &str) -> Vec<String> {
        find_in(&[text])
            .dois
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn some_identifiers_are_known_to_be_its_own() {
        let mut content = PdfContent {
            pages: vec![
                "Véase 10.1000/ajeno\narXiv:1409.0473\narXiv:hep-th/9711200v3  22 Jan 1998".into(),
            ],
            ..PdfContent::default()
        };
        let own = |content: &PdfContent| {
            let found = find(content);
            (
                found.own_doi.map(|id| id.to_string()),
                found.own_arxiv_id.map(|id| id.to_string()),
            )
        };
        assert_eq!(own(&content), (None, Some("hep-th/9711200".into())));
        content.info.rest = "Revista, doi:10.1000/propio".into();
        assert_eq!(own(&content).0.as_deref(), Some("10.1000/propio"));
        assert_eq!(own(&PdfContent::default()), (None, None));
    }

    fn arxiv_ids(text: &str) -> Vec<String> {
        find_in(&[text])
            .arxiv_ids
            .iter()
            .map(ToString::to_string)
            .collect()
    }

    #[test]
    fn dois_lose_the_punctuation_around_them() {
        for text in [
            "DOI 10.1186/s12984-016-0129-6",
            "(https://doi.org/10.1186/s12984-016-0129-6).",
            "véase «doi:10.1186/S12984-016-0129-6», entre otros",
            "[10.1186/s12984-016-0129-6];",
        ] {
            assert_eq!(dois(text), ["10.1186/s12984-016-0129-6"], "{text}");
        }
        assert_eq!(
            dois("doi:10.1002/(SICI)1097-4571(199806)49:8.\n"),
            ["10.1002/(sici)1097-4571(199806)49:8"]
        );
        // El paréntesis que se abrió dentro es del DOI.
        assert_eq!(dois("(doi:10.1000/lancet(2020))"), ["10.1000/lancet(2020)"]);
        assert!(dois("la versión 10.1186 del 2010/11 y 110.1186/x").is_empty());
    }

    #[test]
    fn dois_split_across_lines_are_joined() {
        assert_eq!(
            dois("https://doi.org/10.1016/\nj.cell.2020.01.001 y"),
            ["10.1016/j.cell.2020.01.001"]
        );
        assert_eq!(
            dois("doi.org/10.1186/s12984-\n016-0129-6"),
            ["10.1186/s12984-016-0129-6", "10.1186/s12984-"]
        );
        // Aquí el punto cierra la frase; la otra lectura queda de reserva.
        assert_eq!(
            dois("doi:10.1000/abc.\n2020 fue"),
            ["10.1000/abc", "10.1000/abc.2020"]
        );
        assert_eq!(dois("doi:10.1000/abc.\nRecibido"), ["10.1000/abc"]);
    }

    #[test]
    fn the_publisher_metadata_goes_first() {
        let content = PdfContent {
            pages: vec!["cita 10.1000/ajeno".into()],
            info: Info {
                rest: "<prism:doi>10.1000/propio</prism:doi>".into(),
                ..Info::default()
            },
            ..PdfContent::default()
        };
        let found: Vec<_> = find(&content)
            .dois
            .iter()
            .map(ToString::to_string)
            .collect();
        assert_eq!(found, ["10.1000/propio", "10.1000/ajeno"]);
    }

    #[test]
    fn references_at_the_end_are_ignored() {
        let found = find_in(&[
            "portada",
            "resumen",
            "introducción",
            "[1] doi:10.1000/citado",
        ]);
        assert_eq!(found, Identifiers::default());
    }

    #[test]
    fn the_arxiv_stamp_goes_before_any_citation() {
        let text = "como en arXiv:1409.0473 y https://arxiv.org/abs/hep-th/9901001v2\n\
                    arXiv:1706.03762v5 [cs.CL] 6 Dec 2017";
        assert_eq!(
            arxiv_ids(text),
            ["1706.03762", "1409.0473", "hep-th/9901001"]
        );
        // El DOI que da arXiv es el mismo identificador, no uno aparte.
        let text = "https://doi.org/10.48550/arXiv.1706.03762";
        assert_eq!(
            (arxiv_ids(text), dois(text)),
            (vec!["1706.03762".into()], vec![])
        );
    }

    #[test]
    fn repository_links_give_the_handle_too() {
        let url = "https://repositorio.unmsm.edu.pe/handle/20.500.12672/1234";
        let found = find_in(&[&format!("Disponible en: {url}.")]);
        assert_eq!(found.repository_url.as_deref(), Some(url));
        assert_eq!(
            found.handle.map(|h| h.to_string()).as_deref(),
            Some("20.500.12672/1234")
        );

        // DSpace, el programa que usan casi todos, se reconoce por la ruta.
        let url = "http://ri.uaemex.mx/handle/20.500.11799/1234";
        assert_eq!(find_in(&[url]).repository_url.as_deref(), Some(url));

        let found = find_in(&["http://hdl.handle.net/20.500.12404/18000?locale=es"]);
        assert_eq!(
            found.handle.map(|h| h.to_string()).as_deref(),
            Some("20.500.12404/18000")
        );
        let found = find_in(&["hdl:10419/77"]);
        assert_eq!(
            found.repository_url.as_deref(),
            Some("https://hdl.handle.net/10419/77")
        );
        assert_eq!(
            find_in(&["https://www.unmsm.edu.pe/facultades"]),
            Identifiers::default()
        );
    }

    #[test]
    fn isbn_and_issn_need_their_label_and_a_valid_check_digit() {
        let found = find_in(&["ISBN (digital): 978-0-262-03384-8 2021\nISSN-L 0028-0836"]);
        assert_eq!(
            found.isbn.map(|i| i.to_string()).as_deref(),
            Some("9780262033848")
        );
        assert_eq!(
            found.issn.map(|i| i.to_string()).as_deref(),
            Some("0028-0836")
        );

        let found = find_in(&["ISBN 0-262-03384-4. ISSN 1111-1111, ISSN 2434561X"]);
        assert_eq!(
            found.isbn.map(|i| i.to_string()).as_deref(),
            Some("9780262033848")
        );
        assert_eq!(
            found.issn.map(|i| i.to_string()).as_deref(),
            Some("2434-561X")
        );
        assert_eq!(
            find_in(&["9780262033848 y 0028-0836"]),
            Identifiers::default()
        );
    }
}
