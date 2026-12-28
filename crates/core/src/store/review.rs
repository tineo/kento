//! La revisión de un borrador, dato a dato, y su confirmación.

use std::collections::HashMap;

use rusqlite::{Connection, Transaction, params};

use super::{Match, Store, StoreError, items, proposals};
use crate::domain::{Contributor, Field, Item, ItemId, Proposal, ReviewStatus, Source};

/// Un item visto dato a dato.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub item: Item,
    /// Los datos que tienen valor o para los que hay alguna propuesta.
    pub fields: Vec<FieldReview>,
    /// Lo que falta para poder citar la obra.
    pub missing: Vec<Field>,
    pub unsplit_names: Vec<UnsplitName>,
    pub matches: Vec<Match>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldReview {
    pub field: Field,
    pub value: Option<String>,
    /// Las fuentes que dicen eso mismo. Vacía si lo escribió una persona.
    pub sources: Vec<Source>,
    /// Lo que dicen las demás.
    pub alternatives: Vec<Alternative>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alternative {
    pub value: String,
    pub sources: Vec<Source>,
}

/// Un nombre que llegó sin separar el apellido.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnsplitName {
    pub name: String,
    /// Las formas de separarlo. Primero, cómo está ya en otras obras de la biblioteca.
    pub options: Vec<Contributor>,
}

impl Store {
    pub fn review(&self, item: ItemId) -> Result<Option<Review>, StoreError> {
        let Some(item) = self.item(item)? else {
            return Ok(None);
        };
        let proposals = self.proposals(item.id)?;
        let fields = Field::ALL
            .iter()
            .map(|&field| review_field(field, &item, &proposals));
        Ok(Some(Review {
            fields: fields
                .filter(|field| field.value.is_some() || !field.alternatives.is_empty())
                .collect(),
            missing: item.data.missing(),
            unsplit_names: unsplit_names(&self.conn, &item)?,
            matches: self.matches(item.id)?,
            item,
        }))
    }

    /// Pone en un campo lo que propuso una fuente. Los demás no cambian.
    pub fn use_proposal(
        &mut self,
        item: ItemId,
        field: Field,
        source: Source,
    ) -> Result<(), StoreError> {
        self.write(|tx| {
            let mut data = items::load(tx, item)?
                .ok_or(StoreError::ItemNotFound(item))?
                .data;
            let proposal = proposals::load(tx, item)?
                .into_iter()
                .find(|proposal| proposal.source == source && proposal.data.value(field).is_some())
                .ok_or(StoreError::NoProposal {
                    item,
                    field,
                    by: source,
                })?;
            data.copy_field(field, &proposal.data);
            items::save(tx, item, &data)
        })
    }

    /// Da por buena la metadata de un item. Solo exige que tenga título; lo demás que
    /// falte lo dice [`Review::missing`].
    pub fn confirm_item(&mut self, item: ItemId) -> Result<(), StoreError> {
        self.write(|tx| {
            let data = items::load(tx, item)?
                .ok_or(StoreError::ItemNotFound(item))?
                .data;
            if data.title.is_none() {
                return Err(StoreError::MissingTitle(item));
            }
            set_status(tx, item, ReviewStatus::Confirmed)
        })
    }

    /// Devuelve un item a borrador.
    pub fn reopen_item(&mut self, item: ItemId) -> Result<(), StoreError> {
        self.write(|tx| set_status(tx, item, ReviewStatus::Draft))
    }
}

fn set_status(tx: &Transaction<'_>, item: ItemId, status: ReviewStatus) -> Result<(), StoreError> {
    let updated = tx.execute(
        "UPDATE items SET review_status = ?2, updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
          WHERE id = ?1",
        params![item, status],
    )?;
    match updated {
        0 => Err(StoreError::ItemNotFound(item)),
        _ => Ok(()),
    }
}

fn review_field(field: Field, item: &Item, proposals: &[Proposal]) -> FieldReview {
    let mut review = FieldReview {
        field,
        value: item.data.value(field),
        sources: Vec::new(),
        alternatives: Vec::new(),
    };
    for Proposal { source, data } in proposals {
        let Some(value) = data.value(field) else {
            continue;
        };
        if review.value.as_ref() == Some(&value) {
            review.sources.push(*source);
            continue;
        }
        match review
            .alternatives
            .iter_mut()
            .find(|known| known.value == value)
        {
            Some(known) => known.sources.push(*source),
            None => review.alternatives.push(Alternative {
                value,
                sources: vec![*source],
            }),
        }
    }
    review
}

fn unsplit_names(conn: &Connection, item: &Item) -> rusqlite::Result<Vec<UnsplitName>> {
    let people = item.data.authors.iter().chain(&item.data.advisors);
    let whole: Vec<(String, Vec<Contributor>)> = people
        .map(|person| (person.to_string(), person.possible_splits()))
        .filter(|(_, splits)| !splits.is_empty())
        .collect();
    if whole.is_empty() {
        return Ok(Vec::new());
    }

    // Cómo están separados esos mismos nombres en otras obras. Se preguntan todos a la
    // vez: hay artículos con miles de autores.
    let names = serde_json::Value::from_iter(whole.iter().map(|(name, _)| name.as_str()));
    let mut known: HashMap<String, Vec<Contributor>> = HashMap::new();
    let mut query = conn.prepare_cached(
        "SELECT DISTINCT given_name, family_name FROM authors
          WHERE given_name || ' ' || family_name IN (SELECT value FROM json_each(?1))",
    )?;
    let mut rows = query.query([names.to_string()])?;
    while let Some(row) = rows.next()? {
        let person = Contributor::Person {
            given: row.get(0)?,
            family: row.get(1)?,
        };
        known.entry(person.to_string()).or_default().push(person);
    }

    let names = whole.into_iter().map(|(name, splits)| {
        let mut options = known.get(&name).cloned().unwrap_or_default();
        options.extend(
            splits
                .into_iter()
                .filter(|split| !known.get(&name).is_some_and(|k| k.contains(split))),
        );
        UnsplitName { name, options }
    });
    Ok(names.collect())
}
