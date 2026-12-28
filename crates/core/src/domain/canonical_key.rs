use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

/// Clave para detectar la misma obra cuando no hay DOI ni otro identificador: el
/// título sin acentos, mayúsculas ni puntuación. `None` si no queda nada.
///
/// No incluye autor ni año a propósito. En la carátula de una tesis el nombre
/// viene sin separar del apellido, y el año cambia entre un preprint y su versión
/// publicada: con ellos se perderían coincidencias sin que nadie lo notara.
pub fn canonical_key(title: &str) -> Option<String> {
    let folded: String = title
        .nfkd()
        .filter(|c| !is_combining_mark(*c) && !is_invisible(*c))
        .flat_map(char::to_lowercase)
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    let key = folded.split_whitespace().collect::<Vec<_>>().join(" ");
    (!key.is_empty()).then_some(key)
}

/// Guion opcional y caracteres de ancho cero: los PDF los dejan dentro de las
/// palabras, así que cambiarlos por un espacio las partiría en dos.
fn is_invisible(c: char) -> bool {
    matches!(
        c,
        '\u{AD}' | '\u{200B}'..='\u{200D}' | '\u{2060}' | '\u{FEFF}'
    )
}

#[cfg(test)]
mod tests {
    use super::canonical_key;

    #[test]
    fn variants_of_a_title_share_the_key() {
        let key = Some("mineria informal en puno impacto en el agua".to_owned());
        for title in [
            "Minería informal en Puno: impacto en el agua",
            "MINERÍA INFORMAL EN PUNO. IMPACTO EN EL AGUA.",
            "  Mineri\u{301}a informal en Puno —\n impacto en el agua ",
            "Mi\u{AD}nería infor\u{200B}mal en Puno (impacto en el agua)",
        ] {
            assert_eq!(canonical_key(title), key, "{title:?}");
        }
    }

    #[test]
    fn typographic_forms_are_unfolded() {
        assert_eq!(canonical_key("CO₂"), Some("co2".into()));
        assert_eq!(canonical_key("eﬁcaz"), Some("eficaz".into()));
    }

    #[test]
    fn different_titles_differ() {
        assert_ne!(
            canonical_key("Deep learning"),
            canonical_key("Deep learning II")
        );
        assert_ne!(canonical_key("Введение"), canonical_key("Заключение"));
    }

    #[test]
    fn nothing_to_compare() {
        for title in ["", "   ", "¿...?", "\u{301}"] {
            assert_eq!(canonical_key(title), None, "{title:?}");
        }
    }
}
