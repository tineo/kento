use rusqlite::{Connection, Transaction, params, types::Type};

use super::{Store, StoreError};
use crate::domain::{ItemId, Proposal};

impl Store {
    /// Lo que dijo cada fuente al dar de alta el item, la más fiable primero.
    pub fn proposals(&self, item: ItemId) -> Result<Vec<Proposal>, StoreError> {
        Ok(load(&self.conn, item)?)
    }
}

pub(super) fn load(conn: &Connection, item: ItemId) -> rusqlite::Result<Vec<Proposal>> {
    conn.prepare_cached("SELECT source, data FROM proposals WHERE item_id = ?1 ORDER BY id")?
        .query_map([item], |row| {
            let json: String = row.get(1)?;
            Ok(Proposal {
                source: row.get(0)?,
                data: serde_json::from_str(&json).map_err(|error| {
                    rusqlite::Error::FromSqlConversionFailure(1, Type::Text, Box::new(error))
                })?,
            })
        })?
        .collect()
}

pub(super) fn insert(
    tx: &Transaction<'_>,
    item: ItemId,
    proposals: &[Proposal],
) -> rusqlite::Result<()> {
    let mut insert =
        tx.prepare_cached("INSERT INTO proposals (item_id, source, data) VALUES (?1, ?2, ?3)")?;
    for proposal in proposals {
        let json = serde_json::to_string(&proposal.data)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(Box::new(error)))?;
        insert.execute(params![item, proposal.source, json])?;
    }
    Ok(())
}
