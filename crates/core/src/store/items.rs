use rusqlite::{Connection, OptionalExtension, Row, Transaction, named_params, params};

use super::{Store, StoreError, files, labels};
use crate::domain::{
    CollectionId, Contributor, Field, Item, ItemData, ItemId, ItemSummary, ItemType, PartialDate,
    ReviewStatus, Role, TagId, canonical_key,
};

/// Qué items listar: los que cumplen todo lo indicado. Por defecto, todos.
#[derive(Debug, Clone, Default)]
pub struct ItemFilter {
    pub item_type: Option<ItemType>,
    pub review_status: Option<ReviewStatus>,
    pub collection: Option<CollectionId>,
    pub tag: Option<TagId>,
}

impl Store {
    /// Crea un item como borrador, pendiente de revisión.
    pub fn create_item(&mut self, data: &ItemData) -> Result<ItemId, StoreError> {
        self.write(|tx| create(tx, data))
    }

    pub fn item(&self, id: ItemId) -> Result<Option<Item>, StoreError> {
        Ok(load(&self.conn, id)?)
    }

    /// Los más recientes primero.
    pub fn list_items(&self, filter: &ItemFilter) -> Result<Vec<ItemSummary>, StoreError> {
        let mut query = self.conn.prepare_cached(
            "SELECT id, item_type, review_status, title, year
               FROM items
              WHERE (:item_type IS NULL OR item_type = :item_type)
                AND (:review_status IS NULL OR review_status = :review_status)
                AND (:collection IS NULL OR id IN (
                        SELECT item_id FROM collection_items WHERE collection_id = :collection))
                AND (:tag IS NULL OR id IN (
                        SELECT item_id FROM item_tags WHERE tag_id = :tag))
              ORDER BY id DESC",
        )?;
        let rows = query.query_map(
            named_params! {
                ":item_type": filter.item_type,
                ":review_status": filter.review_status,
                ":collection": filter.collection,
                ":tag": filter.tag,
            },
            |row| summary_from_row(&self.conn, row),
        )?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Escribe un solo campo, como [`ItemData::set_value`]. Los demás no cambian.
    pub fn edit_item(&mut self, item: ItemId, field: Field, text: &str) -> Result<(), StoreError> {
        self.write(|tx| {
            let found = load(tx, item)?.ok_or(StoreError::ItemNotFound(item))?;
            let mut data = found.data;
            data.set_value(field, text)?;
            save(tx, item, &data)
        })
    }

    /// Sustituye toda la metadata del item, autores y asesores incluidos. A uno
    /// confirmado no se le puede quitar el título.
    pub fn update_item(&mut self, id: ItemId, data: &ItemData) -> Result<(), StoreError> {
        self.write(|tx| save(tx, id, data))
    }

    /// Falla con [`StoreError::ItemHasFiles`] si aún tiene archivos: hay que
    /// quitarlos antes para no perder de vista su copia en Drive.
    pub fn delete_item(&mut self, id: ItemId) -> Result<(), StoreError> {
        self.write(|tx| {
            let files = tx.query_row(
                "SELECT count(*) FROM files WHERE item_id = ?1",
                [id],
                |row| row.get(0),
            )?;
            if files > 0 {
                return Err(StoreError::ItemHasFiles { item: id, files });
            }
            if tx.execute("DELETE FROM items WHERE id = ?1", [id])? == 0 {
                return Err(StoreError::ItemNotFound(id));
            }
            labels::delete_unused_tags(tx)?;
            Ok(())
        })
    }
}

pub(super) fn load(conn: &Connection, id: ItemId) -> rusqlite::Result<Option<Item>> {
    let item = conn
        .query_row("SELECT * FROM items WHERE id = ?1", [id], item_from_row)
        .optional()?;
    let Some(mut item) = item else {
        return Ok(None);
    };
    item.data.authors = contributors(conn, id, Role::Author)?;
    item.data.advisors = contributors(conn, id, Role::Advisor)?;
    item.files = files::of_item(conn, id)?;
    item.collections = labels::collections_of(conn, id)?;
    item.tags = labels::tags_of(conn, id)?;
    Ok(Some(item))
}

pub(super) fn create(tx: &Transaction<'_>, data: &ItemData) -> Result<ItemId, StoreError> {
    tx.execute(
        "INSERT INTO items (item_type) VALUES (?1)",
        [data.item_type],
    )?;
    let id = ItemId(tx.last_insert_rowid());
    save(tx, id, data)?;
    Ok(id)
}

pub(super) fn require(conn: &Connection, id: ItemId) -> Result<(), StoreError> {
    let exists = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM items WHERE id = ?1)",
        [id],
        |row| row.get(0),
    )?;
    if exists {
        Ok(())
    } else {
        Err(StoreError::ItemNotFound(id))
    }
}

