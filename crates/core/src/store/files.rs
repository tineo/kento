use rusqlite::{Connection, OptionalExtension, Row, Transaction, params};

use super::{Store, StoreError, items};
use crate::domain::{FileId, FileRecord, ItemId, NewFile, Sha256};

/// Resultado de [`Store::add_file`]. Que un PDF ya esté no es un error: es la
/// respuesta del primer nivel de deduplicación.
#[derive(Debug, Clone, PartialEq, Eq)]
#[expect(
    clippy::large_enum_variant,
    reason = "se devuelve de uno en uno; una caja solo estorbaría al usarlo"
)]
pub enum AddFile {
    Added(FileId),
    /// Ya había un archivo con el mismo contenido, en este item o en otro.
    Duplicate(FileRecord),
}

impl Store {
    pub fn add_file(&mut self, item: ItemId, file: &NewFile) -> Result<AddFile, StoreError> {
        self.write(|tx| {
            items::require(tx, item)?;
            Ok(match with_content(tx, file.sha256)? {
                Some(existing) => AddFile::Duplicate(existing),
                None => AddFile::Added(insert(tx, item, file)?),
            })
        })
    }

    /// El archivo con ese contenido, si ya está en la biblioteca.
    pub fn file_by_sha256(&self, sha256: Sha256) -> Result<Option<FileRecord>, StoreError> {
        Ok(with_content(&self.conn, sha256)?)
    }

    pub fn file(&self, id: FileId) -> Result<FileRecord, StoreError> {
        require(&self.conn, id)
    }

    /// Guarda el texto extraído del PDF, que es lo que se busca además de la
    /// metadata. Reemplaza al que hubiera.
    pub fn set_file_text(&mut self, file: FileId, text: &str) -> Result<(), StoreError> {
        self.write(|tx| {
            require(tx, file)?;
            Ok(set_text(tx, file, text)?)
        })
    }

    /// Quita el archivo de la base y devuelve cómo estaba, para que quien llama
    /// pueda borrar el PDF y decidir qué hacer con su copia en Drive.
    pub fn remove_file(&mut self, file: FileId) -> Result<FileRecord, StoreError> {
        self.write(|tx| {
            let removed = require(tx, file)?;
            tx.execute("DELETE FROM files WHERE id = ?1", [file])?;
            Ok(removed)
        })
    }
}

fn require(conn: &Connection, id: FileId) -> Result<FileRecord, StoreError> {
    conn.query_row("SELECT * FROM files WHERE id = ?1", [id], record_from_row)
        .optional()?
        .ok_or(StoreError::FileNotFound(id))
}

pub(super) fn insert(
    tx: &Transaction<'_>,
    item: ItemId,
    file: &NewFile,
) -> rusqlite::Result<FileId> {
    tx.execute(
        "INSERT INTO files (item_id, sha256, size_bytes, relative_path, original_name)
         VALUES (?1, ?2, ?3, ?4, ?5)",
        params![
            item,
            file.sha256,
            file.size_bytes,
            file.relative_path,
            file.original_name
        ],
    )?;
    Ok(FileId(tx.last_insert_rowid()))
}

pub(super) fn set_text(tx: &Transaction<'_>, file: FileId, text: &str) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO file_texts (file_id, content) VALUES (?1, ?2)
         ON CONFLICT (file_id) DO UPDATE SET content = excluded.content",
        params![file, text],
    )?;
    Ok(())
}

pub(super) fn with_content(
    conn: &Connection,
    sha256: Sha256,
) -> rusqlite::Result<Option<FileRecord>> {
    conn.query_row(
        "SELECT * FROM files WHERE sha256 = ?1",
        [sha256],
        record_from_row,
    )
    .optional()
}

pub(super) fn all(conn: &Connection) -> rusqlite::Result<Vec<FileRecord>> {
    conn.prepare_cached("SELECT * FROM files ORDER BY id")?
        .query_map([], record_from_row)?
        .collect()
}

pub(super) fn of_item(conn: &Connection, item: ItemId) -> rusqlite::Result<Vec<FileRecord>> {
    conn.prepare_cached("SELECT * FROM files WHERE item_id = ?1 ORDER BY id")?
        .query_map([item], record_from_row)?
        .collect()
}

fn record_from_row(row: &Row<'_>) -> rusqlite::Result<FileRecord> {
    Ok(FileRecord {
        id: row.get("id")?,
        item_id: row.get("item_id")?,
        sha256: row.get("sha256")?,
        size_bytes: row.get("size_bytes")?,
        relative_path: row.get("relative_path")?,
        original_name: row.get("original_name")?,
        drive_file_id: row.get("drive_file_id")?,
        drive_uploaded_sha256: row.get("drive_uploaded_sha256")?,
        sync_status: row.get("sync_status")?,
        sync_error: row.get("sync_error")?,
        last_synced_at: row.get("last_synced_at")?,
        created_at: row.get("created_at")?,
    })
}
