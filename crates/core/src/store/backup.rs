//! El estado del respaldo en Drive y la copia de la base. Aquí no hay red.
//!
//! Los archivos se nombran por su contenido y no por su fila: mientras se sube uno, otro
//! proceso puede quitarlo de la biblioteca y dar su número de fila a otro distinto.

use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use super::{Store, StoreError, files};
use crate::domain::{FileRecord, Sha256};

/// La copia de la base que esta biblioteca mantiene en Drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DatabaseCopy {
    pub drive_file_id: String,
    /// Lo último que se subió, o nada si la subida no llegó a confirmarse. Si en Drive hay
    /// otra cosa, la puso otro equipo.
    pub uploaded: Option<Sha256>,
}

impl Store {
    pub fn files(&self) -> Result<Vec<FileRecord>, StoreError> {
        Ok(files::all(&self.conn)?)
    }

    /// Anota que se va a subir ese contenido, y devuelve con qué id: `new_id`, o el que ya
    /// tuviera si un intento anterior se cortó. Repetir una subida con el mismo id no crea
    /// otra copia. `None` si ya no hace falta subirlo.
    pub fn start_upload(
        &mut self,
        content: Sha256,
        new_id: &str,
    ) -> Result<Option<String>, StoreError> {
        self.write(|tx| {
            let file = files::with_content(tx, content)?;
            let Some(file) = file.filter(FileRecord::needs_upload) else {
                return Ok(None);
            };
            // Un id con el que ya se subió algo no sirve para otra subida.
            if let (Some(id), None) = (file.drive_file_id, file.drive_uploaded_sha256) {
                return Ok(Some(id));
            }
            tx.execute(
                "UPDATE files
                    SET drive_file_id = ?2, drive_uploaded_sha256 = NULL, last_synced_at = NULL,
                        sync_status = 'pending', sync_error = NULL
                  WHERE sha256 = ?1",
                params![content, new_id],
            )?;
            Ok(Some(new_id.to_owned()))
        })
    }

    /// Anota que Drive tiene cada contenido, y con qué id. Lo que ya no esté en la
    /// biblioteca se ignora.
    pub fn mark_synced(&mut self, in_drive: &[(Sha256, String)]) -> Result<(), StoreError> {
        self.write(|tx| {
            for (content, id) in in_drive {
                // Si alguien cambió ese archivo en Drive, puede constar a nombre de otro.
                tx.execute(
                    "UPDATE files
                        SET drive_file_id = NULL, drive_uploaded_sha256 = NULL,
                            last_synced_at = NULL, sync_status = 'pending', sync_error = NULL
                      WHERE drive_file_id = ?2 AND sha256 <> ?1",
                    params![content, id],
                )?;
                tx.execute(
                    "UPDATE files
                        SET drive_file_id = ?2, drive_uploaded_sha256 = ?1,
                            last_synced_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now'),
                            sync_status = 'synced', sync_error = NULL
                      WHERE sha256 = ?1",
                    params![content, id],
                )?;
            }
            Ok(())
        })
    }

    /// Anota que Drive ya no tiene esos contenidos, y que hay que volver a subirlos.
    pub fn mark_lost(&mut self, contents: &[Sha256]) -> Result<(), StoreError> {
        self.write(|tx| {
            for content in contents {
                tx.execute(
                    "UPDATE files
                        SET drive_file_id = NULL, drive_uploaded_sha256 = NULL,
                            last_synced_at = NULL, sync_status = 'pending', sync_error = NULL
                      WHERE sha256 = ?1",
                    [content],
                )?;
            }
            Ok(())
        })
    }

    /// Anota por qué no se pudo subir un archivo. Se volverá a intentar.
    pub fn mark_sync_error(&mut self, content: Sha256, error: &str) -> Result<(), StoreError> {
        self.write(|tx| {
            tx.execute(
                "UPDATE files SET sync_status = 'error', sync_error = ?2 WHERE sha256 = ?1",
                params![content, error],
            )?;
            Ok(())
        })
    }

    pub fn database_copy(&self) -> Result<Option<DatabaseCopy>, StoreError> {
        let copy = self.conn.query_row(
            "SELECT drive_file_id, uploaded_sha256 FROM database_copy",
            [],
            |row| {
                Ok(DatabaseCopy {
                    drive_file_id: row.get(0)?,
                    uploaded: row.get(1)?,
                })
            },
        );
        Ok(copy.optional()?)
    }

    pub fn set_database_copy(&mut self, copy: &DatabaseCopy) -> Result<(), StoreError> {
        self.write(|tx| {
            tx.execute(
                "INSERT OR REPLACE INTO database_copy (row, drive_file_id, uploaded_sha256)
                 VALUES (1, ?1, ?2)",
                params![copy.drive_file_id, copy.uploaded],
            )?;
            Ok(())
        })
    }

    /// Escribe en `to`, que no debe existir, una copia de la base para respaldarla.
    ///
    /// Lleva solo lo que no se puede volver a averiguar: el índice de búsqueda va vacío, y
    /// no dice qué hay en Drive. Así ocupa la tercera parte, y mientras la biblioteca no
    /// cambie, todas sus copias son idénticas, también si se restaura en otro equipo.
    pub fn snapshot(&self, to: &Path) -> Result<(), StoreError> {
        let path = to
            .to_str()
            .ok_or_else(|| rusqlite::Error::InvalidPath(to.to_owned()))?;
        self.conn.execute("VACUUM INTO ?1", [path])?;

        let copy = Connection::open(to)?;
        let index: String = copy.query_row(
            "SELECT sql FROM sqlite_schema WHERE name = 'items_fts'",
            [],
            |row| row.get(0),
        )?;
        copy.execute_batch(&format!(
            "BEGIN;
             DROP TABLE items_fts;
             {index};
             DELETE FROM database_copy;
             UPDATE files
                SET drive_file_id = NULL, drive_uploaded_sha256 = NULL, last_synced_at = NULL,
                    sync_status = 'pending', sync_error = NULL;
             COMMIT;
             VACUUM;
             PRAGMA schema_version = 1;"
        ))?;
        Ok(())
    }

    /// Rellena el índice de búsqueda, que en una copia va vacío.
    pub(crate) fn rebuild_search(&mut self) -> Result<(), StoreError> {
        self.write(|tx| {
            tx.execute(
                "INSERT OR IGNORE INTO search_queue SELECT id FROM items",
                [],
            )?;
            Ok(())
        })
    }
}
