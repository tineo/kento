use crate::domain::{BlankName, CollectionId, FileId, ItemId};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum StoreError {
    #[error("no existe el item {0}")]
    ItemNotFound(ItemId),
    #[error("no existe el archivo {0}")]
    FileNotFound(FileId),
    #[error("no existe la colección {0}")]
    CollectionNotFound(CollectionId),
    #[error("ya existe la colección «{0}»")]
    CollectionExists(String),
    #[error("el item {item} todavía tiene archivos ({files})")]
    ItemHasFiles { item: ItemId, files: u32 },
    #[error(transparent)]
    BlankName(#[from] BlankName),
    #[error("la base pertenece a una versión más nueva de Kento")]
    SchemaTooNew,
    #[error("error de SQLite")]
    Sqlite(#[from] rusqlite::Error),
}
