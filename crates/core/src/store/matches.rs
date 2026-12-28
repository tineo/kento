//! El segundo nivel de deduplicación: items que podrían ser la misma obra. Solo
//! avisa; qué hacer con cada pareja lo decide una persona.

use std::{collections::BTreeMap, fmt};

use rusqlite::{Connection, OptionalExtension, Transaction, params};

use super::{Store, StoreError, items, proposals};
use crate::domain::{ItemId, ItemSummary, Proposal, ReviewStatus};

/// Un título con menos palabras que estas, como «Cálculo diferencial», es el comienzo
/// de muchos otros: solo cuenta si coincide entero.
const MIN_WORDS_TO_CONTINUE: usize = 4;

/// Por qué dos items podrían ser la misma obra, del motivo más firme al más débil.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum MatchReason {
    Doi,
    ArxivId,
    Handle,
    /// El mismo título, sin contar mayúsculas, acentos ni puntuación. También si uno de
    /// los dos sigue con un subtítulo.
    Title,
}

impl fmt::Display for MatchReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Doi => "mismo DOI",
            Self::ArxivId => "mismo arXiv",
            Self::Handle => "mismo handle",
            Self::Title => "mismo título",
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Match {
    pub item: ItemSummary,
    /// El más firme primero.
    pub reasons: Vec<MatchReason>,
}

impl Store {
    /// Los items que podrían ser la misma obra que este, sin los que alguien ya dio
    /// por distintos.
    pub fn matches(&self, item: ItemId) -> Result<Vec<Match>, StoreError> {
        find(&self.conn, item)
    }

    /// Todas las parejas de la biblioteca pendientes de decidir, cada una una vez.
    pub fn duplicates(&self) -> Result<Vec<(ItemSummary, Match)>, StoreError> {
        let mut pairs = Vec::new();
        for item in self.list_items(&items::ItemFilter::default())? {
            let earlier = find(&self.conn, item.id)?
                .into_iter()
                .filter(|other| other.item.id < item.id);
            pairs.extend(earlier.map(|other| (item.clone(), other)));
        }
        Ok(pairs)
    }

    /// Da dos items por obras distintas: no se volverá a avisar de esa pareja.
    pub fn mark_distinct(&mut self, a: ItemId, b: ItemId) -> Result<(), StoreError> {
        self.write(|tx| {
            require_pair(tx, a, b)?;
            insert_distinct(tx, a, b)?;
            Ok(())
        })
    }

    /// Une dos items que son la misma obra, como un preprint y su versión publicada.
    ///
    /// `keep` conserva sus datos y recibe los archivos, las etiquetas y las colecciones
    /// de `discard`, que desaparece. También sus datos, donde falten; salvo que `keep`
    /// esté confirmado y `discard` no, porque metería datos que nadie ha revisado.
    pub fn merge_items(&mut self, keep: ItemId, discard: ItemId) -> Result<(), StoreError> {
        self.write(|tx| {
            require_pair(tx, keep, discard)?;
            let mut kept = items::load(tx, keep)?.ok_or(StoreError::ItemNotFound(keep))?;
            let other = items::load(tx, discard)?.ok_or(StoreError::ItemNotFound(discard))?;
            if kept.review_status == ReviewStatus::Draft
                || other.review_status == ReviewStatus::Confirmed
            {
                kept.data.fill_gaps(&other.data);
                items::save(tx, keep, &kept.data)?;
            }
            merge_proposals(tx, keep, discard)?;
            inherit_distinct(tx, keep, discard)?;
            for statement in [
                "UPDATE files SET item_id = ?1 WHERE item_id = ?2",
                "INSERT INTO item_tags (item_id, tag_id)
                 SELECT ?1, tag_id FROM item_tags WHERE item_id = ?2 ON CONFLICT DO NOTHING",
                "INSERT INTO collection_items (collection_id, item_id)
                 SELECT collection_id, ?1 FROM collection_items WHERE item_id = ?2
                 ON CONFLICT DO NOTHING",
            ] {
                tx.execute(statement, params![keep, discard])?;
            }
            tx.execute("DELETE FROM items WHERE id = ?1", [discard])?;
            Ok(())
        })
    }
}

