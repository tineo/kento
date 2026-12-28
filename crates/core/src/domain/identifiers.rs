//! Identificadores bibliográficos.
//!
//! Cada tipo guarda una única forma escrita del identificador. Sin eso,
//! `https://doi.org/10.1/X` y `10.1/x` pasarían por obras distintas al buscar
//! duplicados.

use std::fmt;

use percent_encoding::percent_decode_str;

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("{kind} no válido: «{input}»")]
pub struct InvalidIdentifier {
    kind: &'static str,
    input: String,
}

macro_rules! identifier {
    ($(#[$doc:meta])* $name:ident, $kind:literal, $normalize:ident) => {
        $(#[$doc])*
        #[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
        #[serde(into = "String", try_from = "String")]
        pub struct $name(String);

        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = InvalidIdentifier;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                Self::parse(&text)
            }
        }

        impl $name {
            /// Acepta también la URL y la forma con etiqueta («doi:...»).
            pub fn parse(input: &str) -> Result<Self, InvalidIdentifier> {
                match $normalize(input.trim()) {
                    Some(normalized) => Ok(Self(normalized)),
                    None => Err(InvalidIdentifier {
                        kind: $kind,
                        input: input.to_owned(),
                    }),
                }
            }

            /// Para lo leído de la base, que ya pasó por `parse`. No se vuelve a
            /// validar: endurecer `parse` no debe volver ilegible un item viejo.
            pub(crate) const fn from_checked(value: String) -> Self {
                Self(value)
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(&self.0)
            }
        }
    };
}

identifier!(
    /// En minúsculas: `10.1038/nature14539`.
    Doi,
    "DOI",
    normalize_doi
);
identifier!(
    /// Sin versión ni subclase: `1706.03762`, `math/0309136`.
    ArxivId,
    "identificador de arXiv",
    normalize_arxiv
);
identifier!(
    /// Handle de un repositorio: `20.500.12404/18000`.
    Handle,
    "handle",
    normalize_handle
);
identifier!(
    /// Siempre de 13 cifras y sin guiones: `9780262033848`.
    Isbn,
    "ISBN",
    normalize_isbn
);
identifier!(
    /// Con guion: `2434-561X`.
    Issn,
    "ISSN",
    normalize_issn
);

fn normalize_doi(s: &str) -> Option<String> {
    let doi = url_path(s, &["doi.org", "dx.doi.org", "www.doi.org"])
        .unwrap_or_else(|| strip_label(s, &["doi"]).to_owned())
        .to_ascii_lowercase();
    let (prefix, suffix) = doi.split_once('/')?;
    let valid = is_dotted_number(prefix.strip_prefix("10.")?) && is_suffix(suffix);
    valid.then_some(doi)
}

fn normalize_arxiv(s: &str) -> Option<String> {
    let id = match url_path(s, &["arxiv.org", "www.arxiv.org", "export.arxiv.org"]) {
        // «abs/1706.03762v5» o «pdf/1706.03762v5.pdf».
        Some(path) => path.split_once('/')?.1.trim_end_matches(".pdf").to_owned(),
        None => strip_label(s, &["arxiv"]).to_owned(),
    }
    .to_ascii_lowercase();
    let id = without_version(&id);

    if let Some((archive, number)) = id.split_once('/') {
        // Hasta 2007: «math.GT/0309136». La subclase no es parte del identificador.
        let archive = archive.split('.').next()?;
        let valid = archive.starts_with(|c: char| c.is_ascii_lowercase())
            && archive.bytes().all(|b| b.is_ascii_lowercase() || b == b'-')
            && number.len() == 7
            && starts_with_year_and_month(number);
        return valid.then(|| format!("{archive}/{number}"));
    }

    let (year_month, sequence) = id.split_once('.')?;
    // El número pasó de 4 a 5 cifras en enero de 2015.
    let width = if year_month < "1501" { 4 } else { 5 };
    let valid = year_month.len() == 4
        && starts_with_year_and_month(year_month)
        && sequence.len() == width
        && is_digits(sequence);
    valid.then(|| id.to_owned())
}

fn normalize_handle(s: &str) -> Option<String> {
    let handle = url_path(s, &["hdl.handle.net", "handle.net", "www.handle.net"])
        .unwrap_or_else(|| strip_label(s, &["hdl", "handle"]).to_owned());
    let (prefix, suffix) = handle.split_once('/')?;
    // Todo DOI es también un handle. Se rechaza aquí para que la misma obra no
    // quede con DOI en un item y con handle en otro.
    let valid = is_dotted_number(prefix) && !prefix.starts_with("10.") && is_suffix(suffix);
    valid.then_some(handle)
}