pub(super) fn save(tx: &Transaction<'_>, id: ItemId, data: &ItemData) -> Result<(), StoreError> {
    let title = trimmed(&data.title);
    if title.is_none() && is_confirmed(tx, id)? {
        return Err(StoreError::MissingTitle(id));
    }
    let updated = tx.execute(
        "UPDATE items
            SET item_type = :item_type, title = :title, abstract = :abstract,
                language = :language, year = :year, month = :month, day = :day,
                container_title = :container_title, volume = :volume, issue = :issue,
                pages = :pages, publisher = :publisher, doi = :doi, arxiv_id = :arxiv_id,
                handle = :handle, isbn = :isbn, issn = :issn, canonical_key = :canonical_key,
                institution = :institution, faculty = :faculty, degree = :degree,
                repository_url = :repository_url,
                updated_at = strftime('%Y-%m-%dT%H:%M:%fZ', 'now')
          WHERE id = :id",
        named_params! {
            ":id": id,
            ":item_type": data.item_type,
            ":title": title,
            ":abstract": trimmed(&data.abstract_text),
            ":language": trimmed(&data.language),
            ":year": data.date.map(PartialDate::year),
            ":month": data.date.and_then(PartialDate::month),
            ":day": data.date.and_then(PartialDate::day),
            ":container_title": trimmed(&data.container_title),
            ":volume": trimmed(&data.volume),
            ":issue": trimmed(&data.issue),
            ":pages": trimmed(&data.pages),
            ":publisher": trimmed(&data.publisher),
            ":doi": data.doi,
            ":arxiv_id": data.arxiv_id,
            ":handle": data.handle,
            ":isbn": data.isbn,
            ":issn": data.issn,
            ":canonical_key": title.and_then(canonical_key),
            ":institution": trimmed(&data.institution),
            ":faculty": trimmed(&data.faculty),
            ":degree": trimmed(&data.degree),
            ":repository_url": trimmed(&data.repository_url),
        },
    )?;
    if updated == 0 {
        return Err(StoreError::ItemNotFound(id));
    }

    tx.execute("DELETE FROM authors WHERE item_id = ?1", [id])?;
    insert_contributors(tx, id, Role::Author, &data.authors)?;
    insert_contributors(tx, id, Role::Advisor, &data.advisors)?;
    Ok(())
}

fn is_confirmed(conn: &Connection, id: ItemId) -> rusqlite::Result<bool> {
    conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM items WHERE id = ?1 AND review_status = ?2)",
        params![id, ReviewStatus::Confirmed],
        |row| row.get(0),
    )
}

/// El texto sin espacios alrededor, o nada si está en blanco.
fn trimmed(text: &Option<String>) -> Option<&str> {
    text.as_deref()
        .map(str::trim)
        .filter(|text| !text.is_empty())
}

fn insert_contributors(
    tx: &Transaction<'_>,
    item: ItemId,
    role: Role,
    people: &[Contributor],
) -> rusqlite::Result<()> {
    let mut insert = tx.prepare_cached(
        "INSERT INTO authors (item_id, role, position, given_name, family_name, literal_name)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )?;
    for (position, person) in (1_u32..).zip(people) {
        let (given, family, literal) = match person {
            Contributor::Person { given, family } => (given.as_deref(), Some(family), None),
            Contributor::Literal { name } => (None, None, Some(name)),
        };
        insert.execute(params![item, role, position, given, family, literal])?;
    }
    Ok(())
}

fn contributors(conn: &Connection, item: ItemId, role: Role) -> rusqlite::Result<Vec<Contributor>> {
    conn.prepare_cached(
        "SELECT given_name, family_name, literal_name
           FROM authors
          WHERE item_id = ?1 AND role = ?2
          ORDER BY position",
    )?
    .query_map(params![item, role], |row| {
        // La base garantiza que hay apellido o nombre literal, y no ambos.
        Ok(match row.get("family_name")? {
            Some(family) => Contributor::Person {
                given: row.get("given_name")?,
                family,
            },
            None => Contributor::Literal {
                name: row.get("literal_name")?,
            },
        })
    })?
    .collect()
}

/// Solo lo que está en la fila de `items`; lo demás queda vacío.
fn item_from_row(row: &Row<'_>) -> rusqlite::Result<Item> {
    let date = match row.get("year")? {
        Some(year) => Some(PartialDate::from_checked(
            year,
            row.get("month")?,
            row.get("day")?,
        )),
        None => None,
    };
    Ok(Item {
        id: row.get("id")?,
        review_status: row.get("review_status")?,
        data: ItemData {
            item_type: row.get("item_type")?,
            title: row.get("title")?,
            abstract_text: row.get("abstract")?,
            language: row.get("language")?,
            date,
            container_title: row.get("container_title")?,
            volume: row.get("volume")?,
            issue: row.get("issue")?,
            pages: row.get("pages")?,
            publisher: row.get("publisher")?,
            doi: row.get("doi")?,
            arxiv_id: row.get("arxiv_id")?,
            handle: row.get("handle")?,
            isbn: row.get("isbn")?,
            issn: row.get("issn")?,
            institution: row.get("institution")?,
            faculty: row.get("faculty")?,
            degree: row.get("degree")?,
            repository_url: row.get("repository_url")?,
            authors: Vec::new(),
            advisors: Vec::new(),
        },
        canonical_key: row.get("canonical_key")?,
        files: Vec::new(),
        collections: Vec::new(),
        tags: Vec::new(),
        created_at: row.get("created_at")?,
        updated_at: row.get("updated_at")?,
    })
}

/// Espera las columnas `id`, `item_type`, `review_status`, `title` y `year`.
pub(super) fn summary_from_row(conn: &Connection, row: &Row<'_>) -> rusqlite::Result<ItemSummary> {
    let id = row.get("id")?;
    let title: Option<String> = row.get("title")?;
    let file_name = if title.is_none() {
        conn.prepare_cached(
            "SELECT original_name FROM files WHERE item_id = ?1 ORDER BY id LIMIT 1",
        )?
        .query_row([id], |row| row.get(0))
        .optional()?
    } else {
        None
    };
    Ok(ItemSummary {
        id,
        item_type: row.get("item_type")?,
        review_status: row.get("review_status")?,
        title,
        file_name,
        year: row.get("year")?,
        authors: contributors(conn, id, Role::Author)?,
    })
}
