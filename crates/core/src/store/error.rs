use crate::domain::{BlankName, CollectionId, Field, FileId, InvalidValue, ItemId, Source};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StoreError {
    #[error("no existe la obra {0}")]
    ItemNotFound(ItemId),
    #[error("no existe el archivo {0}")]
    FileNotFound(FileId),
    #[error("no existe la colección {0}")]
    CollectionNotFound(CollectionId),
    #[error("ya existe la colección «{0}»")]
    CollectionExists(String),
    #[error("la obra {item} todavía tiene archivos ({files})")]
    ItemHasFiles { item: ItemId, files: u32 },
    #[error("la obra {0} se está comparando consigo misma")]
    SameItem(ItemId),
    #[error("la obra {0} no puede quedar confirmada sin título")]
    MissingTitle(ItemId),
    #[error("{} no propuso «{}» para la obra {item}", by.as_str(), field.as_str())]
    NoProposal {
        item: ItemId,
        field: Field,
        by: Source,
    },
    #[error(transparent)]
    BlankName(#[from] BlankName),
    #[error(transparent)]
    InvalidValue(#[from] InvalidValue),
    #[error("la base pertenece a una versión más nueva de Kento")]
    SchemaTooNew,
    #[error("error de SQLite")]
    Sqlite(#[from] rusqlite::Error),
}