fn find(conn: &Connection, item: ItemId) -> Result<Vec<Match>, StoreError> {
    type Key = Option<String>;
    let keys = conn
        .prepare_cached("SELECT doi, arxiv_id, handle, canonical_key FROM items WHERE id = ?1")?
        .query_row([item], |row| {
            Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?))
        })
        .optional()?;
    let (doi, arxiv_id, handle, title): (Key, Key, Key, Key) =
        keys.ok_or(StoreError::ItemNotFound(item))?;
    let continued = title
        .clone()
        .filter(|title| title.split(' ').count() >= MIN_WORDS_TO_CONTINUE);
    let titles = title.as_deref().map(titles_like);

    // Una consulta corta por clave, cada una con su índice. En una sola con todas,
    // SQLite rehace el plan en cada llamada y tarda veinte veces más.
    let mut reasons: BTreeMap<ItemId, Vec<MatchReason>> = BTreeMap::new();
    for (reason, query, key) in [
        (MatchReason::Doi, "SELECT id FROM items WHERE doi = ?1", doi),
        (
            MatchReason::ArxivId,
            "SELECT id FROM items WHERE arxiv_id = ?1",
            arxiv_id,
        ),
        (
            MatchReason::Handle,
            "SELECT id FROM items WHERE handle = ?1",
            handle,
        ),
        (
            MatchReason::Title,
            "SELECT id FROM items WHERE canonical_key IN (SELECT value FROM json_each(?1))",
            titles,
        ),
        // Un título más largo empieza por este y un espacio, y «!» es lo que sigue al
        // espacio en el orden de los caracteres.
        (
            MatchReason::Title,
            "SELECT id FROM items
              WHERE canonical_key >= ?1 || ' ' AND canonical_key < ?1 || '!'",
            continued,
        ),
    ] {
        let Some(key) = key else {
            continue;
        };
        for id in conn
            .prepare_cached(query)?
            .query_map([key], |row| row.get(0))?
        {
            reasons.entry(id?).or_default().push(reason);
        }
    }
    reasons.remove(&item);
    for other in distinct_from(conn, item)? {
        reasons.remove(&other);
    }

    let mut summary = conn.prepare_cached(
        "SELECT id, item_type, review_status, title, year FROM items WHERE id = ?1",
    )?;
    let matches = reasons.into_iter().map(|(id, reasons)| {
        let item = summary.query_row([id], |row| items::summary_from_row(conn, row))?;
        Ok(Match { item, reasons })
    });
    matches.collect()
}

/// Los items que alguien dio por distintos de este.
fn distinct_from(conn: &Connection, item: ItemId) -> rusqlite::Result<Vec<ItemId>> {
    conn.prepare_cached(
        "SELECT item_b FROM distinct_items WHERE item_a = ?1
         UNION ALL SELECT item_a FROM distinct_items WHERE item_b = ?1",
    )?
    .query_map([item], |row| row.get(0))?
    .collect()
}

/// El título y los más cortos que este podría estar continuando, como lista JSON.
fn titles_like(title: &str) -> String {
    let words: Vec<&str> = title.split(' ').collect();
    let shorter = (MIN_WORDS_TO_CONTINUE..words.len()).map(|n| words[..n].join(" "));
    serde_json::Value::from_iter([title.to_owned()].into_iter().chain(shorter)).to_string()
}

fn require_pair(conn: &Connection, a: ItemId, b: ItemId) -> Result<(), StoreError> {
    if a == b {
        return Err(StoreError::SameItem(a));
    }
    items::require(conn, a)?;
    items::require(conn, b)
}

fn insert_distinct(tx: &Transaction<'_>, a: ItemId, b: ItemId) -> rusqlite::Result<()> {
    tx.execute(
        "INSERT INTO distinct_items (item_a, item_b) VALUES (?1, ?2) ON CONFLICT DO NOTHING",
        [a.min(b), a.max(b)],
    )?;
    Ok(())
}

/// Lo que era distinto del item que desaparece lo es también del que queda.
fn inherit_distinct(tx: &Transaction<'_>, keep: ItemId, discard: ItemId) -> rusqlite::Result<()> {
    let others = distinct_from(tx, discard)?.into_iter();
    for other in others.filter(|other| *other != keep) {
        insert_distinct(tx, keep, other)?;
    }
    Ok(())
}

/// Reúne las propuestas de los dos. De una fuente que habló de ambos queda lo que dijo
/// del que se conserva.
fn merge_proposals(tx: &Transaction<'_>, keep: ItemId, discard: ItemId) -> rusqlite::Result<()> {
    let mut merged = proposals::load(tx, keep)?;
    let has = |merged: &[Proposal], source| merged.iter().any(|known| known.source == source);
    for proposal in proposals::load(tx, discard)? {
        if !has(&merged, proposal.source) {
            merged.push(proposal);
        }
    }
    merged.sort_by_key(|proposal| proposal.source);
    tx.execute("DELETE FROM proposals WHERE item_id = ?1", [keep])?;
    proposals::insert(tx, keep, &merged)
}
