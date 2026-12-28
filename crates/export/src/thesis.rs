//! De qué clase es una tesis, según el grado al que opta.

use kento_core::{ItemData, canonical_key};

use crate::language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Level {
    /// Título profesional, licenciatura o bachillerato.
    Undergraduate,
    Master,
    Doctorate,
    Unknown,
}

pub(crate) fn level(data: &ItemData) -> Level {
    let Some(degree) = data.degree.as_deref().and_then(canonical_key) else {
        return Level::Unknown;
    };
    let mentions = |beginnings: &[&str]| {
        let mut words = degree.split(' ');
        words.any(|word| beginnings.iter().any(|start| word.starts_with(start)))
    };
    if mentions(&["doctor", "doutor", "phd"]) || degree.contains("ph d") {
        Level::Doctorate
    } else if mentions(&["magister", "maestr", "master", "mestr"]) {
        Level::Master
    } else if mentions(&["especiali"]) {
        Level::Unknown
    } else {
        // Los títulos profesionales se nombran por la profesión: «Ingeniero de Sistemas».
        Level::Undergraduate
    }
}

/// Cómo se llama en una bibliografía, en el idioma de la tesis.
pub(crate) fn name(data: &ItemData) -> &'static str {
    name_in(language(data), level(data))
}

/// Cómo se llama en ese idioma, o en español.
pub(crate) fn name_in(language: Option<&str>, level: Level) -> &'static str {
    match (language, level) {
        (Some("en"), Level::Undergraduate) => "Bachelor's thesis",
        (Some("en"), Level::Master) => "Master's thesis",
        (Some("en"), Level::Doctorate) => "Doctoral dissertation",
        (Some("en"), Level::Unknown) => "Thesis",
        (Some("pt"), Level::Undergraduate) => "Trabalho de conclusão de curso",
        (Some("pt"), Level::Master) => "Dissertação de mestrado",
        (Some("pt"), Level::Doctorate) => "Tese de doutorado",
        (Some("pt"), Level::Unknown) => "Tese",
        (_, Level::Undergraduate) => "Tesis de pregrado",
        (_, Level::Master) => "Tesis de maestría",
        (_, Level::Doctorate) => "Tesis doctoral",
        (_, Level::Unknown) => "Tesis",
    }
}

#[cfg(test)]
mod tests {
    use kento_core::{ItemData, ItemType};

    use super::name;

    #[test]
    fn a_thesis_is_named_after_its_degree() {
        for (language, degree, expected) in [
            (
                Some("es"),
                Some("Ingeniero de Sistemas"),
                "Tesis de pregrado",
            ),
            (
                Some("es-PE"),
                Some("Licenciada en Educación"),
                "Tesis de pregrado",
            ),
            (None, Some("MAGÍSTER EN GESTIÓN"), "Tesis de maestría"),
            (Some("es"), Some("Maestro en Ciencias"), "Tesis de maestría"),
            (Some("es"), Some("Doctora en Derecho"), "Tesis doctoral"),
            (Some("es"), Some("Especialista en Pediatría"), "Tesis"),
            (Some("es"), None, "Tesis"),
            (
                Some("pt"),
                Some("Mestre em Geografia"),
                "Dissertação de mestrado",
            ),
            (Some("pt"), Some("Doutorado"), "Tese de doutorado"),
            (
                Some("en"),
                Some("Doctor of Philosophy"),
                "Doctoral dissertation",
            ),
            (
                Some("en"),
                Some("Ph.D. in Physics"),
                "Doctoral dissertation",
            ),
            (Some("en"), Some("Master of Science"), "Master's thesis"),
        ] {
            let data = ItemData {
                language: language.map(str::to_owned),
                degree: degree.map(str::to_owned),
                ..ItemData::new(ItemType::Thesis)
            };
            assert_eq!(name(&data), expected, "{degree:?}");
        }
    }
}
