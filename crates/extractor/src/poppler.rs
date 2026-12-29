//! Lectura de PDF con Poppler, a través de `pdftotext` y `pdfinfo`.

use std::{
    io,
    path::{self, Path},
    process::Command,
};

use roxmltree::{Document, Node, ParsingOptions};

use crate::text::clean;

/// Lector de PDF. Necesita Poppler instalado (paquete `poppler-utils`).
#[derive(Debug, Clone)]
pub struct Poppler {
    max_pages: u32,
}

impl Default for Poppler {
    /// Treinta páginas: en una tesis, el resumen suele venir tras el jurado, la
    /// dedicatoria y los índices.
    fn default() -> Self {
        Self::with_max_pages(30)
    }
}

#[derive(Debug, thiserror::Error)]
pub enum PopplerError {
    #[error(
        "falta «{0}», que es parte de Poppler. Se instala con `brew install poppler` en Mac \
         o `sudo apt install poppler-utils` en Ubuntu y Debian"
    )]
    Missing(&'static str),
    #[error("no se pudo ejecutar «{program}»")]
    Failed {
        program: &'static str,
        source: io::Error,
    },
    #[error("el PDF está protegido con contraseña")]
    Protected,
    /// El PDF está dañado, o no existe.
    #[error("{0}")]
    Unreadable(String),
}

/// Lo que se puede leer de un PDF.
#[derive(Debug, Clone, Default)]
pub struct PdfContent {
    /// El texto de cada una de las primeras páginas.
    pub pages: Vec<String>,
    /// Las líneas de la primera página con texto, con su tamaño.
    pub front_lines: Vec<Line>,
    pub info: Info,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Line {
    pub text: String,
    /// Distancia al borde superior de la página, en puntos.
    pub top: f32,
    /// Altura de la letra, en puntos.
    pub height: f32,
}

/// La metadata que trae el propio archivo.
#[derive(Debug, Clone, Default)]
pub struct Info {
    pub title: Option<String>,
    pub author: Option<String>,
    /// Asunto, palabras clave y XMP: ahí suelen guardar el DOI las editoriales.
    pub rest: String,
}

impl PdfContent {
    /// La primera página con texto. La portada puede ser una imagen.
    pub fn front(&self) -> &str {
        self.pages
            .iter()
            .find(|page| !page.trim().is_empty())
            .map_or("", String::as_str)
    }
}

impl Poppler {
    pub const fn with_max_pages(max_pages: u32) -> Self {
        Self { max_pages }
    }

