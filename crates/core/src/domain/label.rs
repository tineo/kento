use super::{CollectionId, TagId};

/// Carpeta de items creada por el usuario. Un item puede estar en varias.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Collection {
    pub id: CollectionId,
    pub name: String,
}

/// Etiqueta libre. Existe mientras algún item la lleve.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tag {
    pub id: TagId,
    pub name: String,
}
