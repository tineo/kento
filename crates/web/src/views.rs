//! Lo que se manda a las pantallas, en JSON.

use kento_core::{
    Alternative, Contributor, Field, FieldReview, FileRecord, ItemSummary, ItemType, Library,
    Match, Review, ReviewStatus, SearchHit, SnippetPart, Source, SyncStatus,
};
use serde::Serialize;

/// Cuántos autores se mandan en una lista. Hay artículos con miles.
const AUTHORS_IN_LIST: usize = 3;

#[derive(Serialize)]
pub(crate) struct Work {
    id: i64,
    kind: &'static str,
    confirmed: bool,
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    file_name: Option<String>,
    year: Option<u16>,
    /// Los apellidos de los primeros.
    authors: Vec<String>,
    author_count: usize,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    snippet: Vec<Part>,
}

#[derive(Serialize)]
struct Part {
    text: String,
    matched: bool,
}

impl From<ItemSummary> for Work {
    fn from(item: ItemSummary) -> Self {
        let name = |person: &Contributor| match person {
            Contributor::Person { family, .. } => family.clone(),
            other => other.to_string(),
        };
        Self {
            id: item.id.0,
            kind: item.item_type.label(),
            confirmed: item.review_status == ReviewStatus::Confirmed,
            title: item.title,
            file_name: item.file_name,
            year: item.year,
            authors: item
                .authors
                .iter()
                .take(AUTHORS_IN_LIST)
                .map(name)
                .collect(),
            author_count: item.authors.len(),
            snippet: Vec::new(),
        }
    }
}

impl From<SearchHit> for Work {
    fn from(hit: SearchHit) -> Self {
        let part = |SnippetPart { text, matched }| Part { text, matched };
        Self {
            snippet: hit.snippet.into_iter().map(part).collect(),
            ..hit.item.into()
        }
    }
}

/// Una obra dato a dato.
#[derive(Serialize)]
pub(crate) struct WorkDetail {
    #[serde(flatten)]
    work: Work,
    /// Todos, también los vacíos, para poder rellenarlos.
    fields: Vec<FieldDetail>,
    unsplit_names: Vec<UnsplitName>,
    matches: Vec<PossibleCopy>,
    files: Vec<PdfFile>,
}

#[derive(Serialize)]
struct FieldDetail {
    name: &'static str,
    label: &'static str,
    value: Option<String>,
    /// Vacía si lo escribió una persona.
    sources: Vec<&'static str>,
    alternatives: Vec<OtherValue>,
    /// Si hace falta para poder citar la obra.
    missing: bool,
}

#[derive(Serialize)]
struct OtherValue {
    value: String,
    sources: Vec<&'static str>,
}

#[derive(Serialize)]
struct UnsplitName {
    name: String,
    /// Las formas de separarlo, con el apellido delante.
    options: Vec<String>,
}

#[derive(Serialize)]
pub(crate) struct PossibleCopy {
    work: Work,
    reasons: Vec<String>,
}

#[derive(Serialize)]
struct PdfFile {
    id: i64,
    name: String,
    size: u64,
    /// Si el PDF está en este equipo.
    here: bool,
    backed_up: bool,
    problem: Option<String>,
}

impl WorkDetail {
    pub fn new(review: Review, library: &Library) -> Self {
        let empty = |field| FieldReview {
            field,
            value: None,
            sources: Vec::new(),
            alternatives: Vec::new(),
        };
        let mut known = review.fields;
        let fields = Field::ALL.iter().map(|&field| {
            let position = known.iter().position(|review| review.field == field);
            let review_field = position.map_or_else(|| empty(field), |i| known.swap_remove(i));
            FieldDetail::new(review_field, review.missing.contains(&field))
        });
        Self {
            fields: fields.collect(),
            work: review.item.summary().into(),
            unsplit_names: review
                .unsplit_names
                .into_iter()
                .map(|unsplit| UnsplitName {
                    name: unsplit.name,
                    options: unsplit
                        .options
                        .iter()
                        .map(Contributor::surname_first)
                        .collect(),
                })
                .collect(),
            matches: review.matches.into_iter().map(Into::into).collect(),
            files: review
                .item
                .files
                .into_iter()
                .map(|file| PdfFile::new(file, library))
                .collect(),
        }
    }
}

impl FieldDetail {
    fn new(review: FieldReview, missing: bool) -> Self {
        let other = |Alternative { value, sources }| OtherValue {
            value,
            sources: names(&sources),
        };
        Self {
            name: review.field.as_str(),
            label: review.field.label(),
            value: review.value,
            sources: names(&review.sources),
            alternatives: review.alternatives.into_iter().map(other).collect(),
            missing,
        }
    }
}

fn names(sources: &[Source]) -> Vec<&'static str> {
    sources.iter().map(|source| source.as_str()).collect()
}

impl From<Match> for PossibleCopy {
    fn from(found: Match) -> Self {
        Self {
            work: found.item.into(),
            reasons: found.reasons.iter().map(ToString::to_string).collect(),
        }
    }
}

impl PdfFile {
    fn new(file: FileRecord, library: &Library) -> Self {
        Self {
            id: file.id.0,
            size: file.size_bytes.get(),
            here: library.path_of(&file.relative_path).exists(),
            backed_up: file.sync_status == SyncStatus::Synced,
            problem: file.sync_error,
            name: file.original_name,
        }
    }
}

/// Dos obras que podrían ser la misma.
#[derive(Serialize)]
pub(crate) struct Pair {
    first: Work,
    second: Work,
    reasons: Vec<String>,
}

impl From<(ItemSummary, Match)> for Pair {
    fn from((later, earlier): (ItemSummary, Match)) -> Self {
        let PossibleCopy { work, reasons } = earlier.into();
        Self {
            first: work,
            second: later.into(),
            reasons,
        }
    }
}

/// Lo que no cambia mientras la interfaz está abierta.
#[derive(Serialize)]
pub(crate) struct Info {
    version: &'static str,
    /// Dónde está la biblioteca.
    folder: String,
    kinds: Vec<Kind>,
}

#[derive(Serialize)]
struct Kind {
    name: &'static str,
    label: &'static str,
}

impl Info {
    pub fn new(folder: String) -> Self {
        let kind = |kind: &ItemType| Kind {
            name: kind.as_str(),
            label: kind.label(),
        };
        Self {
            version: env!("CARGO_PKG_VERSION"),
            folder,
            kinds: ItemType::ALL.iter().map(kind).collect(),
        }
    }
}
