//! Las tildes de los nombres, escritas como órdenes de LaTeX.
//!
//! El BibTeX clásico cuenta bytes, no letras: al abreviar «Óscar» se queda con medio
//! carácter, y el documento no compila. En `{\'O}scar` sí ve una letra, y además la ordena
//! con las demás.

use unicode_normalization::{UnicodeNormalization, char::is_combining_mark};

use crate::bibtex::tex;

/// Cada tilde, y la orden que la pone sobre una letra.
const MARKS: &[(char, &str)] = &[
    ('\u{300}', "`"),
    ('\u{301}', "'"),
    ('\u{302}', "^"),
    ('\u{303}', "~"),
    ('\u{304}', "="),
    ('\u{306}', "u"),
    ('\u{307}', "."),
    ('\u{308}', "\""),
    ('\u{30A}', "r"),
    ('\u{30B}', "H"),
    ('\u{30C}', "v"),
    ('\u{323}', "d"),
    ('\u{327}', "c"),
    ('\u{328}', "k"),
];

/// Las letras que no son otra con una tilde.
const LETTERS: &[(char, &str)] = &[
    ('ß', "ss"),
    ('æ', "ae"),
    ('Æ', "AE"),
    ('œ', "oe"),
    ('Œ', "OE"),
    ('ø', "o"),
    ('Ø', "O"),
    ('ł', "l"),
    ('Ł', "L"),
    ('ı', "i"),
];

/// Un nombre para BibTeX. Lo que no tiene orden, como el cirílico, se queda como está.
pub(crate) fn name(name: &str) -> String {
    name.nfc().map(letter).collect()
}

fn letter(c: char) -> String {
    if let Some((_, command)) = LETTERS.iter().find(|(letter, _)| *letter == c) {
        return format!(r"{{\{command}}}");
    }
    let parts: Vec<char> = [c].into_iter().nfd().collect();
    if let [base, mark] = parts[..]
        && base.is_ascii_alphabetic()
        && is_combining_mark(mark)
        && let Some((_, command)) = MARKS.iter().find(|(known, _)| *known == mark)
    {
        return if command.starts_with(char::is_alphabetic) {
            format!(r"{{\{command}{{{base}}}}}")
        } else {
            format!(r"{{\{command}{base}}}")
        };
    }
    tex(&c.to_string())
}

#[cfg(test)]
mod tests {
    use super::name;

    #[test]
    fn accents_become_commands() {
        for (text, expected) in [
            (
                "Óscar Núñez Agüero",
                r#"{\'O}scar N{\'u}{\~n}ez Ag{\"u}ero"#,
            ),
            ("Conceição França", r"Concei{\c{c}}{\~a}o Fran{\c{c}}a"),
            (
                "Łukasz Šmíd, Ångström",
                r#"{\L}ukasz {\v{S}}m{\'i}d, {\r{A}}ngstr{\"o}m"#,
            ),
            ("A\u{301}ngel", r"{\'A}ngel"),
            ("O'Brien & Hijos", r"O'Brien \& Hijos"),
            // LaTeX no tiene estas letras sin otra codificación.
            ("Иван Nguyễn", "Иван Nguyễn"),
        ] {
            assert_eq!(name(text), expected);
        }
    }
}
