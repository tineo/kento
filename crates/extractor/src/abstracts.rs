//! El resumen de la obra: el bloque entre su encabezado y la sección siguiente.

use lazy_regex::{regex, regex_captures, regex_is_match};

use crate::text::{join_lines, squash};

/// Un bloque más corto es una entrada del índice; uno más largo, medio artículo.
const LENGTH: std::ops::RangeInclusive<usize> = 80..=8_000;

/// «Summary» también encabeza el final de muchos artículos.
const PAGES_WITH_SUMMARY: usize = 2;

#[derive(Debug, PartialEq, Eq)]
pub struct Abstract {
    pub language: &'static str,
    pub text: String,
}

/// El resumen en el idioma de la obra o, si no lo hay, el primero que aparezca.
pub fn find(pages: &[String], language: Option<&str>) -> Option<Abstract> {
    let mut found = find_all(pages);
    let own = found
        .iter()
        .position(|block| Some(block.language) == language);
    (!found.is_empty()).then(|| found.swap_remove(own.unwrap_or(0)))
}

fn find_all(pages: &[String]) -> Vec<Abstract> {
    // Una página nueva separa como una línea en blanco.
    let lines: Vec<(usize, &str)> = pages
        .iter()
        .enumerate()
        .flat_map(|(page, text)| {
            text.lines()
                .chain([""])
                .map(move |line| (page, line.trim()))
        })
        .collect();
    let mut found = Vec::new();
    for (i, (page, line)) in lines.iter().enumerate() {
        let Some((language, inline)) = heading(line, *page) else {
            continue;
        };
        let rest = lines[i + 1..].iter().map(|(_, line)| *line);
        if let Some(text) = block(inline, rest) {
            found.push(Abstract { language, text });
        }
    }
    found
}

/// Si la línea encabeza un resumen, su idioma y el texto que la siga en ella.
fn heading(line: &str, page: usize) -> Option<(&'static str, &str)> {
    let language = |word: &str| match word {
        "abstract" => Some("en"),
        "summary" if page < PAGES_WITH_SUMMARY => Some("en"),
        "resumen" | "resumenejecutivo" => Some("es"),
        "resumo" => Some("pt"),
        _ => None,
    };
    if let Some(language) = language(&squash(without_number(line))) {
        return Some((language, ""));
    }
    // «Abstract—We present...», «Resumen / El trabajo...», «Abstract We present...»
    let (_, word, text) = regex_captures!(
        r"(?i)^(abstract|summary|resumen|resumo)(?-i)(?:\s*[:.—–/|-]+\s*|\s+)(\p{Lu}.{20,})$",
        line
    )?;
    Some((language(&word.to_lowercase())?, text))
}

fn block<'a>(inline: &'a str, following: impl Iterator<Item = &'a str>) -> Option<String> {
    let mut paragraphs: Vec<Vec<&str>> = vec![vec![inline]];
    let mut length = 0;
    let mut has_end = false;
    for line in following {
        if line.is_empty() {
            paragraphs.push(Vec::new());
            continue;
        }
        if is_index_entry(line) {
            return None;
        }
        if starts_another_section(line) {
            has_end = true;
            break;
        }
        if regex_is_match!(r"^(?:\d+|[ivxlc]+|[IVXLC]+)$", line) {
            continue; // Número de página.
        }
        // Las palabras clave pueden ir seguidas, en el mismo párrafo.
        let keywords =
            regex!(r"(?i)\b(?:palabras?\s+clave|key\s?words?|palavras-chave)\s*[:—–.-]").find(line);
        let line = keywords.map_or(line, |found| &line[..found.start()]);
        length += line.len();
        if let Some(paragraph) = paragraphs.last_mut() {
            paragraph.push(line);
        }
        if keywords.is_some() {
            has_end = true;
            break;
        }
        if length > *LENGTH.end() {
            break;
        }
    }

    // Fechas de recepción y aceptación, que algunas revistas ponen en medio.
    paragraphs.retain(|lines| {
        !lines.is_empty()
            && !regex_is_match!(r"(?i)^(?:article (?:history|info)|received|accepted|available online|recibido|aceptado|recebido|aceito)\b", lines[0])
    });
    let mut text = join_paragraphs(paragraphs.into_iter().map(join_lines));
    if !has_end {
        // Sin un final claro, lo único seguro es el primer párrafo.
        text.truncate(text.find("\n\n").unwrap_or(text.len()));
    }
    // El número de la sección siguiente, cuando va en su propia línea.
    let text = regex!(r"\s+(?:\d+|[IVX]+)\.$")
        .replace(&text, "")
        .trim()
        .to_owned();
    LENGTH.contains(&text.chars().count()).then_some(text)
}

