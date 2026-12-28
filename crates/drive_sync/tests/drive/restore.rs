use std::fs;

use kento_core::{ItemFilter, Library, LibraryError};
use kento_drive_sync::DriveError;

use crate::{
    Bench, TestResult,
    google::{Fault, Google, UNIT},
};

/// Comprueba que en `library` está todo lo de `original`, y que se puede usar.
fn assert_same(library: &Library, original: &Bench, context: &str) -> TestResult {
    let (store, expected) = (library.store(), original.library.store());
    let all = ItemFilter::default();
    assert_eq!(
        store.list_items(&all)?,
        expected.list_items(&all)?,
        "{context}"
    );
    for file in expected.files()? {
        let path = library
            .intact_path(&file)
            .map_err(|error| format!("{context}: {error}"))?;
        assert_eq!(
            fs::read(path)?,
            fs::read(original.library.path_of(&file.relative_path))?
        );
    }
    assert_eq!(
        store.search("mercurio", 9)?.len(),
        expected.files()?.len(),
        "{context}"
    );
    Ok(())
}

#[test]
fn a_library_comes_back_on_another_computer() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    let item = bench.library.store().files()?[0].item_id;
    bench.library.store_mut().tag_item(item, "agua")?;
    bench.backup(&google)??;

    let drive = google.drive()?;
    let copies = drive.copies()?;
    let [copy] = copies.as_slice() else {
        return Err(format!("se esperaba una copia: {copies:?}").into());
    };
    assert_eq!(copy.name, "mi biblioteca");
    assert_eq!(copy.size_bytes, bench.compressed()?.len() as u64);
    let folder = tempfile::tempdir()?;
    let root = folder.path().join("nueva/biblioteca");
    let mut names = Vec::new();
    let (mut library, report) = drive.restore(copy, &root, &mut |progress| {
        names.push((progress.name.to_owned(), progress.bytes == progress.size));
    })?;
    assert_eq!((report.downloaded, report.failed.len()), (2, 0));
    assert_same(&library, &bench, "restaurada")?;
    assert_eq!(library.store().item(item)?.ok_or("falta")?.tags.len(), 1);
    for name in ["mi biblioteca", "largo.pdf", "corto.pdf"] {
        assert!(names.contains(&(name.into(), true)), "{name}: {names:?}");
    }

    // Ya está todo en los dos sitios.
    assert_eq!(
        drive
            .download_missing(&mut library, &mut |_| {})?
            .downloaded,
        0
    );
    let before = google.world().received;
    let report = drive.backup(&mut library, &mut |_| {})?;
    assert_eq!((report.database, report.uploaded), (false, 0));
    assert_eq!(google.world().received, before);

    // Lo que se cambie aquí no pisa la copia del otro equipo.
    library.store_mut().tag_item(item, "oro")?;
    assert!(drive.backup(&mut library, &mut |_| {})?.database);
    assert_eq!(drive.copies()?.len(), 2);
    assert_ne!(drive.copies()?[0], *copy, "la más reciente va primero");
    assert_eq!(drive.copies()?[1], *copy);
    assert_eq!(google.world().kind("pdf").len(), 2);
    Ok(())
}

#[test]
fn an_existing_library_is_never_replaced() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    bench.backup(&google)??;
    let copies = google.drive()?.copies()?;
    let before = google.world().log.len();
    let result = google
        .drive()?
        .restore(&copies[0], &bench.root(), &mut |_| {});
    assert!(matches!(
        result,
        Err(DriveError::Library(LibraryError::AlreadyExists(_)))
    ));
    assert_eq!(
        google.world().log.len(),
        before,
        "no hacía falta preguntar a Drive"
    );
    Ok(())
}

/// Se corta en cada punto posible: al volver, termina de bajar lo que falte.
#[test]
fn a_restore_can_be_cut_at_any_point() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    bench.backup(&google)??;
    let copy = google.drive()?.copies()?.remove(0);
    let start = google.world().log.len();
    let folder = tempfile::tempdir()?;
    google
        .drive()?
        .restore(&copy, &folder.path().join("entera"), &mut |_| {})?;
    let total = google.world().log.len() - start;
    assert!(total >= 5, "{total}");

    for n in 0..total {
        let context = format!("petición {n} de {total}");
        let root = folder.path().join(n.to_string());
        let start = google.world().log.len();
        google.world().down_from = Some(start + n);
        let interrupted = google.drive()?.restore(&copy, &root, &mut |_| {});
        assert!(
            matches!(interrupted, Err(DriveError::Unreachable(_))),
            "{context}"
        );
        google.world().down_from = None;

        let mut library = if Library::exists(&root) {
            Library::open(&root)?
        } else {
            google.drive()?.restore(&copy, &root, &mut |_| {})?.0
        };
        google
            .drive()?
            .download_missing(&mut library, &mut |_| {})?;
        assert_same(&library, &bench, &context)?;
    }
    Ok(())
}