fn normalize_isbn(s: &str) -> Option<String> {
    let code = check_digits(strip_label(s, &["isbn-13", "isbn-10", "isbn"]))?;
    let body = match code.as_slice() {
        [body @ .., _] if body.len() == 9 && passes_mod_11(&code) => [&[9, 7, 8], body].concat(),
        [body @ .., _] if body.len() == 12 && matches!(body, [9, 7, 8 | 9, ..]) => body.to_vec(),
        _ => return None,
    };
    let sum: u32 = body
        .iter()
        .zip([1, 3].iter().cycle())
        .map(|(d, w)| d * w)
        .sum();
    let control = (10 - sum % 10) % 10;
    // El de 10 cifras ya se comprobó y su control se recalcula para 13.
    if code.len() == 13 && code.last() != Some(&control) {
        return None;
    }
    Some(body.iter().chain([&control]).map(u32::to_string).collect())
}

fn normalize_issn(s: &str) -> Option<String> {
    let code = check_digits(strip_label(s, &["issn"]))?;
    let valid = code.len() == 8 && passes_mod_11(&code);
    valid.then(|| {
        let digit = |d: &u32| {
            if *d == 10 {
                "X".to_owned()
            } else {
                d.to_string()
            }
        };
        let (left, right) = code.split_at(4);
        format!(
            "{}-{}",
            left.iter().map(digit).collect::<String>(),
            right.iter().map(digit).collect::<String>()
        )
    })
}

/// La ruta de una URL de alguno de `hosts`, con o sin `https://`, ya decodificada
/// y sin consulta. `None` si `s` no es una URL de esos sitios.
fn url_path(s: &str, hosts: &[&str]) -> Option<String> {
    let s = strip_prefix_ci(s, "https://")
        .or_else(|| strip_prefix_ci(s, "http://"))
        .unwrap_or(s);
    let path = hosts
        .iter()
        .find_map(|host| strip_prefix_ci(s, host)?.strip_prefix('/'))?
        .split(['?', '#'])
        .next()?;
    let decoded = percent_decode_str(path).decode_utf8().ok()?;
    Some(decoded.into_owned())
}

/// Quita una etiqueta inicial, como en «DOI: 10.1/x» o «ISBN 978...».
fn strip_label<'a>(s: &'a str, labels: &[&str]) -> &'a str {
    match labels.iter().find_map(|label| strip_prefix_ci(s, label)) {
        Some(rest) => rest.trim_start_matches(|c: char| c == ':' || c.is_whitespace()),
        None => s,
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefix: &str) -> Option<&'a str> {
    let (head, tail) = s.split_at_checked(prefix.len())?;
    head.eq_ignore_ascii_case(prefix).then_some(tail)
}

fn without_version(id: &str) -> &str {
    match id.rsplit_once('v') {
        Some((base, version)) if is_digits(version) => base,
        _ => id,
    }
}

fn is_digits(s: &str) -> bool {
    !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit())
}

fn is_dotted_number(s: &str) -> bool {
    s.split('.').all(is_digits)
}

fn is_suffix(s: &str) -> bool {
    !s.is_empty() && !s.contains(|c: char| c.is_whitespace() || c.is_control())
}

/// Todo identificador de arXiv empieza por AAMM.
fn starts_with_year_and_month(s: &str) -> bool {
    is_digits(s) && matches!(s.get(2..4).map(str::parse), Some(Ok(1..=12_u8)))
}

/// Las cifras de un ISBN o ISSN, sin separadores. Solo la última puede ser X, que
/// vale 10.
fn check_digits(s: &str) -> Option<Vec<u32>> {
    let chars: Vec<char> = s
        .chars()
        .filter(|c| !matches!(c, ' ' | '-' | '\u{2010}'..='\u{2013}'))
        .collect();
    let last = chars.len().checked_sub(1)?;
    chars
        .iter()
        .enumerate()
        .map(|(i, c)| match c {
            'X' | 'x' if i == last => Some(10),
            _ => c.to_digit(10),
        })
        .collect()
}