/// Con el interlineado de una tesis, cada línea llega como un párrafo. Solo es un
/// párrafo nuevo si el anterior terminó.
fn join_paragraphs(paragraphs: impl Iterator<Item = String>) -> String {
    let mut text = String::new();
    for paragraph in paragraphs.filter(|paragraph| !paragraph.is_empty()) {
        if text.is_empty() {
            text = paragraph;
        } else if text.ends_with(['.', ':', '?', '!', '"', '”', '»']) {
            text.push_str("\n\n");
            text.push_str(&paragraph);
        } else {
            text = join_lines([text.as_str(), &paragraph]);
        }
    }
    text
}

fn starts_another_section(line: &str) -> bool {
    let section = squash(without_number(line));
    let is_heading = matches!(
        section.as_str(),
        "introduccion"
            | "introduction"
            | "introducao"
            | "abstract"
            | "resumen"
            | "resumo"
            | "summary"
            | "indice"
            | "indicegeneral"
            | "contenido"
            | "tabladecontenido"
            | "contents"
            | "tableofcontents"
            | "sumario"
            | "listadefiguras"
            | "listadetablas"
            | "listoffigures"
            | "listoftables"
            | "agradecimientos"
            | "agradecimiento"
            | "acknowledgements"
            | "acknowledgments"
            | "agradecimentos"
            | "dedicatoria"
    );
    let starts_with = [
        "palabrasclave",
        "palabraclave",
        "keyword",
        "palavraschave",
        "indexterms",
        "descriptores",
        "descritores",
        "categoriesandsubject",
        "ccsconcepts",
        "acmreference",
        "generalterms",
        "jelclas",
        "clasificacionjel",
        "mathematicssubject",
        "capitulo",
        "chapter",
    ];
    is_heading
        || starts_with.iter().any(|start| section.starts_with(start))
        || regex_is_match!(
            r"(?i)^(?:©|&|\(c\)|copyright\b).{0,12}(?:19|20)\d\d\b|\ball rights reserved\b|\btodos los derechos reservados\b",
            line
        )
}

/// «RESUMEN ............ xii»
fn is_index_entry(line: &str) -> bool {
    regex_is_match!(r"(?:\.\s?){5,}|…{2,}", line)
}

/// Quita la numeración de un encabezado: «1. », «I. », «2.1 ».
fn without_number(line: &str) -> &str {
    regex!(r"^(?:\d+(?:\.\d+)*|[IVX]+)[.)]?\s+")
        .find(line)
        .map_or(line, |number| &line[number.end()..])
}

#[cfg(test)]
mod tests {
    use super::{Abstract, find};

    const ES: &str = "El presente trabajo estudia el impacto de la minería informal en la calidad\n\
                      del agua de los ríos de Puno, y propone medidas para las comunidades.";
    const EN: &str = "This work studies the impact of informal mining on the quality of the water\n\
                      in the rivers of Puno, and proposes measures for the communities.";

    fn text_of(page: &str) -> Option<String> {
        find(&[page.to_owned()], None).map(|found| found.text)
    }

    fn one_line(text: &str) -> String {
        text.replace('\n', " ")
    }

    #[test]
    fn stops_at_the_next_section_whatever_it_is_called() {
        for end in [
            "Palabras clave: minería, agua",
            "PALABRAS CLAVES\nminería",
            "Keywords JavaScript, just-in-time compilation",
            "K E Y W O R D S",
            "1. Introducción",
            "I. INTRODUCCIÓN",
            "1.\n\nINTRODUCTION",
            "Abstract",
            "CAPÍTULO I: EL PROBLEMA",
            "Categories and Subject Descriptors D.3.4",
            "© 2015 Elsevier B.V. All rights reserved.",
            "& 2015 Elsevier B.V.",
        ] {
            let page = format!("Portada\n\nRESUMEN\n\n{ES}\n\n{end}\n\notra cosa que no va");
            assert_eq!(text_of(&page), Some(one_line(ES)), "{end}");
        }
        let page = format!("Resumen\n{ES} Palabras clave: minería, agua\nmás palabras");
        assert_eq!(text_of(&page), Some(one_line(ES)));
    }

