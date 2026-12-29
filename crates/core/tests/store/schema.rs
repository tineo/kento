//! Lo que garantiza la propia base, aunque escriba en ella otro programa.

use std::{
    sync::Barrier,
    thread,
    time::{Duration, Instant},
};

use kento_core::{
    ArxivId, Doi, Handle, Isbn, Issn, ItemData, ItemFilter, ItemId, NewFile, PartialDate, Sha256,
    Store, StoreError,
};
use rusqlite::Connection;

use crate::{OnDisk, TestResult, attach, pdf, titled};

#[test]
fn a_library_is_still_there_after_reopening() -> TestResult {
    let disk = OnDisk::new()?;
    let id = disk.store()?.create_item(&titled("Persistente"))?;

    let store = disk.store()?;
    let item = store.item(id)?.ok_or("se perdió")?;
    assert_eq!(item.data.title.as_deref(), Some("Persistente"));
    assert_eq!(store.search("persistente", 10)?.len(), 1);
    Ok(())
}

/// Con ella se cifran las obras para sus paneles de Google Docs, también desde otro equipo.
#[test]
fn each_library_has_its_own_panel_key() -> TestResult {
    let disk = OnDisk::new()?;
    let key = disk.store()?.panel_key()?;
    assert_eq!(disk.store()?.panel_key()?, key, "al abrirla otra vez");

    let copy = disk.path().with_file_name("copia.db");
    disk.store()?.snapshot(&copy)?;
    assert_eq!(Store::open(&copy)?.panel_key()?, key, "en su respaldo");
    assert_ne!(Store::open_in_memory()?.panel_key()?, key, "en otra");
    Ok(())
}

/// Una base creada con la primera versión, ya con datos dentro.
#[test]
fn an_older_library_is_upgraded_without_losing_data() -> TestResult {
    let disk = OnDisk::new()?;
    let old = disk.sql()?;
    old.execute_batch(include_str!("../../migrations/0001_init.sql"))?;
    old.execute_batch(
        "PRAGMA user_version = 1;
         INSERT INTO items (id, item_type, title) VALUES (5, 'thesis', 'De antes');
         INSERT INTO authors (item_id, position, family_name) VALUES (5, 1, 'Quispe');",
    )?;

    let mut store = disk.store()?;
    let item = store.item(ItemId(5))?.ok_or("se perdió")?;
    assert_eq!(item.data.title.as_deref(), Some("De antes"));
    assert_eq!(item.data.authors.len(), 1);
    assert_eq!(store.proposals(ItemId(5))?, []);
    // Lo que quedó anotado para reindexar se atiende al volver a escribir.
    store.create_item(&titled("De ahora"))?;
    assert_eq!(store.search("quispe", 10)?.len(), 1);
    Ok(())
}

#[test]
fn a_library_from_a_newer_version_is_left_alone() -> TestResult {
    let disk = OnDisk::new()?;
    drop(disk.store()?);
    disk.sql()?.pragma_update(None, "user_version", 99)?;

    assert!(matches!(
        Store::open(&disk.path()),
        Err(StoreError::SchemaTooNew)
    ));
    let version: i64 = disk
        .sql()?
        .pragma_query_value(None, "user_version", |row| row.get(0))?;
    assert_eq!(version, 99);
    Ok(())
}

/// Dos `kento` lanzados a la vez sobre una biblioteca que aún no existe.
#[test]
fn several_processes_can_create_the_library_at_once() -> TestResult {
    for _ in 0..10 {
        let disk = OnDisk::new()?;
        let path = disk.path();
        let start = Barrier::new(4);
        thread::scope(|scope| {
            let openings: Vec<_> = (0..4)
                .map(|n| {
                    let (path, start) = (&path, &start);
                    scope.spawn(move || {
                        start.wait();
                        Store::open(path)?.create_item(&titled(&format!("item {n}")))
                    })
                })
                .collect();
            for opening in openings {
                match opening.join() {
                    Ok(created) => created?,
                    Err(_) => return Err("un hilo falló".into()),
                };
            }
            TestResult::Ok(())
        })?;
        assert_eq!(disk.store()?.list_items(&ItemFilter::default())?.len(), 4);
    }
    Ok(())
}

/// Pasar a WAL exige que nadie más use el archivo. Si otro programa lo está
/// leyendo, la biblioteca tiene que abrirse igual y sin hacer esperar.
#[test]
fn opening_does_not_need_the_file_for_itself() -> TestResult {
    let disk = OnDisk::new()?;
    drop(disk.store()?);
    let sql = disk.sql()?;
    sql.pragma_update(None, "journal_mode", "delete")?;
    let reading = sql.unchecked_transaction()?;
    reading.query_row("SELECT count(*) FROM items", [], |_| Ok(()))?;

    let start = Instant::now();
    let store = disk.store()?;
    assert!(start.elapsed() < Duration::from_secs(2));
    assert_eq!(store.list_items(&ItemFilter::default())?, []);
    Ok(())
}

/// Ejecuta cada sentencia, que debe fallar por una restricción que la nombre.
fn assert_rejected(sql: &Connection, cases: &[(&str, &str)]) {
    for (statement, reason) in cases {
        match sql.execute(statement, []) {
            Ok(_) => panic!("se aceptó: {statement}"),
            Err(error) => assert!(error.to_string().contains(reason), "{statement}: {error}"),
        }
    }
}