#[test]
fn a_long_download_continues_where_it_was() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::new()?;
    let file = bench.add("muy largo.pdf", 10 * UNIT)?;
    bench.backup(&google)??;
    let path = bench.library.path_of(&file.relative_path);
    let original = fs::read(&path)?;
    fs::remove_file(&path)?;

    // Tres cortes, y uno de ellos sin que llegue nada.
    let start = google.world().log.len();
    for (n, length) in [(3, 2 * UNIT), (4, 3 * UNIT + 7), (5, 0)] {
        google
            .world()
            .faults
            .insert(start + n, Fault::Truncated(length));
    }
    let report = google
        .drive()?
        .download_missing(&mut bench.library, &mut |_| {})?;
    assert_eq!(report.downloaded, 1, "{:?}", report.failed);
    assert_eq!(fs::read(path)?, original);
    let world = google.world();
    assert!(world.faults.is_empty(), "no hubo cortes: {:?}", world.log);
    let ranges: Vec<&str> = world.ranges.iter().map(String::as_str).collect();
    assert_eq!(
        ranges,
        ["", "bytes=524288-", "bytes=1310727-", "bytes=1310727-"]
    );
    Ok(())
}

/// Si Drive no hace caso de por dónde se iba, no se mezclan los dos intentos.
#[test]
fn a_download_that_starts_again_is_not_mixed() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::new()?;
    let file = bench.add("largo.pdf", 3 * UNIT)?;
    bench.backup(&google)??;
    let path = bench.library.path_of(&file.relative_path);
    let original = fs::read(&path)?;
    fs::remove_file(&path)?;

    google.world().ignores_ranges = true;
    let start = google.world().log.len();
    google
        .world()
        .faults
        .insert(start + 3, Fault::Truncated(UNIT + 5));
    let report = google
        .drive()?
        .download_missing(&mut bench.library, &mut |_| {})?;
    assert_eq!(report.downloaded, 1, "{:?}", report.failed);
    assert_eq!(google.world().ranges, ["", "bytes=262149-"]);
    assert_eq!(fs::read(path)?, original);
    Ok(())
}

#[test]
fn what_arrives_damaged_is_not_kept() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    bench.backup(&google)??;
    let files = bench.library.store().files()?;
    for file in &files {
        fs::remove_file(bench.library.path_of(&file.relative_path))?;
    }
    let is_download = |google: &Google| -> TestResult<usize> {
        let world = google.world();
        let position = world
            .log
            .iter()
            .rposition(|line| line.contains("files/id-"));
        Ok(position.ok_or("sin descargas")?)
    };
    // Primero, para saber qué petición es la descarga del segundo PDF.
    let start = google.world().log.len();
    google
        .drive()?
        .download_missing(&mut bench.library, &mut |_| {})?;
    let last = is_download(&google)? - start;
    for file in &files {
        fs::remove_file(bench.library.path_of(&file.relative_path))?;
    }
    let start = google.world().log.len();
    google.world().faults.insert(start + last, Fault::Garbled);
    let report = google
        .drive()?
        .download_missing(&mut bench.library, &mut |_| {})?;
    assert_eq!(report.downloaded, 1);
    assert!(
        matches!(report.failed.as_slice(), [(file, DriveError::Mismatch)] if file.id == files[1].id)
    );
    assert!(!bench.library.path_of(&files[1].relative_path).exists());
    assert_eq!(
        google
            .drive()?
            .download_missing(&mut bench.library, &mut |_| {})?
            .downloaded,
        1
    );

    // Y con la base, no se llega a crear la biblioteca.
    let copy = google.drive()?.copies()?.remove(0);
    let folder = tempfile::tempdir()?;
    let start = google.world().log.len();
    google.world().faults.insert(start + 1, Fault::Garbled);
    let result = google.drive()?.restore(&copy, folder.path(), &mut |_| {});
    assert!(matches!(result, Err(DriveError::Mismatch)));
    assert!(!Library::exists(folder.path()));
    Ok(())
}

#[test]
fn what_drive_does_not_have_is_reported() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    bench.backup(&google)??;
    let never = bench.add("sin respaldo.pdf", 200)?;
    let files = bench.library.store().files()?;
    for file in &files {
        fs::remove_file(bench.library.path_of(&file.relative_path))?;
    }
    // Lo que haya en su sitio, aunque sea otra cosa, no se toca.
    let annotated = bench.library.path_of(&files[1].relative_path);
    fs::write(&annotated, "%PDF-1.4 con notas")?;

    let report = google
        .drive()?
        .download_missing(&mut bench.library, &mut |_| {})?;
    assert_eq!(report.downloaded, 1);
    assert!(
        matches!(report.failed.as_slice(), [(file, DriveError::NotFound)] if file.id == never.id)
    );
    assert_eq!(fs::read(annotated)?, b"%PDF-1.4 con notas");
    Ok(())
}
