//! Nombres de personas e instituciones tal como vienen en una carátula.

use kento_core::Contributor;
use lazy_regex::{regex, regex_is_match};

/// Van en minúscula dentro de un nombre: «Universidad Nacional Mayor de San Marcos».
const PARTICLES: [&str; 22] = [
    "a", "al", "con", "da", "das", "de", "del", "do", "dos", "e", "el", "en", "la", "las", "los",
    "of", "para", "por", "the", "and", "y", "van",
];

/// Lee el nombre de una persona, o nada si el texto no lo parece.
///
/// Solo separa el apellido cuando el propio texto lo marca: con una coma
/// («Quispe Mamani, José») o con mayúsculas («José QUISPE MAMANI»). Si no, deja el
/// nombre entero para que lo separe una persona.
pub fn parse_person(text: &str) -> Option<Contributor> {
    // «M.C.» puede ser un título («Maestro en Ciencias») o unas iniciales.
    let name = [strip_credentials(text), text.trim().to_owned()]
        .into_iter()
        .find(|name| looks_like_a_name(name))?;
    if let Some((family, given)) = name.split_once(',') {
        return Contributor::person(Some(&calm(given)), &calm(family)).ok();
    }
    let words: Vec<&str> = name.split_whitespace().collect();
    // Una palabra en mayúsculas que no sean unas iniciales, como «M.C.».
    let shouts = |word: &&str| is_upper(word) && !word.contains('.') && word.chars().count() > 1;
    if let Some(first) = words.iter().position(shouts)
        && !words.iter().all(|word| is_upper(word))
    {
        let last = words.iter().rposition(shouts).unwrap_or(first);
        let family = calm(&words[first..=last].join(" "));
        let given = [&words[..first], &words[last + 1..]].concat().join(" ");
        // «José QUISPE Mamani» no dice nada claro.
        if first == 0 || last + 1 == words.len() {
            return Contributor::person(Some(&given), &family).ok();
        }
    }
    Contributor::literal(&calm(&name)).ok()
}

/// Quita títulos académicos, ORCID y documentos de identidad.
fn strip_credentials(text: &str) -> String {
    let text = regex!(r"(?i)\(?\s*(?:https?://)?(?:orcid|dni|c[óo]digo|0000-)[^)]*\)?")
        .replace_all(text, " ");
    let text = regex!(
        r"(?ix)^ (?: \s* (?:
            (?: dr | dra | mg | mgtr | mag | msc | ms | ing | lic | phd | prof | profa | bach | br |
                abog | econ | cpc | arq | mtro | mtra | sr | sra | mba | blgo | psic | qf ) \b \.?
          | m\.\s?sc\.? | m\.\s?[ci]\. | m\.\s?en\s?[ci]\. | ph\.\s?d\.? | c\.p\.c\.? | q\.f\.? | m\.b\.a\.?
          | doctora? | mag[íi]ster | maestr[oa] | profesora? | ingenier[oa] | (?:(?:associate|assistant)\s+)?professor
        ) (?: \s* \( [ao] \) \.? )? )+ \s+"
    )
    .replace(&text, "");
    let text = regex!(r"(?i),\s*(?:ph\.?\s?d|m\.?\s?sc|mba|mg|dr|dra)\.?\s*$").replace(&text, "");
    text.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim_matches(|c: char| !c.is_alphanumeric() && c != '.')
        .to_owned()
}

fn looks_like_a_name(text: &str) -> bool {
    let words: Vec<&str> = text.split_whitespace().collect();
    (2..=8).contains(&words.len())
        && text.matches(',').count() <= 1
        && regex_is_match!(r"^[\p{L}\p{M}\s.,'’-]+$", text)
        && is_proper_name(text)
        && !regex_is_match!(
            r"(?i)\b(?:universi|facult|escuela|escola|tesis|tese|thesis|instituto|departamento|jurado|presidente|secretari|miembro|l[íi]nea|investigaci|programa|per[úu]|lima|t[íi]tulo|grado)",
            text
        )
}

/// Todas las palabras empiezan por mayúscula, salvo artículos y preposiciones.
pub fn is_proper_name(text: &str) -> bool {
    text.split_whitespace().all(|word| {
        let word = word.trim_start_matches(|c: char| !c.is_alphanumeric());
        !word.starts_with(char::is_lowercase) || PARTICLES.contains(&word)
    })
}

