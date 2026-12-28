use std::fs;

use kento_core::{DatabaseCopy, FileRecord, ItemId, Sha256, Store, SyncStatus};
use rusqlite::Connection;

use crate::{OnDisk, TestResult, attach, pdf, titled};

/// Una base con un item y tantos archivos como se pidan.
fn with_files(count: u64) -> TestResult<(Store, ItemId, Vec<Sha256>)> {
    let mut store = Store::open_in_memory()?;
    let item = store.create_item(&titled("a"))?;
    let mut contents = Vec::new();
    for n in 1..=count {
        attach(&mut store, item, n)?;
        contents.push(pdf(n)?.sha256);
    }
    Ok((store, item, contents))
}

fn file(store: &Store, content: Sha256) -> TestResult<FileRecord> {
    Ok(store.file_by_sha256(content)?.ok_or("falta el archivo")?)
}

fn start(store: &mut Store, content: Sha256, id: &str) -> TestResult<Option<String>> {
    Ok(store.start_upload(content, id)?)
}

#[test]
fn an_interrupted_upload_keeps_its_id() -> TestResult {
    let (mut store, _, contents) = with_files(1)?;
    let content = contents[0];
    assert!(file(&store, content)?.needs_upload());

    assert_eq!(start(&mut store, content, "uno")?.as_deref(), Some("uno"));
    assert_eq!(start(&mut store, content, "dos")?.as_deref(), Some("uno"));
    store.mark_sync_error(content, "sin conexión")?;
    let failed = file(&store, content)?;
    assert_eq!(failed.sync_status, SyncStatus::Error);
    assert_eq!(failed.sync_error.as_deref(), Some("sin conexión"));
    assert_eq!(start(&mut store, content, "tres")?.as_deref(), Some("uno"));

    store.mark_synced(&[(content, "uno".into())])?;
    let synced = file(&store, content)?;
    assert_eq!(synced.sync_status, SyncStatus::Synced);
    assert_eq!(synced.drive_file_id.as_deref(), Some("uno"));
    assert_eq!(synced.drive_uploaded_sha256, Some(content));
    assert_eq!(synced.sync_error, None);
    assert!(synced.last_synced_at.is_some());
    assert!(!synced.needs_upload());

    // Un error manda, aunque conste que se subió.
    store.mark_sync_error(content, "algo raro")?;
    assert!(file(&store, content)?.needs_upload());
    store.mark_synced(&[(content, "uno".into())])?;
    let synced = file(&store, content)?;

    // Ya está, o ya no es de la biblioteca: no hay nada que subir.
    assert_eq!(start(&mut store, content, "cuatro")?, None);
    assert_eq!(start(&mut store, pdf(9)?.sha256, "cuatro")?, None);
    assert_eq!(file(&store, content)?, synced);
    Ok(())
}

#[test]
fn what_drive_lost_goes_up_again_with_another_id() -> TestResult {
    let (mut store, _, contents) = with_files(2)?;
    store.mark_synced(&[(contents[0], "uno".into()), (contents[1], "dos".into())])?;
    store.mark_lost(&contents[..1])?;

    let lost = file(&store, contents[0])?;
    assert_eq!(
        (lost.sync_status, &lost.drive_file_id),
        (SyncStatus::Pending, &None)
    );
    assert!(lost.needs_upload());
    assert!(!file(&store, contents[1])?.needs_upload());
    assert_eq!(
        start(&mut store, contents[0], "tres")?.as_deref(),
        Some("tres")
    );
    Ok(())
}

/// Alguien abrió en Drive la copia del primero, la cambió y añadió el resultado a la
/// biblioteca: ahora esa copia es la del segundo.
#[test]
fn a_drive_file_belongs_to_whoever_has_its_content() -> TestResult {
    let (mut store, _, contents) = with_files(2)?;
    store.mark_synced(&[(contents[0], "uno".into())])?;
    store.mark_synced(&[(contents[1], "uno".into()), (pdf(9)?.sha256, "otro".into())])?;
    assert!(file(&store, contents[0])?.needs_upload());
    assert_eq!(file(&store, contents[0])?.drive_file_id, None);
    assert_eq!(
        file(&store, contents[1])?.drive_file_id.as_deref(),
        Some("uno")
    );
    Ok(())
}

