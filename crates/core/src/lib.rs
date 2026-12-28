//! Núcleo de Kento: el modelo de la biblioteca y su base SQLite local.
//!
//! [`Store`] es la única vía de acceso a la base. Aquí no hay red ni lectura de
//! PDF; de eso se encargan otros crates, que dependen de este.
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
mod store;

pub use domain::{
    ArxivId, BlankName, Collection, CollectionId, Contributor, Doi, FileId, FileRecord, Handle,
    InvalidDate, InvalidIdentifier, InvalidPath, InvalidSha256, Isbn, Issn, Item, ItemData, ItemId,
    ItemSummary, ItemType, LibraryPath, NewFile, PartialDate, ReviewStatus, Sha256, SyncStatus,
    Tag, TagId, canonical_key,
};
pub use store::{AddFile, ItemFilter, SearchHit, SnippetPart, Store, StoreError};