/// Baja a minúsculas lo que está todo en mayúsculas: «SAN MARCOS» pasa a «San
/// Marcos». Lo demás se queda como está.
pub fn calm(text: &str) -> String {
    let text = text.trim();
    if !is_upper(text) {
        return text.to_owned();
    }
    let words = text.split_whitespace().enumerate().map(|(i, word)| {
        let lower = word.to_lowercase();
        if i > 0 && PARTICLES.contains(&lower.as_str()) {
            return lower;
        }
        // «PÉREZ-LÓPEZ», «O'HIGGINS»: cada parte lleva su mayúscula.
        let mut start = true;
        lower
            .chars()
            .flat_map(|c| {
                let upper = start && c.is_alphabetic();
                start = !c.is_alphanumeric();
                let raised = upper.then(|| c.to_uppercase()).into_iter().flatten();
                raised.chain((!upper).then_some(c))
            })
            .collect()
    });
    words.collect::<Vec<_>>().join(" ")
}

/// Un nombre o un apellido que da un servicio. Algunas revistas los mandan todos en
/// mayúsculas; «JR», en cambio, son unas iniciales.
pub fn calm_field(name: &str) -> String {
    let is_initials = name.split_whitespace().all(|word| word.chars().count() < 4);
    if is_initials {
        name.to_owned()
    } else {
        calm(name)
    }
}

/// Tiene letras y todas son mayúsculas.
fn is_upper(text: &str) -> bool {
    text.contains(char::is_uppercase) && !text.contains(char::is_lowercase)
}

#[cfg(test)]
mod tests {
    use kento_core::{BlankName, Contributor};

    use super::{calm, calm_field, parse_person};

    #[test]
    fn the_family_name_is_split_only_when_it_is_marked() -> Result<(), BlankName> {
        let split = Some(Contributor::person(Some("José Luis"), "Quispe Mamani")?);
        for text in [
            "Quispe Mamani, José Luis",
            "QUISPE MAMANI, JOSÉ LUIS",
            "José Luis QUISPE MAMANI",
            "QUISPE MAMANI José Luis",
            "Dr. José Luis QUISPE MAMANI",
            "Mg. Ing. Quispe Mamani, José Luis (orcid.org/0000-0002-1825-0097)",
            "Bach. José Luis QUISPE MAMANI, Ph.D.",
        ] {
            assert_eq!(parse_person(text), split, "{text}");
        }
        for (text, name) in [
            ("José Luis Quispe Mamani", "José Luis Quispe Mamani"),
            ("JOSÉ LUIS QUISPE DE LA CRUZ", "José Luis Quispe de la Cruz"),
            (
                "Dra. María del Carmen O'Higgins",
                "María del Carmen O'Higgins",
            ),
            ("J. L. Quispe", "J. L. Quispe"),
            ("M.C. Juan Quispe", "Juan Quispe"),
            ("M.C. Escher", "M.C. Escher"),
        ] {
            assert_eq!(
                parse_person(text),
                Some(Contributor::literal(name)?),
                "{text}"
            );
        }
        Ok(())
    }

    #[test]
    fn other_cover_lines_are_not_people() {
        for text in [
            "",
            "Quispe",
            "Lima - Perú",
            "2021",
            "Universidad Nacional Mayor de San Marcos",
            "Escuela Profesional de Ingeniería",
            "Impacto de la minería en el agua",
            "Línea de investigación:",
            "Presidente del Jurado",
        ] {
            assert_eq!(parse_person(text), None, "{text}");
        }
    }

    #[test]
    fn shouting_is_calmed_down() {
        for (loud, calmed) in [
            (
                "UNIVERSIDAD NACIONAL MAYOR DE SAN MARCOS",
                "Universidad Nacional Mayor de San Marcos",
            ),
            (
                "FACULTAD DE INGENIERÍA DE SISTEMAS E INFORMÁTICA",
                "Facultad de Ingeniería de Sistemas e Informática",
            ),
            ("PÉREZ-LÓPEZ", "Pérez-López"),
            ("Ingeniero de Minas", "Ingeniero de Minas"),
            ("LA MOLINA", "La Molina"),
        ] {
            assert_eq!(calm(loud), calmed);
        }
        for (loud, calmed) in [
            ("SAYGIN", "Saygin"),
            ("QUISPE DE LA CRUZ", "Quispe de la Cruz"),
            ("JR", "JR"),
            ("J. R.", "J. R."),
            ("De Marchis", "De Marchis"),
        ] {
            assert_eq!(calm_field(loud), calmed);
        }
    }
}
