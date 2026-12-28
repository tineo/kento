//! El idioma de un texto, por sus palabras más comunes.

/// Artículos, preposiciones y conjunciones que distinguen a cada idioma. Las que
/// comparten español y portugués («de», «que», «para») no ayudan y no están.
const COMMON_WORDS: [(&str, &[&str]); 3] = [
    (
        "es",
        &[
            "el", "la", "los", "las", "del", "y", "en", "una", "con", "por", "al", "su", "es",
        ],
    ),
    (
        "en",
        &[
            "the", "of", "and", "in", "to", "is", "for", "that", "with", "by", "are", "this",
        ],
    ),
    (
        "pt",
        &[
            "o", "os", "da", "do", "das", "dos", "e", "em", "um", "uma", "com", "não", "ao", "na",
            "no",
        ],
    ),
];

/// Código del idioma, o nada si no está claro o es otro distinto de estos tres.
pub fn detect(text: &str) -> Option<&'static str> {
    let words: Vec<String> = text
        .split(|c: char| !c.is_alphabetic())
        .filter(|word| !word.is_empty())
        .map(str::to_lowercase)
        .collect();
    let mut counts = COMMON_WORDS.map(|(language, common)| {
        let count = words
            .iter()
            .filter(|word| common.contains(&word.as_str()))
            .count();
        (count, language)
    });
    counts.sort_unstable();
    let [_, (second, _), (first, language)] = counts;
    // En texto corrido son una de cada cinco palabras; en otro idioma, casi ninguna.
    let is_clear = first >= 5 && first * 10 >= words.len() && first * 2 >= second * 3;
    is_clear.then_some(language)
}

#[cfg(test)]
mod tests {
    use super::detect;

    #[test]
    fn tells_the_three_languages_apart() {
        let es = "El presente trabajo estudia el impacto de la minería informal en la calidad del \
                  agua de los ríos, y propone una serie de medidas para las comunidades.";
        let pt = "O presente trabalho estuda o impacto da mineração informal na qualidade da água \
                  dos rios, e propõe uma série de medidas para as comunidades com o apoio do Estado.";
        let en = "This work studies the impact of informal mining on the quality of the water in \
                  rivers, and proposes a set of measures for the communities.";
        assert_eq!(detect(es), Some("es"));
        assert_eq!(detect(pt), Some("pt"));
        assert_eq!(detect(en), Some("en"));
    }

    #[test]
    fn says_nothing_when_unsure() {
        let de = "Die vorliegende Arbeit untersucht die Auswirkungen des informellen Bergbaus auf \
                  die Qualität des Wassers und schlägt eine Reihe von Maßnahmen vor.";
        let mixed = "El agua de los ríos y la calidad del suelo en la región. \
                     The water of the rivers and the quality of the soil in the region.";
        for text in ["", "Minería informal", "12 34 56", de, mixed] {
            assert_eq!(detect(text), None, "{text:?}");
        }
    }
}