/// Control de ISBN-10 e ISSN: pesos 1, 2, 3... desde la derecha.
fn passes_mod_11(code: &[u32]) -> bool {
    code.iter().rev().zip(1..).map(|(d, w)| d * w).sum::<u32>() % 11 == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Comprueba que cada entrada se normaliza a lo esperado y que normalizar lo
    /// ya normalizado no lo cambia.
    macro_rules! assert_parses {
        ($type:ident, $($input:expr => $expected:expr),+ $(,)?) => {$(
            assert_eq!($type::parse($input).as_ref().map($type::as_str), Ok($expected), "{:?}", $input);
            assert_eq!($type::parse($expected).as_ref().map($type::as_str), Ok($expected));
        )+};
    }

    macro_rules! assert_rejects {
        ($type:ident, $($input:expr),+ $(,)?) => {$(
            assert!($type::parse($input).is_err(), "{:?}", $input);
        )+};
    }

    #[test]
    fn doi() {
        assert_parses!(Doi,
            "10.1038/nature14539" => "10.1038/nature14539",
            " DOI: 10.1038/NATURE14539 " => "10.1038/nature14539",
            "https://doi.org/10.1038/Nature14539" => "10.1038/nature14539",
            "http://dx.doi.org/10.1038/nature14539?src=x#top" => "10.1038/nature14539",
            "doi.org/10.1000.10/123" => "10.1000.10/123",
            "https://doi.org/10.1002/%28SICI%291097-4571%28199806%2949:8%3C693::AID-ASI4%3E3.0.CO;2-O"
                => "10.1002/(sici)1097-4571(199806)49:8<693::aid-asi4>3.0.co;2-o",
        );
        assert_rejects!(
            Doi,
            "",
            "10.1038",
            "10.1038/",
            "10./x",
            "11.1038/x",
            "10.10a/x",
            "10.1038/a b",
            "https://example.org/10.1038/x",
            "https://doi.org/"
        );
    }

    #[test]
    fn arxiv() {
        assert_parses!(ArxivId,
            "1706.03762" => "1706.03762",
            "arXiv:1706.03762v5" => "1706.03762",
            "https://arxiv.org/abs/1706.03762v5" => "1706.03762",
            "http://www.arxiv.org/pdf/1706.03762v5.pdf" => "1706.03762",
            "0704.0001" => "0704.0001",
            "math.GT/0309136v2" => "math/0309136",
            "https://arxiv.org/abs/hep-th/9901001" => "hep-th/9901001",
            "solv-int/9701001" => "solv-int/9701001",
        );
        assert_rejects!(
            ArxivId,
            "",
            "1706.0376",
            "0704.00011",
            "1713.03762",
            "1706.03762v",
            "706.03762",
            "math/030913",
            "math/0313136",
            "/0309136",
            "-a/0309136",
            "https://arxiv.org/list/cs.AI/recent",
            "https://arxiv.org/abs",
            "v1"
        );
    }

    #[test]
    fn handle() {
        assert_parses!(Handle,
            "10419/12345" => "10419/12345",
            "hdl:20.500.12404/18000" => "20.500.12404/18000",
            "https://hdl.handle.net/20.500.12404/18000?locale=es" => "20.500.12404/18000",
        );
        assert_rejects!(
            Handle,
            "",
            "10419",
            "10419/",
            "abc/123",
            "10419/1 2",
            "https://hdl.handle.net/10.1038/nature14539"
        );
    }

    #[test]
    fn isbn() {
        assert_parses!(Isbn,
            "ISBN 978-0-262-03384-8" => "9780262033848",
            "ISBN-10: 0-262-03384-4" => "9780262033848",
            "0‐8044‐2957‐X" => "9780804429573",
            "979-10-90636-07-1" => "9791090636071",
        );
        assert_rejects!(
            Isbn,
            "",
            "978-0-262-03384-9",
            "0-262-03384-5",
            "9770262033848",
            "97802620338",
            "978026203384X",
            "0-26X-03384-4"
        );
    }

    #[test]
    fn issn() {
        assert_parses!(Issn,
            "ISSN 0028-0836" => "0028-0836",
            "2434561x" => "2434-561X",
            "0378–5955" => "0378-5955",
        );
        assert_rejects!(Issn, "", "0028-0837", "0028-083");
        // Cuadra la suma de control, pero una X solo puede ir al final.
        assert_rejects!(Issn, "0X00-0007");
    }

    #[test]
    fn labels_and_hosts_tolerate_multibyte_text() {
        assert_rejects!(Doi, "dó", "ñandú");
        assert_rejects!(Isbn, "isbñ", "é");
    }
}
