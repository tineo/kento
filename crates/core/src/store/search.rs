use rusqlite::params;

use super::{Store, StoreError, items};
use crate::domain::ItemSummary;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SearchHit {
    pub item: ItemSummary,
    /// Fragmento donde aparece lo buscado, en trozos para poder resaltarlo.
    pub snippet: Vec<SnippetPart>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SnippetPart {
    pub text: String,
    pub matched: bool,
}

impl Store {
    /// Busca en título, autores, asesores, abstract y texto de los PDF, sin
    /// distinguir acentos ni mayúsculas. Lo más relevante va primero, y un
    /// acierto en el título pesa más que uno en el texto.
    ///
    /// Deben aparecer todas las palabras, aunque sea en campos distintos, y cada
    /// una vale como comienzo de otra: «red neuronal» encuentra «redes neuronales».
    pub fn search(&self, text: &str, limit: u32) -> Result<Vec<SearchHit>, StoreError> {
        let Some(expression) = match_expression(text) else {
            return Ok(Vec::new());
        };
        // Los pesos de bm25 siguen el orden de las columnas de `items_fts`.
        let mut query = self.conn.prepare_cached(
            "SELECT i.id, i.item_type, i.review_status, i.title, i.year,
                    snippet(items_fts, -1, char(2), char(3), '…', 16) AS snippet
               FROM items_fts
               JOIN items i ON i.id = items_fts.rowid
              WHERE items_fts MATCH ?1 AND rank MATCH 'bm25(10.0, 5.0, 3.0, 1.0)'
              ORDER BY rank
              LIMIT ?2",
        )?;
        let hits = query.query_map(params![expression, limit], |row| {
            Ok(SearchHit {
                item: items::summary_from_row(&self.conn, row)?,
                snippet: snippet_parts(&row.get::<_, String>("snippet")?),
            })
        })?;
        Ok(hits.collect::<Result<_, _>>()?)
    }
}

/// Lo que escribe una persona no es sintaxis FTS5. Cada palabra va entre comillas
/// para que un guion, unos dos puntos o un «OR» no se interpreten, y con `*` para
/// que valga como prefijo. Los signos sueltos no estorban: FTS5 los ignora.
fn match_expression(text: &str) -> Option<String> {
    let words: Vec<String> = text
        .split(|c: char| c.is_whitespace() || c.is_control())
        .filter(|word| !word.is_empty())
        .map(|word| format!("\"{}\"*", word.replace('"', "\"\"")))
        .collect();
    (!words.is_empty()).then(|| words.join(" "))
}

/// `snippet()` encierra cada acierto entre los caracteres de control 2 y 3, así
/// que al partir por ellos los trozos impares son los aciertos.
fn snippet_parts(marked: &str) -> Vec<SnippetPart> {
    marked
        .split(['\u{2}', '\u{3}'])
        .enumerate()
        .filter(|(_, text)| !text.is_empty())
        .map(|(i, text)| SnippetPart {
            text: text.replace(char::is_whitespace, " "),
            matched: i % 2 == 1,
        })
        .collect()
}
