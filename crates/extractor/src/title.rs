//! El título, por el tamaño de la letra en la primera página.

use lazy_regex::regex_is_match;

use crate::{
    poppler::{Line, PdfContent},
    text::{join_lines, squash},
};

/// Un título más largo es ya otra cosa, como un párrafo.
const MAX_LENGTH: usize = 300;

/// Busca el título. `is_other` dice qué líneas de la portada son otra cosa, como el
/// nombre de la universidad.
pub fn find(content: &PdfContent, is_other: impl Fn(&str) -> bool) -> Option<String> {
    // El título guardado en el archivo solo vale si se lee en la primera página:
    // muchas veces es «Microsoft Word - tesis_final2.docx».
    let front = squash(content.front());
    let embedded = content.info.title.as_ref().filter(|title| {
        let key = squash(title);
        title.split_whitespace().count() >= 3 && front.contains(&key)
    });
    if let Some(title) = embedded {
        return Some(title.clone());
    }

    let mut blocks = blocks(&content.front_lines, is_other);
    blocks.retain(|block| {
        block.text.split_whitespace().count() >= 3 && block.text.chars().count() <= MAX_LENGTH
    });
    let largest = blocks.iter().map(|block| block.height).fold(0.0, f32::max);
    // El nombre de la revista puede ir en letra un poco mayor que el título. Entre
    // tamaños parecidos gana el texto más largo.
    blocks.retain(|block| block.height >= 0.9 * largest);
    let title = blocks
        .into_iter()
        .max_by_key(|block| block.text.chars().count())?;
    Some(title.text)
}

struct Block {
    text: String,
    height: f32,
}

/// Junta las líneas seguidas que llevan la misma letra.
fn blocks(lines: &[Line], is_other: impl Fn(&str) -> bool) -> Vec<Block> {
    let mut groups: Vec<Vec<&Line>> = Vec::new();
    let mut previous: Option<&Line> = None;
    for line in lines {
        if is_other(&line.text) || is_contact(&line.text) {
            previous = None;
            continue;
        }
        let follows = previous.is_some_and(|previous| {
            let gap = line.top - previous.top;
            let same_size = (line.height - previous.height).abs() <= 0.08 * previous.height;
            same_size && gap > 0.0 && gap < 2.2 * previous.height
        });
        match groups.last_mut() {
            Some(group) if follows => group.push(line),
            _ => groups.push(vec![line]),
        }
        previous = Some(line);
    }
    let blocks = groups.into_iter().filter_map(|group| {
        Some(Block {
            height: group.first()?.height,
            text: join_lines(group.iter().map(|line| line.text.as_str())),
        })
    });
    blocks.collect()
}

fn is_contact(line: &str) -> bool {
    regex_is_match!(r"(?i)@|\bwww\.|https?://|\bdoi\b|\barxiv\b|\bissn\b", line)
}

#[cfg(test)]
mod tests {
    use super::find;
    use crate::poppler::{Info, Line, PdfContent};

    fn page(lines: &[(&str, f32, f32)]) -> PdfContent {
        PdfContent {
            pages: vec![
                lines
                    .iter()
                    .map(|(text, ..)| *text)
                    .collect::<Vec<_>>()
                    .join("\n"),
            ],
            front_lines: lines
                .iter()
                .map(|&(text, top, height)| Line {
                    text: text.into(),
                    top,
                    height,
                })
                .collect(),
            info: Info::default(),
        }
    }

    #[test]
    fn the_largest_text_wins_even_against_a_slightly_larger_journal_name() {
        let content = page(&[
            ("Solar Energy Materials & Solar Cells", 87.0, 13.9),
            (
                "journal homepage: www.elsevier.com/locate/solmat",
                116.0,
                9.1,
            ),
            (
                "Performance evaluation of a solar cell structure",
                165.0,
                13.4,
            ),
            (
                "with the integration of AlGaAs tunnel junction",
                182.0,
                13.4,
            ),
            ("Yunus Özen, Nihan Akın, Barış Kınacı", 210.0, 10.0),
            (
                "A very long paragraph of the body text that is set in a small font",
                300.0,
                8.0,
            ),
        ]);
        let title = "Performance evaluation of a solar cell structure \
                     with the integration of AlGaAs tunnel junction";
        assert_eq!(find(&content, |_| false).as_deref(), Some(title));
    }

    #[test]
    fn distant_lines_are_not_joined() {
        let content = page(&[
            ("Minería informal en Puno", 200.0, 14.0),
            ("Trabajo presentado al concurso", 400.0, 14.0),
        ]);
        assert_eq!(
            find(&content, |_| false).as_deref(),
            Some("Trabajo presentado al concurso")
        );
    }

    #[test]
    fn lines_known_to_be_something_else_are_skipped() {
        let content = page(&[
            ("UNIVERSIDAD NACIONAL DEL ALTIPLANO", 80.0, 18.0),
            ("Minería informal en Puno", 200.0, 14.0),
        ]);
        let is_university = |line: &str| line.starts_with("UNIVERSIDAD");
        assert_eq!(
            find(&content, is_university).as_deref(),
            Some("Minería informal en Puno")
        );
    }

    #[test]
    fn the_embedded_title_counts_only_if_it_is_on_the_page() {
        let mut content = page(&[
            ("ALGO MUCHO MÁS GRANDE", 80.0, 30.0),
            ("Minería informal en Puno", 200.0, 14.0),
        ]);
        content.info.title = Some("Minería Informal en Puno".into());
        assert_eq!(
            find(&content, |_| false).as_deref(),
            Some("Minería Informal en Puno")
        );
        content.info.title = Some("Microsoft Word - tesis final2.docx".into());
        assert_eq!(
            find(&content, |_| false).as_deref(),
            Some("ALGO MUCHO MÁS GRANDE")
        );
        assert_eq!(find(&PdfContent::default(), |_| false), None);
    }
}
