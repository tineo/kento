//! BibTeX, en la forma que entienden tanto los estilos clásicos como biblatex.

use kento_core::{Contributor, ItemType, PartialDate};
use unicode_normalization::UnicodeNormalization;

use crate::{Reference, accents, cited, language, link, thesis, title};

/// Letras y signos de fórmulas. LaTeX no los escribe por sí solo, y uno en un título
/// bastaría para que no compilara el documento.
const SYMBOLS: &[(char, &str)] = &[
    ('α', r"\alpha"),
    ('β', r"\beta"),
    ('γ', r"\gamma"),
    ('δ', r"\delta"),
    ('ε', r"\varepsilon"),
    ('ζ', r"\zeta"),
    ('η', r"\eta"),
    ('θ', r"\theta"),
    ('ι', r"\iota"),
    ('κ', r"\kappa"),
    ('λ', r"\lambda"),
    ('μ', r"\mu"),
    ('ν', r"\nu"),
    ('ξ', r"\xi"),
    ('π', r"\pi"),
    ('ρ', r"\rho"),
    ('σ', r"\sigma"),
    ('τ', r"\tau"),
    ('υ', r"\upsilon"),
    ('φ', r"\varphi"),
    ('χ', r"\chi"),
    ('ψ', r"\psi"),
    ('ω', r"\omega"),
    ('Γ', r"\Gamma"),
    ('Δ', r"\Delta"),
    ('∆', r"\Delta"),
    ('Θ', r"\Theta"),
    ('Λ', r"\Lambda"),
    ('Ξ', r"\Xi"),
    ('Π', r"\Pi"),
    ('Σ', r"\Sigma"),
    ('Φ', r"\Phi"),
    ('Ψ', r"\Psi"),
    ('Ω', r"\Omega"),
    ('−', "-"),
    ('≤', r"\leq"),
    ('≥', r"\geq"),
    ('≠', r"\neq"),
    ('≈', r"\approx"),
    ('∞', r"\infty"),
    ('→', r"\rightarrow"),
];

const MONTHS: [&str; 12] = [
    "jan", "feb", "mar", "apr", "may", "jun", "jul", "aug", "sep", "oct", "nov", "dec",
];

pub(crate) fn entry(Reference { key, item }: &Reference) -> String {
    let data = &item.data;
    let braced = |text: String| format!("{{{text}}}");
    let text = |value: &Option<String>| value.as_deref().map(tex).map(braced);
    let container = text(&data.container_title);
    let volume = text(&data.volume);
    let number = text(&data.issue);
    let publisher = text(&data.publisher);
    let institution = text(&data.institution);

    let title = (data.title.as_deref()).map(|text| title::protect(text, language(data)));
    let mut fields = vec![
        ("author", people(&data.authors).map(braced)),
        ("title", title.map(braced)),
    ];
    let kind = match data.item_type {
        ItemType::Article => {
            fields.extend([
                ("journal", container),
                ("volume", volume),
                ("number", number),
            ]);
            "article"
        }
        ItemType::ConferencePaper => {
            fields.extend([
                ("booktitle", container),
                ("volume", volume),
                ("publisher", publisher),
            ]);
            "inproceedings"
        }
        ItemType::BookChapter => {
            fields.extend([
                ("booktitle", container),
                ("volume", volume),
                ("publisher", publisher),
            ]);
            "incollection"
        }
        ItemType::Book => {
            fields.extend([("volume", volume), ("publisher", publisher)]);
            "book"
        }
        ItemType::Report => {
            fields.extend([
                ("institution", publisher.or(institution)),
                ("number", number),
            ]);
            "techreport"
        }
        ItemType::Thesis => {
            let name = thesis::name(data).to_owned();
            fields.extend([("school", institution), ("type", Some(braced(name)))]);
            match thesis::level(data) {
                thesis::Level::Doctorate => "phdthesis",
                _ => "mastersthesis",
            }
        }
        ItemType::Preprint | ItemType::Other => {
            fields.push(("howpublished", container.or(publisher)));
            "misc"
        }
    };

    let month = data.date.and_then(PartialDate::month);
    let arxiv = data.arxiv_id.as_ref();
    fields.extend([
        ("pages", data.pages.as_deref().map(pages).map(braced)),
        (
            "year",
            data.date.map(|date| braced(date.year().to_string())),
        ),
        // Sin llaves: es una abreviatura que cada estilo escribe en su idioma.
        ("month", month.and_then(month_name).map(str::to_owned)),
        (
            "isbn",
            data.isbn.as_ref().map(|isbn| braced(isbn.to_string())),
        ),
        (
            "issn",
            data.issn.as_ref().map(|issn| braced(issn.to_string())),
        ),
        (
            "doi",
            data.doi.as_ref().map(|doi| braced(address(doi.as_str()))),
        ),
        ("eprint", arxiv.map(|id| braced(address(id.as_str())))),
        ("archiveprefix", arxiv.map(|_| braced("arXiv".to_owned()))),
        ("url", link(data).as_deref().map(address).map(braced)),
        (
            "langid",
            language(data)
                .and_then(babel_name)
                .map(str::to_owned)
                .map(braced),
        ),
    ]);
    let fields: String = fields
        .into_iter()
        .filter_map(|(name, value)| Some(format!("  {name} = {},\n", value?)))
        .collect();
    format!("@{kind}{{{key},\n{fields}}}\n")
}

