//! Pruebas de `Store` a través de su API pública y sobre una base SQLite real.

mod backup;
mod files;
mod items;
mod labels;
mod matches;
mod review;
mod schema;
mod search;

use std::{error::Error, num::NonZeroU64, path::PathBuf};

use kento_core::{
    AddFile, Contributor, FileId, ItemData, ItemId, ItemType, LibraryPath, NewFile, Sha256, Store,
};
use rusqlite::Connection;
use tempfile::TempDir;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn titled(title: &str) -> ItemData {
    ItemData {
        title: Some(title.to_owned()),
        ..ItemData::new(ItemType::Article)
    }
}

fn person(given: &str, family: &str) -> TestResult<Contributor> {
    Ok(Contributor::person(Some(given), family)?)
}

/// Un PDF inventado. Dos con el mismo `n` tienen el mismo contenido.
fn pdf(n: u64) -> TestResult<NewFile> {
    let mut bytes = [0; 32];
    bytes[..8].copy_from_slice(&n.to_be_bytes());
    Ok(NewFile {
        sha256: Sha256::from_bytes(bytes),
        size_bytes: NonZeroU64::MIN,
        relative_path: LibraryPath::parse(&format!("{n}.pdf"))?,
        original_name: "articulo.pdf".to_owned(),
    })
}

/// Añade un PDF nuevo y devuelve su id.
fn attach(store: &mut Store, item: ItemId, n: u64) -> TestResult<FileId> {
    match store.add_file(item, &pdf(n)?)? {
        AddFile::Added(id) => Ok(id),
        AddFile::Duplicate(existing) => Err(format!("ya existía: {existing:?}").into()),
    }
}

/// Una base en disco, para reabrirla o para hacer con SQL directo lo que la API
/// no permite.
struct OnDisk {
    dir: TempDir,
}

impl OnDisk {
    fn new() -> TestResult<Self> {
        Ok(Self {
            dir: tempfile::tempdir()?,
        })
    }

    fn path(&self) -> PathBuf {
        self.dir.path().join("kento.db")
    }

    fn store(&self) -> TestResult<Store> {
        Ok(Store::open(&self.path())?)
    }

    fn sql(&self) -> TestResult<Connection> {
        let conn = Connection::open(self.path())?;
        conn.pragma_update(None, "foreign_keys", true)?;
        Ok(conn)
    }
}
