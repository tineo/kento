//! Los tipos de la biblioteca, sin SQL.
//!
//! Los que tienen reglas (`Doi`, `PartialDate`, `Contributor`...) solo se pueden
//! construir ya válidos. Son reglas al menos tan estrictas como los CHECK de la
//! base, para que lo que se construye siempre se pueda guardar.

mod canonical_key;
mod contributor;
mod date;
mod field;
mod file;
mod identifiers;
mod item;
mod label;
mod proposal;

pub use canonical_key::canonical_key;
pub(crate) use contributor::Role;
pub use contributor::{BlankName, Contributor};
pub use date::{InvalidDate, PartialDate};
pub use field::{Field, InvalidValue};
pub use file::{FileRecord, InvalidPath, InvalidSha256, LibraryPath, NewFile, Sha256, SyncStatus};
pub use identifiers::{ArxivId, Doi, Handle, InvalidIdentifier, Isbn, Issn};
pub use item::{Item, ItemData, ItemSummary, ItemType, ReviewStatus};
pub use label::{Collection, Tag};
pub use proposal::{Proposal, Source};

/// Claves primarias. Cada tabla tiene su tipo para no confundir unas con otras.
macro_rules! row_ids {
    ($($name:ident),+) => {$(
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub i64);

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                self.0.fmt(f)
            }
        }
    )+};
}

row_ids!(ItemId, FileId, CollectionId, TagId);

/// Enum que se guarda como texto. El texto se escribe aparte del nombre de la
/// variante para que renombrarla no cambie lo que ya está en la base.
macro_rules! text_enum {
    ($(#[$meta:meta])* $name:ident { $($variant:ident = $text:literal),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(
            Debug,
            Clone,
            Copy,
            PartialEq,
            Eq,
            PartialOrd,
            Ord,
            Hash,
            serde::Serialize,
            serde::Deserialize,
        )]
        pub enum $name {
            $(#[serde(rename = $text)] $variant),+
        }

        impl $name {
            pub const ALL: &[Self] = &[$(Self::$variant),+];

            pub const fn as_str(self) -> &'static str {
                match self {
                    $(Self::$variant => $text),+
                }
            }

            pub fn parse(text: &str) -> Option<Self> {
                Self::ALL.iter().copied().find(|value| value.as_str() == text)
            }
        }
    };
}

use text_enum;