/// La regla del respaldo mira también qué se subió, no solo el estado.
#[test]
fn a_file_uploaded_with_other_content_needs_upload() -> TestResult {
    let disk = OnDisk::new()?;
    let mut store = disk.store()?;
    let item = store.create_item(&titled("a"))?;
    attach(&mut store, item, 1)?;
    let content = pdf(1)?.sha256;
    store.mark_synced(&[(content, "uno".into())])?;
    disk.sql()?.execute(
        "UPDATE files SET drive_uploaded_sha256 = ?1",
        [pdf(2)?.sha256.to_string()],
    )?;
    assert_eq!(file(&store, content)?.sync_status, SyncStatus::Synced);
    assert!(file(&store, content)?.needs_upload());
    // El id de aquella subida ya está ocupado.
    assert_eq!(start(&mut store, content, "dos")?.as_deref(), Some("dos"));
    Ok(())
}

#[test]
fn copies_are_identical_until_the_library_changes() -> TestResult {
    let disk = OnDisk::new()?;
    let folder = tempfile::tempdir()?;
    let mut store = disk.store()?;
    let item = store.create_item(&titled("Minería en Puno"))?;
    let file = attach(&mut store, item, 1)?;
    store.set_file_text(file, "relaves con mercurio")?;
    let copy = |store: &Store, name: &str| -> TestResult<Vec<u8>> {
        let path = folder.path().join(name);
        store.snapshot(&path)?;
        Ok(fs::read(path)?)
    };

    let first = copy(&store, "1")?;
    // Respaldar cambia el estado de los archivos, pero no la biblioteca.
    store.mark_synced(&[(pdf(1)?.sha256, "uno".into())])?;
    assert!(copy(&store, "2")? == first, "cambió sin motivo");
    drop(store);
    let mut store = disk.store()?;
    assert!(copy(&store, "3")? == first, "cambió al reabrir");
    store.tag_item(item, "agua")?;
    assert!(copy(&store, "4")? != first, "no se enteró del cambio");

    // Nunca escribe sobre otra copia.
    assert!(store.snapshot(&folder.path().join("1")).is_err());
    assert!(fs::read(folder.path().join("1"))? == first);

    let sql = Connection::open(folder.path().join("2"))?;
    let count = |query: &str| sql.query_row(query, [], |row| row.get::<_, u32>(0));
    assert_eq!(count("SELECT count(*) FROM items")?, 1);
    assert_eq!(count("SELECT count(*) FROM file_texts")?, 1);
    assert_eq!(count("SELECT count(*) FROM items_fts")?, 0);
    assert_eq!(
        count("SELECT count(*) FROM files WHERE drive_file_id IS NULL")?,
        1
    );
    Ok(())
}

#[test]
fn the_library_remembers_its_copy_but_the_copy_does_not() -> TestResult {
    let disk = OnDisk::new()?;
    let mut store = disk.store()?;
    assert_eq!(store.database_copy()?, None);
    for uploaded in [None, Some(pdf(1)?.sha256), Some(pdf(2)?.sha256)] {
        let copy = DatabaseCopy {
            drive_file_id: "copia".into(),
            uploaded,
        };
        store.set_database_copy(&copy)?;
        assert_eq!(disk.store()?.database_copy()?, Some(copy));
    }

    let folder = tempfile::tempdir()?;
    let snapshot = folder.path().join("copia.db");
    store.snapshot(&snapshot)?;
    assert_eq!(Store::open(&snapshot)?.database_copy()?, None);
    Ok(())
}
