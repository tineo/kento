//! La clave con que se cita cada obra: `quispe2021implementacion`.

use std::collections::HashMap;

use kento_core::{Contributor, ItemFilter, ItemId, ItemSummary, Store, StoreError, canonical_key};

use crate::cited;

/// Con lo que empieza un apellido sin ser todavía el apellido.
const PARTICLES: &[&str] = &[
    "da", "das", "de", "del", "della", "den", "der", "di", "do", "dos", "du", "el", "la", "las",
    "le", "los", "van", "von", "y",
];

/// Palabras que no dicen de qué trata un título, en español, portugués e inglés.
const EMPTY_WORDS: &[&str] = &[
    "a", "al", "an", "and", "ante", "ao", "aos", "are", "as", "at", "by", "com", "como", "con",
    "da", "das", "de", "del", "desde", "do", "does", "dos", "e", "el", "em", "en", "entre", "for",
    "from", "how", "in", "into", "is", "la", "las", "lo", "los", "na", "nas", "no", "nos", "o",
    "of", "on", "or", "os", "para", "por", "que", "se", "segun", "sobre", "su", "sus", "the", "to",
    "toward", "towards", "um", "uma", "un", "una", "unas", "unos", "what", "when", "why", "with",
    "y",
];

/// Las claves de toda la biblioteca. Si dos coinciden, la obra más reciente lleva un número:
/// así la clave no depende de con qué otras se exporte.
pub(crate) fn of_library(store: &Store) -> Result<HashMap<ItemId, String>, StoreError> {
    let mut items = store.list_items(&ItemFilter::default())?;
    items.sort_by_key(|item| item.id);
    let mut uses: HashMap<String, usize> = HashMap::new();
    let keys = items.iter().map(|item| {
        let key = key(item);
        let uses = uses.entry(key.clone()).or_default();
        *uses += 1;
        match *uses {
            1 => (item.id, key),
            repeated => (item.id, format!("{key}-{repeated}")),
        }
    });
    Ok(keys.collect())
}

fn key(item: &ItemSummary) -> String {
    let surname = item.authors.first().map(surname);
    let year = item.year.map(|year| year.to_string());
    let word = item.title.as_deref().map(|title| first(title, EMPTY_WORDS));
    let key: String = [surname, year, word].into_iter().flatten().collect();
    if key.is_empty() {
        return format!("obra{}", item.id);
    }
    key
}

fn surname(author: &Contributor) -> String {
    match cited(author).as_ref() {
        Contributor::Person { family, .. } => first(family, PARTICLES),
        whole => first(&whole.to_string(), EMPTY_WORDS),
    }
}

/// La primera palabra que no sea de esas, sin tildes ni signos. LaTeX solo admite claves en
/// ASCII, así que de un título en cirílico no sale nada.
fn first(text: &str, skipped: &[&str]) -> String {
    let words = canonical_key(text).unwrap_or_default();
    let mut words = words
        .split(' ')
        .map(|word| word.chars().filter(char::is_ascii_alphanumeric).collect())
        .filter(|word: &String| !word.is_empty())
        .peekable();
    let only = words.peek().cloned();
    words
        .find(|word| !skipped.contains(&word.as_str()))
        .or(only)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use kento_core::{Contributor, ItemId, ItemSummary, ItemType, ReviewStatus};

    use super::key;

    #[test]
    fn keys_say_who_when_and_what() -> Result<(), Box<dyn Error>> {
        let person = |given, family| Contributor::person(Some(given), family);
        let whole = Contributor::literal;
        for (author, year, title, expected) in [
            (
                Some(person("César", "Quispe Tineo")?),
                Some(2021),
                Some("Implementación de un sistema"),
                "quispe2021implementacion",
            ),
            (
                Some(person("Luis", "de la Cruz")?),
                Some(2020),
                Some("El agua en Puno"),
                "cruz2020agua",
            ),
            (Some(person("Juan", "De La")?), None, None, "de"),
            // Solo se puede separar de una forma.
            (
                Some(whole("Ashish Vaswani")?),
                Some(2017),
                Some("Attention Is All You Need"),
                "vaswani2017attention",
            ),
            (
                Some(whole("Organización Mundial de la Salud")?),
                None,
                Some("¿De qué?"),
                "organizacionde",
            ),
            (None, Some(2020), Some("3D en «la nube»"), "20203d"),
            (
                Some(person("Иван", "Петров")?),
                None,
                Some("Введение"),
                "obra7",
            ),
            (None, None, None, "obra7"),
        ] {
            let item = ItemSummary {
                id: ItemId(7),
                item_type: ItemType::Article,
                review_status: ReviewStatus::Draft,
                title: title.map(str::to_owned),
                file_name: None,
                year,
                authors: author.into_iter().collect(),
            };
            assert_eq!(key(&item), expected);
        }
        Ok(())
    }
}