/// Si la base rechazara algo que Rust dio por bueno, guardar fallaría con un error
/// que no dice nada a quien usa la aplicación.
#[test]
fn whatever_can_be_built_can_be_stored() -> TestResult {
    let mut items = Vec::new();
    for text in [
        "10.1000.10/123",
        "10.1002/(SICI)1097-4571(199806)49:8<693::AID-ASI4>3.0.CO;2-O",
        "10.1/Ñ*?[x]",
    ] {
        items.push(ItemData {
            doi: Some(Doi::parse(text)?),
            ..titled("a")
        });
    }
    for text in [
        "0704.0001",
        "1501.00001",
        "math.GT/0309136",
        "solv-int/9701001",
    ] {
        items.push(ItemData {
            arxiv_id: Some(ArxivId::parse(text)?),
            ..titled("a")
        });
    }
    for (handle, isbn, date) in [
        ("1/x", "0-8044-2957-X", PartialDate::new(1000, None, None)?),
        (
            "20.500.12404/18000",
            "979-10-90636-07-1",
            PartialDate::new(9999, Some(12), Some(31))?,
        ),
    ] {
        items.push(ItemData {
            handle: Some(Handle::parse(handle)?),
            isbn: Some(Isbn::parse(isbn)?),
            issn: Some(Issn::parse("2434-561x")?),
            date: Some(date),
            ..titled("a")
        });
    }

    let mut store = Store::open_in_memory()?;
    for (n, data) in (0xa0..).zip(&items) {
        let id = store.create_item(data)?;
        let file = NewFile {
            sha256: Sha256::from_bytes([n; 32]),
            ..pdf(n.into())?
        };
        store.add_file(id, &file)?;

        let item = store.item(id)?.ok_or("no se guardó")?;
        assert_eq!(&item.data, data);
        assert_eq!(item.files[0].sha256, file.sha256);
    }
    Ok(())
}

#[test]
fn identifiers_are_only_stored_normalized() -> TestResult {
    let disk = OnDisk::new()?;
    drop(disk.store()?);
    let sql = disk.sql()?;
    for (column, value) in [
        ("doi", "https://doi.org/10.1/x"),
        ("doi", "10.1/X"),
        ("doi", "10.1/"),
        ("arxiv_id", "1706.03762v5"),
        ("arxiv_id", "arXiv:1706.03762"),
        ("arxiv_id", "math.GT/0309136"),
        ("handle", "https://hdl.handle.net/10419/1"),
        ("isbn", "978-0-262-03384-8"),
        ("isbn", "0262033844"),
        ("issn", "00280836"),
    ] {
        let insert =
            format!("INSERT INTO items (item_type, {column}) VALUES ('article', '{value}')");
        assert_rejected(&sql, &[(&insert, "CHECK")]);
    }
    Ok(())
}

#[test]
fn impossible_states_are_rejected() -> TestResult {
    let disk = OnDisk::new()?;
    let mut store = disk.store()?;
    let item = store.create_item(&titled("a"))?;
    attach(&mut store, item, 1)?;
    assert_rejected(
        &disk.sql()?,
        &[
            // Un item confirmado siempre tiene título.
            (
                "UPDATE items SET review_status = 'confirmed', title = NULL",
                "CHECK",
            ),
            ("UPDATE items SET month = 5", "CHECK"),
            // «Respaldado» exige saber qué se subió, dónde y cuándo.
            ("UPDATE files SET sync_status = 'synced'", "CHECK"),
            // Borrar el item no puede llevarse por delante el rastro en Drive.
            ("DELETE FROM items", "FOREIGN KEY"),
            // El primer nivel de deduplicación, también por debajo de la API.
            (
                "INSERT INTO files (item_id, sha256, size_bytes, relative_path, original_name)
                 SELECT item_id, sha256, 1, 'otra.pdf', 'otra.pdf' FROM files",
                "files.sha256",
            ),
        ],
    );
    Ok(())
}

/// El segundo nivel de deduplicación avisa, no impide: dos items pueden compartir
/// cualquiera de sus claves, y encontrarlas no recorre la tabla entera.
#[test]
fn matching_keys_are_allowed_and_indexed() -> TestResult {
    let disk = OnDisk::new()?;
    drop(disk.store()?);
    let sql = disk.sql()?;
    for (column, value) in [
        ("doi", "10.1/x"),
        ("arxiv_id", "1706.03762"),
        ("handle", "10419/1"),
        ("canonical_key", "un titulo"),
    ] {
        for _ in 0..2 {
            let insert = format!("INSERT INTO items (item_type, {column}) VALUES ('article', ?1)");
            sql.execute(&insert, [value])?;
        }
        let find = format!("SELECT id FROM items WHERE {column} = ?1");
        let found = sql.prepare(&find)?.query_map([value], |_| Ok(()))?.count();
        assert_eq!(found, 2, "{column}");

        let plan: String =
            sql.query_row(&format!("EXPLAIN QUERY PLAN {find}"), [value], |row| {
                row.get("detail")
            })?;
        assert!(plan.contains(&format!("INDEX items_{column} ")), "{plan}");
    }
    Ok(())
}
