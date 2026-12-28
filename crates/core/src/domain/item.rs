use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use super::{
    ArxivId, Collection, Contributor, Doi, FileRecord, Handle, Isbn, Issn, ItemId, PartialDate,
    Tag, text_enum,
};

text_enum!(
    ItemType {
        Article = "article",
        Thesis = "thesis",
        Preprint = "preprint",
        ConferencePaper = "conference_paper",
        Book = "book",
        BookChapter = "book_chapter",
        Report = "report",
        Other = "other",
    }
);

impl ItemType {
    /// Cómo se llama para quien usa la aplicación.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Article => "artículo",
            Self::Thesis => "tesis",
            Self::Preprint => "preprint",
            Self::ConferencePaper => "ponencia",
            Self::Book => "libro",
            Self::BookChapter => "capítulo",
            Self::Report => "informe",
            Self::Other => "otro",
        }
    }
}

text_enum!(
    /// `Draft` es metadata propuesta por la extracción, sin revisar por nadie.
    ReviewStatus {
        Draft = "draft",
        Confirmed = "confirmed",
    }
);

/// Metadata editable de una obra.
///
/// Al guardar, `Store` recorta los textos, y uno en blanco equivale a `None`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ItemData {
    pub item_type: ItemType,
    pub title: Option<String>,
    /// Columna `abstract`, que en Rust es palabra reservada.
    pub abstract_text: Option<String>,
    /// `es`, `en`, `pt`...
    pub language: Option<String>,
    pub date: Option<PartialDate>,
    /// Revista, actas o libro donde apareció.
    pub container_title: Option<String>,
    pub volume: Option<String>,
    pub issue: Option<String>,
    pub pages: Option<String>,
    pub publisher: Option<String>,

    pub doi: Option<Doi>,
    pub arxiv_id: Option<ArxivId>,
    pub handle: Option<Handle>,
    pub isbn: Option<Isbn>,
    pub issn: Option<Issn>,

    // Tesis.
    pub institution: Option<String>,
    pub faculty: Option<String>,
    pub degree: Option<String>,
    pub repository_url: Option<String>,

    /// En el orden en que firman.
    #[serde(default)]
    pub authors: Vec<Contributor>,
    #[serde(default)]
    pub advisors: Vec<Contributor>,
}

impl ItemData {
    /// Una obra de la que solo se sabe el tipo.
    pub const fn new(item_type: ItemType) -> Self {
        Self {
            item_type,
            title: None,
            abstract_text: None,
            language: None,
            date: None,
            container_title: None,
            volume: None,
            issue: None,
            pages: None,
            publisher: None,
            doi: None,
            arxiv_id: None,
            handle: None,
            isbn: None,
            issn: None,
            institution: None,
            faculty: None,
            degree: None,
            repository_url: None,
            authors: Vec::new(),
            advisors: Vec::new(),
        }
    }
}

/// Un item con todo lo que cuelga de él.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub id: ItemId,
    pub review_status: ReviewStatus,
    pub data: ItemData,
    /// Derivada del título; ver [`canonical_key`](super::canonical_key).
    pub canonical_key: Option<String>,
    pub files: Vec<FileRecord>,
    pub collections: Vec<Collection>,
    pub tags: Vec<Tag>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
}

impl Item {
    pub fn summary(&self) -> ItemSummary {
        ItemSummary {
            id: self.id,
            item_type: self.data.item_type,
            review_status: self.review_status,
            title: self.data.title.clone(),
            file_name: match (&self.data.title, self.files.first()) {
                (None, Some(file)) => Some(file.original_name.clone()),
                _ => None,
            },
            year: self.data.date.map(PartialDate::year),
            authors: self.data.authors.clone(),
        }
    }
}

/// Lo justo para mostrar un item en una lista.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ItemSummary {
    pub id: ItemId,
    pub item_type: ItemType,
    pub review_status: ReviewStatus,
    pub title: Option<String>,
    /// Si no tiene título, cómo se llamaba su primer PDF, para poder reconocerlo.
    pub file_name: Option<String>,
    pub year: Option<u16>,
    pub authors: Vec<Contributor>,
}
