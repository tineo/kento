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
pub fn find(
    content: &PdfContent,
    is_thesis: bool,
    is_other: impl Fn(&str) -> bool,
) -> Option<String> {
    // El título guardado en el archivo solo vale si se lee en la primera página:
    // muchas veces es «Microsoft Word - tesis_final2.docx».
    let front = squash(content.front());
    let embedded = content.info.title.as_ref().filter(|title| {
        let key = squash(title);
        title.split_whitespace().count() >= 3 && !is_furniture(title) && front.contains(&key)
    });
    let blocks = blocks(&content.front_lines, is_other);
    // Encima del título de un artículo puede ir el nombre de la revista.
    let whole = |i: usize| match short_title(&blocks, i).filter(|_| is_thesis) {
        Some(short) if short.ends_with(|c: char| c.is_ascii_punctuation()) => {
            format!("{short} {}", blocks[i].text)
        }
        Some(short) => format!("{short}: {}", blocks[i].text),
        None => blocks[i].text.clone(),
    };
    if let Some(title) = embedded {
        let key = squash(title);
        let is_only_a_part =
            |&i: &usize| squash(&blocks[i].text) == key && whole(i) != blocks[i].text;
        let part = (0..blocks.len()).find(is_only_a_part);
        return Some(part.map_or_else(|| title.clone(), whole));
    }

    let could_be = |block: &Block| {
        block.text.split_whitespace().count() >= 3 && block.text.chars().count() <= MAX_LENGTH
    };
    let candidates = || (0..blocks.len()).filter(|&i| could_be(&blocks[i]));
    let largest = candidates().map(|i| blocks[i].height).fold(0.0, f32::max);
    let chosen = if is_uniform(&content.front_lines, largest) {
        // Nada destaca, como en algunos documentos de Word: el título es lo primero.
        candidates().next()?
    } else {
        // El nombre de la revista puede ir en letra un poco mayor que el título. Entre
        // tamaños parecidos gana el texto más largo.
        candidates()
            .filter(|&i| blocks[i].height >= 0.9 * largest)
            .max_by_key(|&i| blocks[i].text.chars().count())?
    };

    let title = &blocks[chosen];
    let subtitle = blocks.get(chosen + 1).filter(|next| {
        let gap = next.top - title.bottom;
        title.text.ends_with(':') && gap > 0.0 && gap < 3.0 * title.height
    });
    let start = whole(chosen);
    Some(match subtitle {
        Some(subtitle) => format!("{start} {}", subtitle.text),
        None => start,
    })
}

/// Un título de una o dos palabras lleva debajo, en letra menor, algo que lo explica: «DevSecOps
/// adoption», y luego «Improving visibility in application security».
fn short_title(blocks: &[Block], below: usize) -> Option<&str> {
    let (above, below) = (blocks.get(below.checked_sub(1)?)?, &blocks[below]);
    let gap = below.top - above.bottom;
    let is_title = above.last + 1 == below.first
        && above.height > 1.08 * below.height
        && gap > 0.0
        && gap < 2.2 * above.height
        && above.text.contains(char::is_alphabetic);
    is_title.then_some(above.text.as_str())
}

/// Casi todo el texto de la página va en la letra más grande.
fn is_uniform(lines: &[Line], largest: f32) -> bool {
    let length = |line: &Line| line.text.chars().count();
    let total: usize = lines.iter().map(length).sum();
    let as_large = lines.iter().filter(|line| line.height >= 0.9 * largest);
    as_large.map(length).sum::<usize>() * 5 >= total * 4
}

struct Block {
    text: String,
    height: f32,
    /// El número de su primera línea y el de la última.
    first: usize,
    last: usize,
    /// Dónde empiezan su primera línea y la última.
    top: f32,
    bottom: f32,
}

/// Junta las líneas seguidas que llevan la misma letra.
fn blocks(lines: &[Line], is_other: impl Fn(&str) -> bool) -> Vec<Block> {
    let mut groups: Vec<Vec<(usize, &Line)>> = Vec::new();
    let mut previous: Option<&Line> = None;
    for (number, line) in lines.iter().enumerate() {
        if is_other(&line.text) || is_furniture(&line.text) {
            previous = None;
            continue;
        }
        let follows = previous.is_some_and(|previous| {
            let gap = line.top - previous.top;
            let same_size = (line.height - previous.height).abs() <= 0.08 * previous.height;
            same_size && gap > 0.0 && gap < 2.2 * previous.height
        });
        match groups.last_mut() {
            Some(group) if follows => group.push((number, line)),
            _ => groups.push(vec![(number, line)]),
        }
        previous = Some(line);
    }
    let blocks = groups.into_iter().filter_map(|group| {
        let (&(first, start), &(last, end)) = (group.first()?, group.last()?);
        Some(Block {
            text: join_lines(group.iter().map(|(_, line)| line.text.as_str())),
            height: start.height,
            first,
            last,
            top: start.top,
            bottom: end.top,
        })
    });
    blocks.collect()
}

