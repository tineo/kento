//! Lectura de PDF con Poppler, a través de `pdftotext` y `pdfinfo`.

use std::{
    io,
    path::{self, Path},
    process::Command,
};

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
        // Las versiones de Poppler anteriores a 2022 no conocen `-tsv`: sin tamaños
        // de letra se pierde una pista para el título, nada más.
        let geometry = run(
            "pdftotext",
            &["-enc", "UTF-8", "-l", "3", "-tsv"],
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
            front_lines: parse_lines(&geometry),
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

/// Lee de la salida de `pdftotext -tsv` la primera página con texto. Trae una fila por
/// línea (nivel 4), seguida de una por cada palabra suya (nivel 5).
fn parse_lines(tsv: &str) -> Vec<Line> {
    let mut front = None;
    let mut lines: Vec<(f32, Vec<Word<'_>>)> = Vec::new();
    for row in tsv.lines() {
        let columns: Vec<&str> = row.splitn(12, '\t').collect();
        let &[level, page, _, _, _, _, _, top, width, height, _, text] = columns.as_slice() else {
            continue;
        };
        let (Ok(top), Ok(width), Ok(height)) = (top.parse(), width.parse(), height.parse()) else {
            continue;
        };
        if level == "5" && *front.get_or_insert(page) != page {
            break;
        }
        match (level, lines.last_mut()) {
            ("4", _) => lines.push((top, Vec::new())),
            ("5", Some((_, words))) => words.push(Word {
                text,
                width,
                height,
            }),
            _ => {}
        }
    }
    lines
        .into_iter()
        .filter(|(_, words)| !words.is_empty() && !words.iter().any(Word::is_vertical))
        .map(|(top, words)| {
            // La mediana: un superíndice o una inicial grande no cambian la línea.
            let mut heights: Vec<f32> = words.iter().map(|word| word.height).collect();
            heights.sort_by(f32::total_cmp);
            let text: Vec<_> = words.iter().map(|word| word.text).collect();
            Line {
                text: clean(&text.join(" ")),
                top,
                height: heights[heights.len() / 2],
            }
        })
        .collect()
}

struct Word<'a> {
    text: &'a str,
    width: f32,
    height: f32,
}

impl Word<'_> {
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

    #[test]
    fn lines_come_with_their_size() {
        let tsv = "level\tpage_num\tpar_num\tblock_num\tline_num\tword_num\tleft\ttop\twidth\theight\tconf\ttext\n\
                   1\t1\t0\t0\t0\t0\t0.0\t0.0\t595.2\t793.7\t-1\t###PAGE###\n\
                   4\t1\t0\t0\t0\t0\t42.5\t165.2\t385.5\t13.4\t-1\t###LINE###\n\
                   5\t1\t0\t0\t0\t0\t42.5\t165.2\t81.0\t13.4\t100\tConﬁguración\n\
                   5\t1\t0\t0\t0\t1\t128.4\t165.2\t9.0\t6.0\t100\t1,2\n\
                   5\t1\t0\t0\t0\t2\t138.4\t165.2\t66.6\t13.4\t100\tóptima\n\
                   4\t1\t1\t0\t0\t0\t10.0\t200.0\t20.0\t300.0\t-1\t###LINE###\n\
                   5\t1\t1\t0\t0\t0\t10.0\t200.0\t20.0\t150.0\t100\tarXiv:1706.03762v5\n\
                   fila rota\n\
                   4\t2\t0\t0\t0\t0\t10.0\t50.0\t20.0\t12.0\t-1\t###LINE###\n\
                   5\t2\t0\t0\t0\t0\t10.0\t50.0\t20.0\t12.0\t100\tSegunda\n";
        let expected = Line {
            text: "Configuración 1,2 óptima".into(),
            top: 165.2,
            height: 13.4,
        };
        assert_eq!(parse_lines(tsv), [expected]);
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
