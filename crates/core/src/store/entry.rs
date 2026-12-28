use super::{Store, StoreError, files, items, proposals};
use crate::domain::{FileId, FileRecord, ItemData, ItemId, NewFile, Proposal};

/// Todo lo que entra en la base con un PDF nuevo.
#[derive(Debug, Clone, Copy)]
pub struct NewEntry<'a> {
    pub data: &'a ItemData,
    pub file: &'a NewFile,
    pub text: &'a str,
    /// La más fiable primero.
    pub proposals: &'a [Proposal],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AddEntry {
    Added {
        item: ItemId,
        file: FileId,
    },
    /// Ya había un archivo con el mismo contenido. No se guardó nada.
    Duplicate(FileRecord),
}

impl Store {
    /// Da de alta un item con su PDF. Se guarda todo o nada.
    pub fn add_entry(&mut self, entry: NewEntry<'_>) -> Result<AddEntry, StoreError> {
        self.write(|tx| {
            if let Some(existing) = files::with_content(tx, entry.file.sha256)? {
                return Ok(AddEntry::Duplicate(existing));
            }
            let item = items::create(tx, entry.data)?;
            let file = files::insert(tx, item, entry.file)?;
            files::set_text(tx, file, entry.text)?;
            proposals::insert(tx, item, entry.proposals)?;
            Ok(AddEntry::Added { item, file })
        })
    }
}