/// Direcciones, identificadores y cabeceras de revista, que nunca son el título.
fn is_furniture(line: &str) -> bool {
    regex_is_match!(
        r"(?i)@|\bwww\.|https?://|\bdoi\b|\barxiv\b|\bissn\b|\bvol(?:ume|umen)?\.?\s*\d|\bpp\.\s*\d",
        line
    )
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
        assert_eq!(find(&content, false, |_| false).as_deref(), Some(title));
    }

    #[test]
    fn a_short_title_goes_with_the_line_that_explains_it() {
        let mut content = page(&[
            ("Tuomas Tiensuu", 100.0, 12.0),
            ("DevSecOps adoption", 140.0, 18.0),
            ("Improving visibility in application security", 160.0, 14.0),
            ("2022", 260.0, 12.0),
        ]);
        let subtitle = "Improving visibility in application security";
        let whole = format!("DevSecOps adoption: {subtitle}");
        assert_eq!(find(&content, true, |_| false), Some(whole.clone()));
        // Si no es una tesis, podría ser el nombre de la revista.
        assert_eq!(find(&content, false, |_| false).as_deref(), Some(subtitle));
        // El archivo guarda a veces solo una parte.
        content.info.title = Some(subtitle.into());
        assert_eq!(find(&content, true, |_| false), Some(whole.clone()));
        content.info.title = Some(whole.clone());
        assert_eq!(find(&content, true, |_| false), Some(whole));

        for (above, top) in [("DevSecOps?", 140.0), ("Tesis lejana", 60.0)] {
            let content = page(&[(above, top, 18.0), (subtitle, 160.0, 14.0)]);
            let expected = match above {
                "DevSecOps?" => format!("DevSecOps? {subtitle}"),
                _ => subtitle.to_owned(),
            };
            assert_eq!(find(&content, true, |_| false), Some(expected));
        }
        // El autor puede ir justo encima, en letra menor.
        let content = page(&[("Ana Paz", 142.0, 12.0), (subtitle, 160.0, 14.0)]);
        assert_eq!(find(&content, true, |_| false).as_deref(), Some(subtitle));
        // Entre los dos hay otra cosa, así que no van juntos.
        let content = page(&[
            ("Kybernetes", 130.0, 18.0),
            ("TESIS", 145.0, 12.0),
            (subtitle, 160.0, 14.0),
        ]);
        assert_eq!(
            find(&content, true, |line| line == "TESIS").as_deref(),
            Some(subtitle)
        );
    }

    #[test]
    fn when_nothing_stands_out_the_title_goes_first() {
        let body = "Para orientar la tarea docente nos parece fundamental partir de un análisis";
        let content = page(&[
            ("Revista de Educación, vol. 12", 60.0, 11.1),
            ("Un enfoque de enseñanza de la Astronomía:", 73.5, 11.1),
            ("Algunas consideraciones epistemológicas", 87.1, 10.1),
            ("Alejandro Gangui y Agustín Adúriz-Bravo", 113.4, 10.1),
            (body, 160.0, 11.1),
            (body, 173.0, 11.1),
        ]);
        let title =
            "Un enfoque de enseñanza de la Astronomía: Algunas consideraciones epistemológicas";
        assert_eq!(find(&content, false, |_| false).as_deref(), Some(title));
    }

    #[test]
    fn distant_lines_are_not_joined() {
        let content = page(&[
            ("Minería informal en Puno", 200.0, 14.0),
            ("Trabajo presentado al concurso", 400.0, 14.0),
        ]);
        assert_eq!(
            find(&content, false, |_| false).as_deref(),
            Some("Minería informal en Puno")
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
            find(&content, false, is_university).as_deref(),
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
            find(&content, false, |_| false).as_deref(),
            Some("Minería Informal en Puno")
        );
        // Algunos PDF antiguos de arXiv guardan el sello como título.
        content.pages[0].push_str("\narXiv:hep-th/9711200v3 22 Jan 1998");
        content.info.title = Some("arXiv:hep-th/9711200v3 22 Jan 1998".into());
        assert_eq!(
            find(&content, false, |_| false).as_deref(),
            Some("ALGO MUCHO MÁS GRANDE")
        );
        content.info.title = Some("Microsoft Word - tesis final2.docx".into());
        assert_eq!(
            find(&content, false, |_| false).as_deref(),
            Some("ALGO MUCHO MÁS GRANDE")
        );
        assert_eq!(find(&PdfContent::default(), false, |_| false), None);
    }
}