    pub fn read(&self, pdf: &Path) -> Result<PdfContent, PopplerError> {
        // Con la ruta completa, un archivo llamado «-x.pdf» no pasa por opción.
        let pdf = path::absolute(pdf).map_err(|source| PopplerError::Failed {
            program: "pdftotext",
            source,
        })?;
        let last_page = self.max_pages.to_string();
        let to_stdout = Path::new("-");
        let text = run(
            "pdftotext",
            &["-enc", "UTF-8", "-l", &last_page],
            &[&pdf, to_stdout],
        )?;
        // Con `-tsv` sería más fácil de leer, pero solo existe desde Poppler 22.05, y Ubuntu
        // 22.04 trae uno anterior.
        let layout = run(
            "pdftotext",
            &["-enc", "UTF-8", "-l", "3", "-bbox-layout"],
            &[&pdf, to_stdout],
        )
        .unwrap_or_default();
        let fields = run("pdfinfo", &["-enc", "UTF-8"], &[&pdf])?;
        let xmp = run("pdfinfo", &["-enc", "UTF-8", "-meta"], &[&pdf]).unwrap_or_default();

        Ok(PdfContent {
            pages: text
                .trim_end_matches('\u{c}')
                .split('\u{c}')
                .map(clean)
                .collect(),
            front_lines: parse_lines(&layout),
            info: parse_info(&fields, xmp),
        })
    }
}

fn run(program: &'static str, options: &[&str], files: &[&Path]) -> Result<String, PopplerError> {
    let output = Command::new(program)
        .args(options)
        .args(files)
        .output()
        .map_err(|source| match source.kind() {
            io::ErrorKind::NotFound => PopplerError::Missing(program),
            _ => PopplerError::Failed { program, source },
        })?;
    if output.status.success() {
        return Ok(String::from_utf8_lossy(&output.stdout).into_owned());
    }
    let errors = String::from_utf8_lossy(&output.stderr);
    if errors.contains("Incorrect password") {
        return Err(PopplerError::Protected);
    }
    let reason = errors.lines().next().unwrap_or("el PDF no se puede leer");
    Err(PopplerError::Unreadable(reason.trim().to_owned()))
}

/// Lee de la salida de `pdftotext -bbox-layout` la primera página con texto.
fn parse_lines(layout: &str) -> Vec<Line> {
    // En un PDF puede haber caracteres que en XML no valen.
    let is_invalid = |c: char| (c < ' ' && c != '\n') || matches!(c, '\u{FFFE}' | '\u{FFFF}');
    let layout = layout.replace(is_invalid, " ");
    let options = ParsingOptions {
        allow_dtd: true,
        ..ParsingOptions::default()
    };
    let Ok(document) = Document::parse_with_options(&layout, options) else {
        return Vec::new();
    };
    let has_text = |page: &Node| page.descendants().any(|node| node.has_tag_name("word"));
    let mut pages = document
        .descendants()
        .filter(|node| node.has_tag_name("page"));
    let Some(front) = pages.find(has_text) else {
        return Vec::new();
    };
    let lines = front.descendants().filter(|node| node.has_tag_name("line"));
    lines.filter_map(read_line).collect()
}

fn read_line(line: Node) -> Option<Line> {
    let words: Vec<Word> = line.children().filter_map(Word::read).collect();
    if words.is_empty() || words.iter().any(Word::is_vertical) {
        return None;
    }
    // La mediana: un superíndice o una inicial grande no cambian la línea.
    let mut heights: Vec<f32> = words.iter().map(|word| word.height).collect();
    heights.sort_by(f32::total_cmp);
    let text: Vec<_> = words.iter().map(|word| word.text).collect();
    Some(Line {
        text: clean(&text.join(" ")),
        top: number(line, "yMin")?,
        height: heights[heights.len() / 2],
    })
}

fn number(node: Node, name: &str) -> Option<f32> {
    node.attribute(name)?.parse().ok()
}

struct Word<'a> {
    text: &'a str,
    width: f32,
    height: f32,
}

impl<'a> Word<'a> {
    fn read(node: Node<'a, '_>) -> Option<Self> {
        let text = node.text()?.trim();
        (!text.is_empty()).then_some(Self {
            text,
            width: number(node, "xMax")? - number(node, "xMin")?,
            height: number(node, "yMax")? - number(node, "yMin")?,
        })
    }

    /// Como el sello que arXiv imprime en el margen.
    fn is_vertical(&self) -> bool {
        self.text.chars().count() >= 3 && self.height > 2.0 * self.width
    }
}

fn parse_info(fields: &str, xmp: String) -> Info {
    let mut info = Info {
        rest: xmp,
        ..Info::default()
    };
    for (name, value) in fields.lines().filter_map(|line| line.split_once(':')) {
        let value = clean(value.trim());
        if value.is_empty() {
            continue;
        }
        match name {
            "Title" => info.title = Some(value),
            "Author" => info.author = Some(value),
            "Subject" | "Keywords" => {
                info.rest.push('\n');
                info.rest.push_str(&value);
            }
            _ => {}
        }
    }
    info
}

#[cfg(test)]
mod tests {
    use super::{Info, Line, PdfContent, Poppler, PopplerError, parse_info, parse_lines, run};

    #[test]
    fn the_front_is_the_first_page_with_text() {
        let content = PdfContent {
            pages: vec![" \n".into(), "Carátula".into(), "Jurado".into()],
            ..PdfContent::default()
        };
        assert_eq!(content.front(), "Carátula");
        assert_eq!(PdfContent::default().front(), "");
    }

