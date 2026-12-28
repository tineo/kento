use kento_core::{
    AddEntry, AddFile, FileId, ItemFilter, ItemId, NewEntry, NewFile, Store, StoreError, SyncStatus,
};

use crate::{OnDisk, TestResult, attach, pdf, titled};

#[test]
fn a_new_file_waits_for_its_first_backup() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let item = store.create_item(&titled("a"))?;
    let new = pdf(1)?;
    let id = attach(&mut store, item, 1)?;

    let files = store.item(item)?.ok_or("no se guardó")?.files;
    let [file] = files.as_slice() else {
        return Err(format!("se esperaba un archivo: {files:?}").into());
    };
    assert_eq!(file.id, id);
    assert_eq!(file.item_id, item);
    assert_eq!(file.sha256, new.sha256);
    assert_eq!(file.size_bytes, new.size_bytes);
    assert_eq!(file.relative_path, new.relative_path);
    assert_eq!(file.original_name, new.original_name);
    assert_eq!(file.sync_status, SyncStatus::Pending);
    assert_eq!(file.drive_file_id, None);
    assert_eq!(file.last_synced_at, None);
    Ok(())
}

#[test]
fn the_same_content_is_never_stored_twice() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let first = store.create_item(&titled("a"))?;
    let second = store.create_item(&titled("b"))?;
    let original = attach(&mut store, first, 1)?;

    // Otro nombre y otra ruta: lo que cuenta es el contenido.
    let copy = NewFile {
        relative_path: pdf(2)?.relative_path,
        original_name: "copia (1).pdf".into(),
        ..pdf(1)?
    };
    for item in [first, second] {
        match store.add_file(item, &copy)? {
            AddFile::Duplicate(existing) => {
                assert_eq!((existing.id, existing.item_id), (original, first));
            }
            AddFile::Added(id) => return Err(format!("se duplicó como {id}").into()),
        }
    }
    assert_eq!(store.item(first)?.ok_or("falta")?.files.len(), 1);
    assert_eq!(store.item(second)?.ok_or("falta")?.files.len(), 0);
    Ok(())
}

/// Dos procesos pueden añadir el mismo PDF a la vez: el segundo no debe dejar un item
/// vacío ni fallar.
#[test]
fn adding_an_entry_twice_changes_nothing() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let (data, file) = (titled("a"), pdf(1)?);
    let entry = NewEntry {
        data: &data,
        file: &file,
        text: "texto",
        proposals: &[],
    };
    let AddEntry::Added { item, file } = store.add_entry(entry)? else {
        return Err("no se añadió".into());
    };
    let AddEntry::Duplicate(existing) = store.add_entry(entry)? else {
        return Err("se duplicó".into());
    };
    assert_eq!((existing.item_id, existing.id), (item, file));
    assert_eq!(store.list_items(&ItemFilter::default())?.len(), 1);
    Ok(())
}

#[test]
fn a_shared_name_does_not_make_a_duplicate() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let item = store.create_item(&titled("a"))?;
    assert_eq!(pdf(1)?.original_name, pdf(2)?.original_name);
    attach(&mut store, item, 1)?;
    attach(&mut store, item, 2)?;
    assert_eq!(store.item(item)?.ok_or("falta")?.files.len(), 2);
    Ok(())
}

#[test]
fn removing_a_file_hands_back_its_drive_copy() -> TestResult {
    let disk = OnDisk::new()?;
    let mut store = disk.store()?;
    let item = store.create_item(&titled("a"))?;
    let file = attach(&mut store, item, 1)?;
    store.set_file_text(file, "texto")?;
    disk.sql()?.execute(
        "UPDATE files SET sync_status = 'synced', drive_file_id = 'D1',
                drive_uploaded_sha256 = sha256, last_synced_at = '2026-01-02T03:04:05.678Z'",
        [],
    )?;

    let removed = store.remove_file(file)?;
    assert_eq!(removed.drive_file_id.as_deref(), Some("D1"));
    assert_eq!(removed.sync_status, SyncStatus::Synced);
    assert_eq!(removed.drive_uploaded_sha256, Some(removed.sha256));
    let synced = removed.last_synced_at.ok_or("sin fecha")?;
    assert_eq!(synced.timestamp_millis(), 1_767_323_045_678);

    assert!(store.item(item)?.ok_or("falta")?.files.is_empty());
    // Ya no hay nada con ese contenido, así que se puede volver a añadir.
    attach(&mut store, item, 1)?;
    Ok(())
}

#[test]
fn missing_targets_are_reported() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let (item, file) = (ItemId(7), FileId(8));
    assert!(
        matches!(store.add_file(item, &pdf(1)?), Err(StoreError::ItemNotFound(id)) if id == item)
    );
    assert!(
        matches!(store.set_file_text(file, "x"), Err(StoreError::FileNotFound(id)) if id == file)
    );
    assert!(matches!(store.remove_file(file), Err(StoreError::FileNotFound(id)) if id == file));
    Ok(())
}