    #[test]
    fn the_heading_takes_many_forms() {
        for heading in [
            "Abstract\n",
            "ABSTRACT\n\n",
            "a b s t r a c t\n\n",
            "Abstract—",
            "Abstract. ",
            "Abstract / ",
            "ABSTRACT: ",
            "Abstract ",
            "1. Abstract\n",
        ] {
            let page = format!("{heading}{EN}\n\nKeywords: x");
            assert_eq!(text_of(&page), Some(one_line(EN)), "{heading:?}");
        }
        for not_a_heading in [
            "Abstract art and mining",
            "Resumen de la normativa vigente",
            "Abstracts",
        ] {
            assert_eq!(
                text_of(&format!("{not_a_heading}\n{ES}\nKeywords: x")),
                None
            );
        }
    }

    #[test]
    fn the_language_of_the_work_decides() {
        let pages = [
            format!("ABSTRACT\n{EN}\nKeywords: x"),
            format!("RESUMEN\n{ES}\nPalabras clave: x"),
        ];
        let language = |wanted| find(&pages, wanted).map(|found| found.language);
        assert_eq!(language(Some("es")), Some("es"));
        assert_eq!(language(Some("en")), Some("en"));
        assert_eq!(language(Some("pt")), Some("en"));
        assert_eq!(language(None), Some("en"));
    }

    #[test]
    fn the_table_of_contents_is_not_the_abstract() {
        let index = "ÍNDICE\nRESUMEN\nABSTRACT\nINTRODUCCIÓN\n\nRESUMEN ........ xii\n\
                     RESUMEN\nAntecedentes del problema de la minería informal . . . . . . . . 4\n\
                     Bases teóricas del estudio de la calidad del agua ........ 9";
        assert_eq!(find(&[index.to_owned()], None), None);
        let pages = [
            index.to_owned(),
            format!("xii\nRESUMEN\n\n{ES}\n\nABSTRACT"),
        ];
        assert_eq!(
            find(&pages, None).map(|found| found.text),
            Some(one_line(ES))
        );
    }

    #[test]
    fn dates_and_page_numbers_in_between_are_dropped() {
        let page = format!(
            "a b s t r a c t\n\nArticle history:\nReceived 12 December 2014\nAccepted 13 January 2015\n\n\
             {EN}\n\nKeywords:"
        );
        assert_eq!(text_of(&page), Some(one_line(EN)));
        let (before, after) = ES.split_once('\n').unwrap_or_default();
        let pages = [
            format!("RESUMEN\n{before}\nxii"),
            format!("{after}\nPalabras clave:"),
        ];
        assert_eq!(
            find(&pages, None).map(|found| found.text),
            Some(one_line(ES))
        );
    }

    #[test]
    fn double_spaced_lines_are_one_paragraph() {
        let spaced = ES.replace('\n', "\n\n");
        let page =
            format!("RESUMEN\n\n{spaced}\n\nSe concluye que urge actuar.\n\nPalabras clave: x");
        let expected = format!("{}\n\nSe concluye que urge actuar.", one_line(ES));
        assert_eq!(text_of(&page), Some(expected));
    }

    #[test]
    fn without_a_clear_end_only_the_first_paragraph_is_kept() {
        let page = format!("Abstract\n{EN}\n\nMining has a long history in the region.");
        assert_eq!(text_of(&page), Some(one_line(EN)));
    }

    #[test]
    fn a_final_summary_is_not_an_abstract() {
        let pages = [
            "Title".to_owned(),
            "Body".to_owned(),
            format!("6. Summary\n{EN}\nReferences"),
        ];
        assert_eq!(find(&pages, None), None);
        let pages = [format!("Summary\n{EN}\nKeywords: x")];
        let expected = Abstract {
            language: "en",
            text: one_line(EN),
        };
        assert_eq!(find(&pages, None), Some(expected));
    }
}