    #[test]
    fn a_name_that_starts_with_a_dash_is_not_an_option() {
        let error = Poppler::default().read("-no-existe.pdf".as_ref());
        assert!(
            matches!(&error, Err(PopplerError::Unreadable(why)) if why.contains("/-no-existe.pdf")),
            "{error:?}"
        );
    }

    #[test]
    fn a_missing_program_says_what_to_install() {
        let error = run("pdftotext-que-no-existe", &[], &[]);
        assert!(matches!(
            error,
            Err(PopplerError::Missing("pdftotext-que-no-existe"))
        ));
    }

    /// La portada es una imagen. En la segunda página hay una coma pequeña, el sello de arXiv y
    /// dos caracteres que en XML no valen.
    const LAYOUT: &str = r#"<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.0 Transitional//EN" "http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd"><html xmlns="http://www.w3.org/1999/xhtml">
<head>
<title>Microsoft Word - I&amp;D &lt;final&gt;</title>
</head>
<body>
<doc>
  <page width="595.200000" height="793.700000">
  </page>
  <page width="595.200000" height="793.700000">
    <flow>
      <block xMin="42.500000" yMin="165.250000" xMax="428.000000" yMax="198.750000">
        <line xMin="42.500000" yMin="165.250000" xMax="428.000000" yMax="178.750000">
          <word xMin="42.500000" yMin="165.250000" xMax="123.500000" yMax="178.750000">Conﬁguración</word>
          <word xMin="128.400000" yMin="165.250000" xMax="137.400000" yMax="171.250000">1,2</word>
          <word xMin="138.400000" yMin="165.250000" xMax="205.000000" yMax="178.750000">óptima[CONTROL]</word>
        </line>
        <line xMin="42.500000" yMin="185.250000" xMax="80.000000" yMax="198.750000">
          <word xMin="42.500000" yMin="185.250000" xMax="80.000000" yMax="198.750000">I&amp;D</word>
        </line>
      </block>
    </flow>
    <flow>
      <block xMin="10.000000" yMin="200.000000" xMax="30.000000" yMax="500.000000">
        <line xMin="10.000000" yMin="200.000000" xMax="30.000000" yMax="500.000000">
          <word xMin="10.000000" yMin="200.000000" xMax="30.000000" yMax="350.000000">arXiv:1706.03762v5</word>
        </line>
      </block>
    </flow>
  </page>
  <page width="595.200000" height="793.700000">
    <flow>
      <block xMin="10.000000" yMin="50.000000" xMax="30.000000" yMax="62.000000">
        <line xMin="10.000000" yMin="50.000000" xMax="30.000000" yMax="62.000000">
          <word xMin="10.000000" yMin="50.000000" xMax="30.000000" yMax="62.000000">Tercera</word>
        </line>
      </block>
    </flow>
  </page>
</doc>
</body>
</html>
"#;

    #[test]
    fn lines_come_with_their_size() {
        let line = |text: &str, top| Line {
            text: text.into(),
            top,
            height: 13.5,
        };
        let layout = LAYOUT.replace("[CONTROL]", "\u{3}\u{FFFF}");
        assert_eq!(
            parse_lines(&layout),
            [
                line("Configuración 1,2 óptima", 165.25),
                line("I&D", 185.25)
            ]
        );
        assert_eq!(parse_lines(""), []);
        assert_eq!(parse_lines("<doc><page>"), []);
    }

    #[test]
    fn info_separates_title_and_author_from_the_rest() {
        let fields = "Title:           Un título: con dos puntos\nSubject:  Revista, doi:10.1/x\nAuthor:\nPages:  5\n";
        let Info {
            title,
            author,
            rest,
        } = parse_info(fields, "<xmp/>".into());
        assert_eq!(title.as_deref(), Some("Un título: con dos puntos"));
        assert_eq!(author, None);
        assert_eq!(rest, "<xmp/>\nRevista, doi:10.1/x");
    }
}