/// Un texto, escrito como lo necesita LaTeX.
pub(crate) fn tex(text: &str) -> String {
    let mut tex = String::with_capacity(text.len());
    // Los PDF traen a veces la tilde como un carácter aparte, que LaTeX no admite.
    for c in text.nfc() {
        match c {
            '\\' => tex.push_str(r"\textbackslash{}"),
            // Una llave suelta, aunque vaya con barra, descuadra las del archivo.
            '{' => tex.push_str(r"\textbraceleft{}"),
            '}' => tex.push_str(r"\textbraceright{}"),
            '~' => tex.push_str(r"\textasciitilde{}"),
            '^' => tex.push_str(r"\textasciicircum{}"),
            '&' | '%' | '$' | '#' | '_' => tex.extend(['\\', c]),
            '₀'..='₉' => tex.push_str(&format!(r"\textsubscript{{{}}}", digit(c, '₀'))),
            '⁴'..='⁹' => tex.push_str(&format!(r"\textsuperscript{{{}}}", digit(c, '⁰'))),
            _ if c.is_whitespace() => tex.push(' '),
            _ if c.is_control() => {}
            _ => match SYMBOLS.iter().find(|(symbol, _)| *symbol == c) {
                Some((_, command)) => tex.push_str(&format!("{{${command}$}}")),
                None => tex.push(c),
            },
        }
    }
    tex
}

/// La cifra que representa un subíndice o un superíndice, si su cero es `zero`.
fn digit(c: char, zero: char) -> u32 {
    u32::from(c) - u32::from(zero)
}

fn people(people: &[Contributor]) -> Option<String> {
    let names: Vec<String> = people.iter().map(name).collect();
    (!names.is_empty()).then(|| names.join(" and "))
}

/// «Quispe Mamani, José». Un nombre entero va entre llaves para que BibTeX no lo parta.
fn name(person: &Contributor) -> String {
    match cited(person).as_ref() {
        Contributor::Person {
            given: Some(given),
            family,
            ..
        } => format!("{}, {}", name_part(family), name_part(given)),
        whole => format!("{{{}}}", accents::name(&whole.to_string())),
    }
}

/// Las comas y la palabra «and» separan nombres, salvo entre llaves.
fn name_part(text: &str) -> String {
    let is_and = |word: &str| word.eq_ignore_ascii_case("and");
    let name = accents::name(text);
    if text.contains(',') || text.split_whitespace().any(is_and) {
        format!("{{{name}}}")
    } else {
        name
    }
}

/// «45-58» lleva en LaTeX un guion doble. En «12-1» puede haber más, y esos no se tocan.
fn pages(pages: &str) -> String {
    let parts: Vec<&str> = pages.split(['-', '–', '—']).map(str::trim).collect();
    match parts.as_slice() {
        [first, last] if !first.is_empty() && !last.is_empty() => {
            format!("{}--{}", tex(first), tex(last))
        }
        _ => tex(pages),
    }
}

/// Un DOI o una dirección. Los estilos los escriben tal cual, sin interpretar nada, pero las
/// llaves descuadrarían el archivo.
fn address(text: &str) -> String {
    text.replace('{', "%7B").replace('}', "%7D")
}

fn month_name(month: u8) -> Option<&'static str> {
    MONTHS.get(usize::from(month).checked_sub(1)?).copied()
}

/// El idioma con el nombre que usa babel, para partir bien las palabras.
fn babel_name(language: &str) -> Option<&'static str> {
    Some(match language {
        "es" => "spanish",
        "en" => "english",
        "pt" => "portuguese",
        "fr" => "french",
        "it" => "italian",
        "de" => "german",
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use kento_core::{BlankName, Contributor};

    use super::{address, name, pages, tex};

    #[test]
    fn special_characters_are_written_for_latex() {
        for (text, expected) in [
            ("Ñandú & 100 % #1 a_b $5", r"Ñandú \& 100 \% \#1 a\_b \$5"),
            (
                r"C:\x {y} ~^",
                r"C:\textbackslash{}x \textbraceleft{}y\textbraceright{} \textasciitilde{}\textasciicircum{}",
            ),
            ("Mineri\u{301}a\nen\u{a0}Puno\u{7}", "Minería en Puno"),
            (
                "TNF-α ≥ 10⁵ CO₂",
                r"TNF-{$\alpha$} {$\geq$} 10\textsuperscript{5} CO\textsubscript{2}",
            ),
        ] {
            assert_eq!(tex(text), expected);
        }
    }

    #[test]
    fn names_keep_their_parts() -> Result<(), BlankName> {
        let person = |given: &str, family: &str| Contributor::person(Some(given), family);
        for (person, expected) in [
            (person("José", "Quispe Mamani")?, r"Quispe Mamani, Jos{\'e}"),
            (person("Luis", "de la Cruz")?, "de la Cruz, Luis"),
            (
                person("Ana and Luis", "Paz, Jr.")?,
                "{Paz, Jr.}, {Ana and Luis}",
            ),
            (
                Contributor::person(None, "Quispe Mamani")?,
                "{Quispe Mamani}",
            ),
            (Contributor::literal("Ashish Vaswani")?, "Vaswani, Ashish"),
            (
                Contributor::literal("Johnson & Johnson AND Co")?,
                r"{Johnson \& Johnson AND Co}",
            ),
        ] {
            assert_eq!(name(&person), expected);
        }
        Ok(())
    }

    #[test]
    fn page_ranges_have_a_long_dash() {
        for (text, expected) in [
            ("45-58", "45--58"),
            ("45 – 58", "45--58"),
            ("S1—S9", "S1--S9"),
            ("e1234", "e1234"),
            ("12-1-12-9", "12-1-12-9"),
            ("45-", "45-"),
        ] {
            assert_eq!(pages(text), expected);
        }
        assert_eq!(address("10.1/a_b{c}%"), "10.1/a_b%7Bc%7D%");
    }
}
