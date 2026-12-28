use rusqlite::{Connection, Transaction, params, types::Type};

use super::{Store, StoreError, items};
use crate::domain::{Field, ItemId, Proposal, ReviewStatus};

impl Store {
    /// Lo que dice cada fuente de un item, la más fiable primero.
    pub fn proposals(&self, item: ItemId) -> Result<Vec<Proposal>, StoreError> {
        Ok(load(&self.conn, item)?)
    }

    /// Pone al día lo que dice cada fuente, tras volver a preguntar. De las que esta vez no
    /// contestaron queda lo que dijeron antes.
    ///
    /// Un borrador toma los datos nuevos, salvo donde alguien ya los cambió. En un item
    /// confirmado se quedan en alternativas, porque nadie los ha revisado.
    pub fn update_proposals(
        &mut self,
        item: ItemId,
        latest: &[Proposal],
    ) -> Result<(), StoreError> {
        self.write(|tx| {
            let found = items::load(tx, item)?.ok_or(StoreError::ItemNotFound(item))?;
            let old = load(tx, item)?;
            let before = Proposal::merge(&old);
            let all = Proposal::combine(latest.to_vec(), old);
            replace(tx, item, &all)?;
            if found.review_status == ReviewStatus::Confirmed {
                return Ok(());
            }
            let after = Proposal::merge(&all);
            let mut data = found.data;
            for &field in Field::ALL {
                let untouched = data.value(field) == before.value(field);
                if untouched && after.value(field).is_some() {
                    data.copy_field(field, &after);
                }
            }
            items::save(tx, item, &data)
        })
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

/// Cambia todas las propuestas de un item por estas, en ese orden.
pub(super) fn replace(
    tx: &Transaction<'_>,
    item: ItemId,
    proposals: &[Proposal],
) -> rusqlite::Result<()> {
    tx.execute("DELETE FROM proposals WHERE item_id = ?1", [item])?;
    insert(tx, item, proposals)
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
