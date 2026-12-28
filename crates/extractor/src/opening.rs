//! El comienzo de un PDF, preparado para comprobar de qué obra es.

use std::collections::HashSet;

use kento_core::canonical_key;
use lazy_regex::regex;

use crate::text::squash;

/// Un repositorio puede anteponer una o dos páginas suyas.
const PAGES: usize = 3;

/// Un título más corto que esto aparece en cualquier texto por casualidad.
const SHORT_TITLE: usize = 10;

#[derive(Debug)]
pub struct Opening {
    text: String,
    lines: HashSet<String>,
    first_page_words: HashSet<String>,
}

impl Opening {
    pub fn new(pages: &[String]) -> Self {
        let pages = &pages[..pages.len().min(PAGES)];
        let first_page = pages
            .first()
            .and_then(|page| canonical_key(page))
            .unwrap_or_default();
        Self {
            text: pages.iter().map(|page| squash(page)).collect(),
            lines: pages
                .iter()
                .flat_map(|page| page.lines())
                .map(squash)
                .collect(),
            first_page_words: first_page.split(' ').map(str::to_owned).collect(),
        }
    }

    /// Si el PDF es la obra de ese título. Un DOI impreso en la primera página puede
    /// ser de un trabajo citado, y solo el título lo aclara.
    pub fn shows(&self, title: &str) -> bool {
        // En un PDF escaneado no hay con qué comparar. El identificador salió entonces
        // de la metadata del archivo, que la pone la editorial.
        if self.text.is_empty() {
            return true;
        }
        // En arXiv los títulos llevan LaTeX: «$\mathcal{N}=4$ super Yang-Mills».
        let title = regex!(r"\\[A-Za-z]+").replace_all(title, "");
        let key = squash(&title);
        if key.chars().count() < SHORT_TITLE {
            return !key.is_empty() && self.lines.contains(&key);
        }
        self.text.contains(&key) || self.has_nearly_all_words(&title)
    }

    /// Una fórmula o una letra griega se leen distinto en el PDF y rompen la
    /// comparación exacta. El resto de las palabras tiene que estar.
    fn has_nearly_all_words(&self, title: &str) -> bool {
        let key = canonical_key(title).unwrap_or_default();
        let words: Vec<&str> = key
            .split(' ')
            .filter(|word| word.chars().count() >= 3)
            .collect();
        let present = words
            .iter()
            .filter(|word| self.first_page_words.contains(**word))
            .count();
        words.len() >= 4 && present * 10 >= words.len() * 9
    }
}

#[cfg(test)]
mod tests {
    use super::Opening;

    fn opening(pages: &[&str]) -> Opening {
        Opening::new(
            &pages
                .iter()
                .map(|page| (*page).to_owned())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn the_title_is_recognised_however_it_is_printed() {
        let pdf = opening(&[
            "Repositorio institucional",
            "MINERÍA INFOR-\nMAL  EN PUNO:\nel agua\n\nN = 4 super Yang-Mills",
        ]);
        for title in [
            "Minería informal en Puno",
            "Minería informal en Puno: el agua",
            "$\\mathcal{N}=4$ super Yang-Mills",
        ] {
            assert!(pdf.shows(title), "{title}");
        }
        assert!(!pdf.shows("Minería informal en Cusco"));
    }

    #[test]
    fn a_formula_does_not_get_in_the_way() {
        let pdf = opening(&["Search for the rare decays b→μμ with the full data set\nAbstract"]);
        assert!(pdf.shows("Search for the rare decays B0s → mu+ mu- with the full data set"));
        assert!(!pdf.shows("Search for the rare decays of the Higgs boson into muons"));
        // Las palabras solo cuentan en la primera página: más allá todo se parece.
        let pdf = opening(&[
            "Otro título",
            "Search for the rare decays with the full data set of LHCb",
        ]);
        assert!(!pdf.shows("Search for rare LHCb decays in the full data set"));
    }

    #[test]
    fn a_short_title_needs_its_own_line() {
        assert!(opening(&["Nature 521\nCats\nJane Doe"]).shows("Cats"));
        assert!(!opening(&["A study of cats and dogs"]).shows("Cats"));
        assert!(!opening(&["texto"]).shows(""));
    }

    #[test]
    fn a_scanned_pdf_cannot_contradict_anyone() {
        assert!(opening(&["", " \n"]).shows("Cualquier título"));
    }
}
