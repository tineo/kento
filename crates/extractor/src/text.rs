//! Arreglos del texto que sale de un PDF.

use kento_core::canonical_key;
use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Deja el texto como se lee. Un PDF guarda «eficiencia» con la ligadura «ﬁ», o la
/// «í» como una i sin punto y un acento aparte, y así nadie lo encontraría.
pub fn clean(text: &str) -> String {
    let mut cleaned = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        let accented = chars.peek().is_some_and(|next| is_combining_mark(*next));
        match c {
            'ﬀ' => cleaned.push_str("ff"),
            'ﬁ' => cleaned.push_str("fi"),
            'ﬂ' => cleaned.push_str("fl"),
            'ﬃ' => cleaned.push_str("ffi"),
            'ﬄ' => cleaned.push_str("ffl"),
            'ﬅ' | 'ﬆ' => cleaned.push_str("st"),
            'ı' if accented => cleaned.push('i'),
            // Guion opcional, caracteres de ancho cero y nulos.
            '\u{AD}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}' | '\0' => {}
            _ => cleaned.push(c),
        }
    }
    cleaned.nfc().collect()
}

/// Solo letras y cifras, sin acentos ni mayúsculas. Iguala «A B S T R A C T» con
/// «Abstract», y un título partido en líneas con el mismo título seguido.
pub fn squash(text: &str) -> String {
    canonical_key(text).unwrap_or_default().replace(' ', "")
}

/// Une las líneas de un párrafo, y las palabras que un guion partió al final de
/// una línea.
pub fn join_lines<'a>(lines: impl IntoIterator<Item = &'a str>) -> String {
    let mut joined = String::new();
    for line in lines {
        let line = line.split_whitespace().collect::<Vec<_>>().join(" ");
        if line.is_empty() {
            continue;
        }
        let splits_a_word = joined
            .strip_suffix('-')
            .is_some_and(|before| before.ends_with(char::is_alphabetic))
            && line.starts_with(char::is_lowercase);
        if splits_a_word {
            joined.pop();
        } else if !joined.is_empty() {
            joined.push(' ');
        }
        joined.push_str(&line);
    }
    joined
}

#[cfg(test)]
mod tests {
    use super::{clean, join_lines, squash};

    #[test]
    fn text_reads_as_printed() {
        assert_eq!(clean("conﬁguración eﬃciente"), "configuración efficiente");
        assert_eq!(clean("Quı\u{301}mica, información"), "Química, información");
        assert_eq!(clean("inves\u{AD}tiga\u{200B}ción\0"), "investigación");
        // La ı turca sin acento es una letra más.
        assert_eq!(clean("Akın"), "Akın");
    }

    #[test]
    fn letter_spacing_does_not_matter() {
        assert_eq!(squash("a b s t r a c t"), "abstract");
        assert_eq!(squash("T E S I S"), squash("Tesis:"));
        assert_eq!(squash("1. Introducción"), "1introduccion");
    }

    #[test]
    fn lines_become_a_paragraph() {
        assert_eq!(
            join_lines(["El impacto  en", "", "el agua."]),
            "El impacto en el agua."
        );
        assert_eq!(join_lines(["la inves-", "tigación"]), "la investigación");
        assert_eq!(join_lines(["Perú -", "Bolivia"]), "Perú - Bolivia");
        assert_eq!(join_lines(["COVID-", "19"]), "COVID- 19");
    }
}
