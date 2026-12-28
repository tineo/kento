//! Colecciones y etiquetas.

use rusqlite::{Connection, Row, Transaction, params};

use super::{Store, StoreError, items};
use crate::domain::{BlankName, Collection, CollectionId, ItemId, Tag, TagId};

impl Store {
    pub fn create_collection(&mut self, name: &str) -> Result<CollectionId, StoreError> {
        let name = non_blank(name)?;
        self.write(|tx| {
            if id_by_name(tx, "SELECT id, name FROM collections", name)?.is_some() {
                return Err(StoreError::CollectionExists(name.to_owned()));
            }
            tx.execute("INSERT INTO collections (name) VALUES (?1)", [name])?;
            Ok(CollectionId(tx.last_insert_rowid()))
        })
    }

    pub fn collections(&self) -> Result<Vec<Collection>, StoreError> {
        let mut query = self
            .conn
            .prepare_cached("SELECT id, name FROM collections ORDER BY name")?;
        Ok(query
            .query_map([], collection_from_row)?
            .collect::<Result<_, _>>()?)
    }

    /// Borra la colección. Sus items siguen en la biblioteca.
    pub fn delete_collection(&mut self, id: CollectionId) -> Result<(), StoreError> {
        self.write(
            |tx| match tx.execute("DELETE FROM collections WHERE id = ?1", [id])? {
                0 => Err(StoreError::CollectionNotFound(id)),
                _ => Ok(()),
            },
        )
    }

    /// No hace nada si el item ya estaba en la colección.
    pub fn add_to_collection(
        &mut self,
        collection: CollectionId,
        item: ItemId,
    ) -> Result<(), StoreError> {
        self.write(|tx| {
            items::require(tx, item)?;
            let exists: bool = tx.query_row(
                "SELECT EXISTS (SELECT 1 FROM collections WHERE id = ?1)",
                [collection],
                |row| row.get(0),
            )?;
            if !exists {
                return Err(StoreError::CollectionNotFound(collection));
            }
            tx.execute(
                "INSERT INTO collection_items (collection_id, item_id) VALUES (?1, ?2)
                 ON CONFLICT DO NOTHING",
                params![collection, item],
            )?;
            Ok(())
        })
    }

    /// No hace nada si el item no estaba en la colección.
    pub fn remove_from_collection(
        &mut self,
        collection: CollectionId,
        item: ItemId,
    ) -> Result<(), StoreError> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM collection_items WHERE collection_id = ?1 AND item_id = ?2",
                params![collection, item],
            )?;
            Ok(())
        })
    }

    /// Etiqueta el item. La etiqueta se crea la primera vez que se usa, y después
    /// se reconoce aunque cambien las mayúsculas.
    pub fn tag_item(&mut self, item: ItemId, name: &str) -> Result<TagId, StoreError> {
        let name = non_blank(name)?;
        self.write(|tx| {
            items::require(tx, item)?;
            let tag = match id_by_name(tx, "SELECT id, name FROM tags", name)? {
                Some(id) => TagId(id),
                None => {
                    tx.execute("INSERT INTO tags (name) VALUES (?1)", [name])?;
                    TagId(tx.last_insert_rowid())
                }
            };
            tx.execute(
                "INSERT INTO item_tags (item_id, tag_id) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
                params![item, tag],
            )?;
            Ok(tag)
        })
    }

    /// Quita la etiqueta del item. Si nadie más la lleva, desaparece.
    pub fn untag_item(&mut self, item: ItemId, tag: TagId) -> Result<(), StoreError> {
        self.write(|tx| {
            tx.execute(
                "DELETE FROM item_tags WHERE item_id = ?1 AND tag_id = ?2",
                params![item, tag],
            )?;
            delete_unused_tags(tx)?;
            Ok(())
        })
    }

    pub fn tags(&self) -> Result<Vec<Tag>, StoreError> {
        let mut query = self
            .conn
            .prepare_cached("SELECT id, name FROM tags ORDER BY name")?;
        Ok(query
            .query_map([], tag_from_row)?
            .collect::<Result<_, _>>()?)
    }
}

pub(super) fn collections_of(conn: &Connection, item: ItemId) -> rusqlite::Result<Vec<Collection>> {
    conn.prepare_cached(
        "SELECT id, name FROM collections
          WHERE id IN (SELECT collection_id FROM collection_items WHERE item_id = ?1)
          ORDER BY name",
    )?
    .query_map([item], collection_from_row)?
    .collect()
}

pub(super) fn tags_of(conn: &Connection, item: ItemId) -> rusqlite::Result<Vec<Tag>> {
    conn.prepare_cached(
        "SELECT id, name FROM tags
          WHERE id IN (SELECT tag_id FROM item_tags WHERE item_id = ?1)
          ORDER BY name",
    )?
    .query_map([item], tag_from_row)?
    .collect()
}

pub(super) fn delete_unused_tags(tx: &Transaction<'_>) -> rusqlite::Result<()> {
    tx.execute(
        "DELETE FROM tags WHERE id NOT IN (SELECT tag_id FROM item_tags)",
        [],
    )?;
    Ok(())
}

/// Busca un nombre sin distinguir mayúsculas. No basta con el `COLLATE NOCASE` de
/// la columna, que solo conoce ASCII: para él «Ética» y «ética» son distintas.
fn id_by_name(conn: &Connection, all: &str, name: &str) -> rusqlite::Result<Option<i64>> {
    let name = name.to_lowercase();
    let mut query = conn.prepare_cached(all)?;
    let mut rows = query.query([])?;
    while let Some(row) = rows.next()? {
        if row.get::<_, String>("name")?.to_lowercase() == name {
            return row.get("id").map(Some);
        }
    }
    Ok(None)
}

fn non_blank(name: &str) -> Result<&str, BlankName> {
    match name.trim() {
        "" => Err(BlankName),
        name => Ok(name),
    }
}

fn collection_from_row(row: &Row<'_>) -> rusqlite::Result<Collection> {
    Ok(Collection {
        id: row.get("id")?,
        name: row.get("name")?,
    })
}

fn tag_from_row(row: &Row<'_>) -> rusqlite::Result<Tag> {
    Ok(Tag {
        id: row.get("id")?,
        name: row.get("name")?,
    })
}
