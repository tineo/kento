//! Los títulos en BibTeX. Muchos estilos los pasan a minúsculas, y lo que va entre llaves se
//! salva: las siglas y los nombres propios.

use std::ops::Range;

use crate::bibtex::tex;

/// Palabras largas que en inglés van en minúscula aunque el título lleve mayúsculas.
const LOWERCASE_ANYWAY: &[&str] = &[
    "about",
    "above",
    "across",
    "after",
    "against",
    "along",
    "among",
    "around",
    "before",
    "behind",
    "below",
    "between",
    "beyond",
    "during",
    "inside",
    "through",
    "throughout",
    "toward",
    "towards",
    "under",
    "until",
    "versus",
    "within",
    "without",
];

/// Escribe un título para LaTeX, con llaves en lo que debe conservar sus mayúsculas.
pub(crate) fn protect(title: &str, language: Option<&str>) -> String {
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    // Entero en mayúsculas, como en muchas carátulas: no se sabe cuáles sobran.
    if !title.contains(char::is_lowercase) {
        return format!("{{{}}}", tex(&title));
    }
    let words = words(&title);
    let is_title_case =
        language.is_none_or(|language| language == "en") && is_title_case(&title, &words);
    let mut protected = String::new();
    let mut written = 0;
    for word in words {
        let text = &title[word.clone()];
        protected.push_str(&tex(&title[written..word.start]));
        if must_keep_case(text, is_start(&title, word.start), is_title_case) {
            protected.push_str(&format!("{{{}}}", tex(text)));
        } else {
            protected.push_str(&tex(text));
        }
        written = word.end;
    }
    protected.push_str(&tex(&title[written..]));
    protected
}

/// Dónde está cada palabra. «E.I.R.L» y «D'Alembert» son una sola.
fn words(text: &str) -> Vec<Range<usize>> {
    let mut words = Vec::new();
    let mut start = None;
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let next = chars.peek().map(|&(_, next)| next);
        let joins = matches!(c, '.' | '\'' | '’') && next.is_some_and(char::is_alphanumeric);
        match start {
            None if c.is_alphanumeric() => start = Some(at),
            Some(from) if !c.is_alphanumeric() && !joins => {
                words.push(from..at);
                start = None;
            }
            _ => {}
        }
    }
    words.extend(start.map(|from| from..text.len()));
    words
}

/// Donde los estilos ya respetan la mayúscula: al principio y después de dos puntos.
fn is_start(title: &str, at: usize) -> bool {
    at == 0 || title[..at].ends_with(": ")
}

fn must_keep_case(word: &str, is_start: bool, is_title_case: bool) -> bool {
    let mut letters = word.chars();
    let is_capitalized = letters.next().is_some_and(char::is_uppercase);
    let is_letter = letters.as_str().is_empty();
    // Siglas y marcas: «BERT», «mRNA», «3D».
    if letters.any(char::is_uppercase) {
        return true;
    }
    // Si todo el título lleva mayúsculas, solo se salvan letras sueltas: «vitamin C».
    is_capitalized && !is_start && (!is_title_case || (is_letter && word != "A"))
}

/// Si es un título con Mayúscula en Cada Palabra, como se usa en inglés: ahí no señalan
/// nombres propios, y cada estilo decide qué hacer con ellas.
fn is_title_case(title: &str, words: &[Range<usize>]) -> bool {
    let mut capitalized = 0;
    for word in words {
        let text = &title[word.clone()];
        // Lo que sigue a un guion va de las dos formas: «Pre-training», «Low-Rank».
        if is_start(title, word.start) || title[..word.start].ends_with('-') {
            continue;
        }
        let length = text.chars().count();
        if text.starts_with(char::is_uppercase) {
            capitalized += usize::from(length > 1);
        } else if text.starts_with(char::is_lowercase)
            && length >= 5
            && !LOWERCASE_ANYWAY.contains(&text)
        {
            return false;
        }
    }
    capitalized >= 2
}

#[cfg(test)]
mod tests {
    use super::protect;

    #[test]
    fn names_and_acronyms_keep_their_capitals() {
        for (language, title, expected) in [
            (
                Some("es"),
                "Control de inventarios en una empresa de Lima, 2021",
                "Control de inventarios en una empresa de {Lima}, 2021",
            ),
            (
                Some("es"),
                "Historia de San Marcos",
                "Historia de {San} {Marcos}",
            ),
            (
                Some("es"),
                "¿Cómo influye ChatGPT?  Un estudio en Puno",
                "¿{Cómo} influye {ChatGPT}? {Un} estudio en {Puno}",
            ),
            (
                Some("es"),
                "Costos & ventas en Santa Rosa E.I.R.L.: Informe",
                r"Costos \& ventas en {Santa} {Rosa} {E.I.R.L}.: Informe",
            ),
            (
                Some("en"),
                "Deep learning for Peruvian Sign Language",
                "Deep learning for {Peruvian} {Sign} {Language}",
            ),
            (None, "Agua en Puno", "Agua en {Puno}"),
            (
                None,
                "Emisiones de CO₂",
                r"Emisiones de {CO\textsubscript{2}}",
            ),
        ] {
            assert_eq!(protect(title, language), expected);
        }
    }

    #[test]
    fn capitals_in_every_word_are_left_to_the_style() {
        for (language, title, expected) in [
            (
                None,
                "Attention Is All You Need",
                "Attention Is All You Need",
            ),
            (
                Some("en"),
                "BERT: Pre-training of Deep Bidirectional Transformers",
                "{BERT}: Pre-training of Deep Bidirectional Transformers",
            ),
            (
                Some("en"),
                "Learning to Forecast River Flow Without Low-Cost 3D Sensors",
                "Learning to Forecast River Flow Without Low-Cost {3D} Sensors",
            ),
            (
                None,
                "The Role of Vitamin C between Meals: A Survey",
                "The Role of Vitamin {C} between Meals: A Survey",
            ),
        ] {
            assert_eq!(protect(title, language), expected);
        }
    }

    #[test]
    fn a_title_all_in_capitals_stays_as_it_is() {
        let title = "MODELADO DEL RÍO LERMA";
        assert_eq!(protect(title, Some("es")), "{MODELADO DEL RÍO LERMA}");
    }
}
