//! La base SQLite de la biblioteca.

mod backup;
mod entry;
mod error;
mod files;
mod items;
mod labels;
mod matches;
mod proposals;
mod review;
mod search;
mod sql_types;

use std::{path::Path, time::Duration};

use rusqlite::{Connection, ErrorCode, Transaction, TransactionBehavior};

pub use backup::DatabaseCopy;
pub use entry::{AddEntry, NewEntry};
pub use error::StoreError;
pub use files::AddFile;
pub use items::ItemFilter;
pub use matches::{Match, MatchReason};
pub use review::{Alternative, FieldReview, Review, UnsplitName};
pub use search::{SearchHit, SnippetPart};

/// En orden de aplicación. Una migración publicada ya no se edita: los cambios
/// van en otra nueva.
const MIGRATIONS: &[&str] = &[
    include_str!("../../migrations/0001_init.sql"),
    include_str!("../../migrations/0002_proposals.sql"),
    include_str!("../../migrations/0003_distinct_items.sql"),
    include_str!("../../migrations/0004_database_copy.sql"),
    include_str!("../../migrations/0005_docs_panel.sql"),
];

/// La biblioteca: items, archivos, colecciones, etiquetas y búsqueda.
#[derive(Debug)]
pub struct Store {
    conn: Connection,
}

impl Store {
    /// Abre la base, o la crea si no existe, y la lleva al último esquema.
    pub fn open(db: &Path) -> Result<Self, StoreError> {
        Self::prepare(Connection::open(db)?)
    }

    /// Una base vacía que desaparece al soltarla. Para pruebas.
    pub fn open_in_memory() -> Result<Self, StoreError> {
        Self::prepare(Connection::open_in_memory()?)
    }

    fn prepare(mut conn: Connection) -> Result<Self, StoreError> {
        conn.pragma_update(None, "foreign_keys", true)?;

        // Con WAL se puede leer mientras otro proceso escribe. El modo queda en el
        // archivo, pero cambiarlo exige que nadie más lo use. Si está ocupado no vale
        // la pena esperar: se sigue en el modo que tenga, que también es correcto, y
        // lo intentará la próxima apertura.
        conn.busy_timeout(Duration::ZERO)?;
        match conn.pragma_update(None, "journal_mode", "wal") {
            Err(error) if error.sqlite_error_code() == Some(ErrorCode::DatabaseBusy) => {}
            result => result?,
        }

        conn.busy_timeout(Duration::from_secs(5))?;
        migrate(&mut conn)?;
        Ok(Self { conn })
    }

    /// La llave que llevan los paneles de Google Docs de esta biblioteca.
    pub fn panel_key(&self) -> Result<[u8; 32], StoreError> {
        let key = "SELECT key FROM docs_panel";
        Ok(self.conn.query_row(key, [], |row| row.get(0))?)
    }

    /// Toda escritura pasa por aquí: o se guarda entera, con el índice de
    /// búsqueda al día, o no se guarda nada.
    fn write<T>(
        &mut self,
        change: impl FnOnce(&Transaction<'_>) -> Result<T, StoreError>,
    ) -> Result<T, StoreError> {
        // IMMEDIATE toma el turno de escritura al empezar. Así, lo que `change`
        // comprueba antes de escribir sigue siendo cierto cuando escribe.
        let tx = self
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        let result = change(&tx)?;
        tx.execute("DELETE FROM search_queue", [])?;
        tx.commit()?;
        Ok(result)
    }
}

/// Lleva la base al último esquema, o la deja como estaba si algo falla.
///
/// `user_version` cuenta las migraciones aplicadas. Se lee ya con el turno de
/// escritura: si dos procesos abren a la vez, el segundo espera y encuentra el
/// trabajo hecho en vez de repetirlo.
fn migrate(conn: &mut Connection) -> Result<(), StoreError> {
    // Lo normal es que no haya nada que hacer, y así no se espera a quien esté escribiendo.
    let applied: usize = conn.pragma_query_value(None, "user_version", |row| row.get(0))?;
    if applied == MIGRATIONS.len() {
        return Ok(());
    }
    let tx = conn.transaction_with_behavior(TransactionBehavior::Immediate)?;
    let applied: usize = tx.pragma_query_value(None, "user_version", |row| row.get(0))?;
    let pending = MIGRATIONS.get(applied..).ok_or(StoreError::SchemaTooNew)?;
    if pending.is_empty() {
        return Ok(());
    }
    for migration in pending {
        tx.execute_batch(migration)?;
    }
    tx.pragma_update(None, "user_version", MIGRATIONS.len())?;
    Ok(tx.commit()?)
}

#[cfg(test)]
mod tests {
    use std::error::Error;

    use super::Store;
    use crate::domain::{ItemType, ReviewStatus, Role, Source, SyncStatus};

    /// Las listas cerradas están escritas dos veces, en los enums y en los CHECK.
    #[test]
    fn enums_match_the_lists_in_the_schema() -> Result<(), Box<dyn Error>> {
        let store = Store::open_in_memory()?;
        let allowed = |table: &str, constraint: &str| -> Result<Vec<String>, Box<dyn Error>> {
            let sql: String = store.conn.query_row(
                "SELECT sql FROM sqlite_schema WHERE type = 'table' AND name = ?1",
                [table],
                |row| row.get(0),
            )?;
            let (_, rest) = sql
                .split_once(&format!("CONSTRAINT {constraint} CHECK"))
                .or_else(|| sql.split_once(&format!("CONSTRAINT {constraint}\n")))
                .ok_or("no existe la restricción")?;
            let (list, _) = rest.split_once("))").ok_or("lista sin cerrar")?;
            Ok(list
                .split('\'')
                .skip(1)
                .step_by(2)
                .map(str::to_owned)
                .collect())
        };

        let item_types: Vec<_> = ItemType::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(allowed("items", "items_type")?, item_types);
        let review: Vec<_> = ReviewStatus::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(allowed("items", "items_review_status")?, review);
        let roles: Vec<_> = Role::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(allowed("authors", "authors_role")?, roles);
        let sync: Vec<_> = SyncStatus::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(allowed("files", "files_sync_status")?, sync);
        let sources: Vec<_> = Source::ALL.iter().map(|v| v.as_str()).collect();
        assert_eq!(allowed("proposals", "proposals_source")?, sources);
        Ok(())
    }
}
