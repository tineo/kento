//! Las referencias de la biblioteca, en los formatos que leen LaTeX, Pandoc, Zotero y otros
//! gestores.

mod accents;
mod apa;
mod bibtex;
mod csl;
mod key;
mod thesis;
mod title;

use std::{borrow::Cow, collections::BTreeSet};

use kento_core::{Contributor, Item, ItemData, ItemId, Store, StoreError};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// Para LaTeX, con BibTeX o con biblatex.
    Bibtex,
    /// Para Pandoc, Zotero y los demás programas que citan con estilos CSL.
    CslJson,
    /// Las citas y la referencia ya escritas en APA, sexta y séptima edición, en JSON. Es lo
    /// que usa el panel de Google Docs.
    Apa,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Exported {
    pub text: String,
    /// Las obras a las que les falta algún dato para citarlas.
    pub incomplete: Vec<ItemId>,
    /// Las obras donde alguien va con su nombre entero, porque hay varias formas de separar
    /// el apellido. También puede ser una institución, y entonces está bien así.
    pub unsplit: Vec<ItemId>,
}

/// Una obra, con la clave que la cita.
struct Reference {
    key: String,
    item: Item,
}

/// Escribe las referencias de esas obras por orden alfabético, para que añadir una no cambie
/// de sitio las demás.
pub fn export(store: &Store, items: &[ItemId], format: Format) -> Result<Exported, StoreError> {
    let mut keys = key::of_library(store)?;
    let mut references = Vec::new();
    let (mut incomplete, mut unsplit) = (Vec::new(), Vec::new());
    for id in items.iter().copied().collect::<BTreeSet<_>>() {
        let found = keys.remove(&id).zip(store.item(id)?);
        let (key, item) = found.ok_or(StoreError::ItemNotFound(id))?;
        if !item.data.missing().is_empty() {
            incomplete.push(id);
        }
        if item.data.authors.iter().any(is_doubtful) {
            unsplit.push(id);
        }
        references.push(Reference { key, item });
    }
    references.sort_by(|a, b| a.key.cmp(&b.key));
    let text = match format {
        Format::Bibtex => {
            let entries: Vec<String> = references.iter().map(bibtex::entry).collect();
            entries.join("\n")
        }
        Format::CslJson => csl::document(&references),
        Format::Apa => apa::document(&references),
    };
    Ok(Exported {
        text,
        incomplete,
        unsplit,
    })
}

/// Cómo se cita a alguien. Si llegó con el nombre entero y solo hay una forma de separar el
/// apellido, se separa; si hay varias, elegir una sería inventar.
fn cited(person: &Contributor) -> Cow<'_, Contributor> {
    match person.possible_splits().as_slice() {
        [only] => Cow::Owned(only.clone()),
        _ => Cow::Borrowed(person),
    }
}

fn is_doubtful(person: &Contributor) -> bool {
    person.possible_splits().len() > 1
}

/// Dónde encontrar la obra, si no tiene DOI.
fn link(data: &ItemData) -> Option<String> {
    if data.doi.is_some() {
        return None;
    }
    let handle = data.handle.as_ref();
    let arxiv = data.arxiv_id.as_ref();
    (data.repository_url.clone())
        .or_else(|| handle.map(|handle| format!("https://hdl.handle.net/{handle}")))
        .or_else(|| arxiv.map(|id| format!("https://arxiv.org/abs/{id}")))
}

/// `es` en `es-PE`.
fn language(data: &ItemData) -> Option<&str> {
    data.language.as_deref()?.split(['-', '_']).next()
}
