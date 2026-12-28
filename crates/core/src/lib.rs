//! Núcleo de Kento: el modelo de la biblioteca y su base SQLite local.
//!
//! [`Library`] es una biblioteca en disco: la base más las copias de los PDF. Aquí
//! no hay red ni lectura de PDF; de eso se encarga quien implementa [`Extractor`].
//! [`Store`] es la única vía de acceso a la base:
//!
//! ```
//! use kento_core::{Contributor, ItemData, ItemType, Store};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let mut store = Store::open_in_memory()?;
//! let id = store.create_item(&ItemData {
//!     title: Some("Minería informal en Puno".into()),
//!     authors: vec![Contributor::person(Some("José"), "Quispe Mamani")?],
//!     ..ItemData::new(ItemType::Thesis)
//! })?;
//!
//! let hits = store.search("quispe mineria", 10)?;
//! assert_eq!(hits[0].item.id, id);
//! # Ok(())
//! # }
//! ```

mod domain;
mod extract;
mod library;
mod store;

pub use domain::{
    ArxivId, BlankName, Collection, CollectionId, Contributor, Doi, Field, FileId, FileRecord,
    Handle, InvalidDate, InvalidIdentifier, InvalidPath, InvalidSha256, InvalidValue, Isbn, Issn,
    Item, ItemData, ItemId, ItemSummary, ItemType, LibraryPath, NewFile, PartialDate, Proposal,
    ReviewStatus, Sha256, Source, SyncStatus, Tag, TagId, canonical_key,
};
pub use extract::{Extraction, Extractor, ExtractorError};
pub use library::{Ingested, Library, LibraryError, Refreshed};
pub use store::{
    AddEntry, AddFile, Alternative, DatabaseCopy, FieldReview, ItemFilter, Match, MatchReason,
    NewEntry, Review, SearchHit, SnippetPart, Store, StoreError, UnsplitName,
};
