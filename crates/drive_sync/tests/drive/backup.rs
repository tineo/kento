use std::fs;

use kento_core::SyncStatus;
use kento_drive_sync::{DriveError, Progress};

use crate::{
    Bench, TestResult, decompressed,
    google::{Fault, Google},
};

#[test]
fn the_first_backup_uploads_everything_and_the_second_nothing() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    let report = bench.backup(&google)??;
    assert!(report.database);
    assert_eq!((report.uploaded, report.failed.len()), (2, 0));
    bench.assert_backed_up(&google, "primero")?;
    let database = google.world().kind("database").remove(0);
    assert_eq!(database.name, "mi biblioteca.kento.db.gz");
    assert!(decompressed(&database.content)?.starts_with(b"SQLite format 3\0"));

    let before = google.world().received;
    bench.reopen()?;
    let report = bench.backup(&google)??;
    assert!(!report.database);
    assert_eq!((report.uploaded, report.failed.len()), (0, 0));
    assert_eq!(google.world().received, before, "volvió a subir algo");
    Ok(())
}

#[test]
fn only_what_changed_goes_up() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    bench.backup(&google)??;
    let copy = google.world().kind("database").remove(0).id;

    let item = bench.library.store().files()?[0].item_id;
    bench.library.store_mut().tag_item(item, "agua")?;
    let report = bench.backup(&google)??;
    assert!(report.database);
    assert_eq!(report.uploaded, 0);
    bench.assert_backed_up(&google, "etiqueta")?;
    // Es una versión nueva de la misma copia, no otra.
    assert_eq!(google.world().kind("database")[0].id, copy);

    bench.add("nuevo.pdf", 300)?;
    let report = bench.backup(&google)??;
    assert!(report.database);
    assert_eq!(report.uploaded, 1);
    bench.assert_backed_up(&google, "PDF nuevo")
}

/// El mismo PDF ya lo subió la biblioteca de otro equipo.
#[test]
fn what_is_already_in_drive_is_not_uploaded_again() -> TestResult {
    let google = Google::start()?;
    let mut first = Bench::with_two_pdfs()?;
    first.backup(&google)??;
    let mut second = Bench::new()?;
    second.add("con otro nombre.pdf", 100)?;
    let report = second.backup(&google)??;
    assert!(report.database);
    assert_eq!(report.uploaded, 0);
    let file = &second.library.store().files()?[0];
    assert_eq!(file.sync_status, SyncStatus::Synced);

    let world = google.world();
    assert_eq!(world.kind("pdf").len(), 2);
    assert_eq!(world.kind("folder").len(), 1);
    // Pero cada biblioteca tiene su copia de la base: una no pisa la de la otra.
    assert_eq!(world.kind("database").len(), 2);
    Ok(())
}

#[test]
fn whatever_happens_to_a_pdf_in_drive_it_gets_its_copy_back() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    bench.backup(&google)??;
    let ids: Vec<String> = google
        .world()
        .kind("pdf")
        .into_iter()
        .map(|pdf| pdf.id)
        .collect();

    // Uno a la papelera y el otro borrado del todo.
    google.world().file(&ids[0]).ok_or("falta")?.trashed = true;
    google.world().files.retain(|file| file.id != ids[1]);
    bench.reopen()?;
    assert_eq!(bench.backup(&google)??.uploaded, 2);
    bench.assert_backed_up(&google, "papelera")?;
    assert!(
        google
            .world()
            .file(&ids[0])
            .is_some_and(|file| file.trashed)
    );

    // Anotado en Drive: lo anotado se respeta, y el original vuelve a estar.
    let id = google.world().kind("pdf").remove(0).id;
    google.world().file(&id).ok_or("falta")?.content = b"%PDF-1.4 con notas".to_vec();
    assert_eq!(bench.backup(&google)??.uploaded, 1);
    let world = google.world();
    let pdfs = world.kind("pdf");
    assert_eq!(pdfs.len(), 3);
    assert!(
        pdfs.iter()
            .any(|pdf| pdf.id == id && pdf.content == b"%PDF-1.4 con notas")
    );
    for file in bench.library.store().files()? {
        let copy = pdfs
            .iter()
            .find(|pdf| Some(&pdf.id) == file.drive_file_id.as_ref());
        assert_eq!(copy.ok_or("sin copia")?.sha256()?, file.sha256);
    }
    Ok(())
}

/// El PDF lo comparten dos bibliotecas. Alguien lo anota en Drive y una de ellas vuelve a
/// subir el original: la otra tiene que enterarse de dónde está ahora.
#[test]
fn a_shared_pdf_is_followed_to_its_new_copy() -> TestResult {
    let google = Google::start()?;
    let (mut first, mut second) = (Bench::new()?, Bench::new()?);
    for bench in [&mut first, &mut second] {
        bench.add("compartido.pdf", 100)?;
        bench.backup(&google)??;
    }
    let id = google.world().kind("pdf").remove(0).id;
    google.world().file(&id).ok_or("falta")?.content = b"%PDF-1.4 con notas".to_vec();
    assert_eq!(first.backup(&google)??.uploaded, 1);
    assert_eq!(second.backup(&google)??.uploaded, 0);
    let copy = |bench: &Bench| -> TestResult<Option<String>> {
        Ok(bench.library.store().files()?.remove(0).drive_file_id)
    };
    assert_ne!(copy(&second)?, Some(id));
    assert_eq!(copy(&second)?, copy(&first)?);
    Ok(())
}

/// Lo que Drive dice tener se compara con lo que se quiso subir.
#[test]
fn a_copy_that_went_wrong_does_not_count() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::new()?;
    bench.backup(&google)??;
    bench.add("corto.pdf", 100)?;
    // El único trozo del PDF: antes van las peticiones de la base.
    let chunk = google.world().log.len() + 7;
    google.world().faults.insert(chunk, Fault::Mistaken);
    let report = bench.backup(&google)??;
    assert!(google.world().log[chunk].contains("bytes 0-99/100"));
    let failed = report.failed.as_slice();
    assert!(matches!(failed, [(_, DriveError::Mismatch)]), "{failed:?}");
    let file = bench.library.store().files()?.remove(0);
    assert_eq!(file.sync_status, SyncStatus::Error);

    // La próxima vez sube bien, con otro id.
    assert_eq!(bench.backup(&google)??.uploaded, 1);
    let copy = bench.library.store().files()?.remove(0).drive_file_id;
    assert_ne!(copy, file.drive_file_id);
    let copy = google.world().file(&copy.ok_or("sin copia")?).cloned();
    assert_eq!(copy.ok_or("falta")?.sha256()?, file.sha256);
    Ok(())
}

/// Drive no siempre da la huella de un archivo. Sin ella tampoco se sube nada dos veces.
#[test]
fn missing_checksums_do_not_cause_duplicates() -> TestResult {
    let google = Google::start()?;
    google.world().hides_checksums = true;
    let mut bench = Bench::with_two_pdfs()?;
    let report = bench.backup(&google)??;
    assert_eq!(
        (report.database, report.uploaded, report.failed.len()),
        (true, 2, 0)
    );

    let before = google.world().received;
    let report = bench.backup(&google)??;
    assert_eq!(
        (report.database, report.uploaded, report.failed.len()),
        (false, 0, 0)
    );
    assert_eq!(google.world().received, before);

    let item = bench.library.store().files()?[0].item_id;
    for tag in ["agua", "oro"] {
        bench.library.store_mut().tag_item(item, tag)?;
        assert!(bench.backup(&google)??.database);
        bench.assert_backed_up(&google, tag)?;
    }
    let folder = tempfile::tempdir()?;
    let drive = google.drive()?;
    let copies = drive.copies()?;
    let (library, report) = drive.restore(&copies[0], folder.path(), &mut |_| {})?;
    assert_eq!((report.downloaded, report.failed.len()), (2, 0));
    assert_eq!(library.store().files()?.len(), 2);
    Ok(())
}

#[test]
fn a_database_copy_in_the_trash_does_not_count() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    bench.backup(&google)??;
    let copy = google.world().kind("database").remove(0);
    google.world().file(&copy.id).ok_or("falta")?.trashed = true;
    let report = bench.backup(&google)??;
    assert_eq!((report.database, report.uploaded), (true, 0));
    bench.assert_backed_up(&google, "otra copia")?;
    // La de la papelera se queda como estaba.
    let trashed = google.world().file(&copy.id).cloned();
    assert_eq!(trashed.ok_or("falta")?.content, copy.content);
    Ok(())
}

#[test]
fn moving_or_renaming_things_in_drive_changes_nothing() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    bench.backup(&google)??;
    for file in &mut google.world().files {
        file.name = "otro nombre".into();
        file.folder = None;
    }
    let before = google.world().received;
    let report = bench.backup(&google)??;
    assert_eq!((report.database, report.uploaded), (false, 0));
    assert_eq!(google.world().received, before);
    Ok(())
}

/// Dos equipos con la misma biblioteca, copiada con todo: ninguno pisa la base del otro.
#[test]
fn two_computers_never_overwrite_each_other() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    bench.backup(&google)??;
    let mut other = bench.duplicate()?;

    let item = bench.library.store().files()?[0].item_id;
    for (bench, tag) in [(&mut bench, "casa"), (&mut other, "oficina")] {
        bench.library.store_mut().tag_item(item, tag)?;
        assert!(bench.backup(&google)??.database);
    }
    let contents = |google: &Google| -> Vec<Vec<u8>> {
        let databases = google.world().kind("database");
        databases
            .into_iter()
            .map(|database| database.content)
            .collect()
    };
    assert_eq!(contents(&google).len(), 2);
    assert!(contents(&google).contains(&bench.compressed()?));
    assert!(contents(&google).contains(&other.compressed()?));

    // Y a partir de ahí, cada uno sigue con la suya.
    for tag in ["agua", "oro"] {
        for bench in [&mut bench, &mut other] {
            bench.library.store_mut().tag_item(item, tag)?;
            assert!(bench.backup(&google)??.database);
        }
    }
    assert_eq!(contents(&google).len(), 2);
    assert!(contents(&google).contains(&bench.compressed()?));
    assert!(contents(&google).contains(&other.compressed()?));
    Ok(())
}

#[test]
fn a_damaged_pdf_never_reaches_drive_nor_stops_the_others() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    let missing = bench.add("perdido.pdf", 200)?;
    let files = bench.library.store().files()?;
    let damaged = bench.library.path_of(&files[0].relative_path);
    let original = fs::read(&damaged)?;
    fs::write(&damaged, "%PDF-1.4 dañado")?;
    fs::remove_file(bench.library.path_of(&missing.relative_path))?;

    let report = bench.backup(&google)??;
    assert_eq!(report.uploaded, 1);
    let failed: Vec<&str> = report
        .failed
        .iter()
        .map(|(file, _)| file.original_name.as_str())
        .collect();
    assert_eq!(failed, ["largo.pdf", "perdido.pdf"]);
    let files = bench.library.store().files()?;
    let errors: Vec<&str> = files
        .iter()
        .filter_map(|file| file.sync_error.as_deref())
        .collect();
    assert!(
        errors[0].contains("ya no es el PDF que se añadió"),
        "{errors:?}"
    );
    assert!(errors[1].contains("no se pudo leer"), "{errors:?}");
    assert_eq!(files[0].sync_status, SyncStatus::Error);
    assert_eq!(google.world().kind("pdf").len(), 1);

    // Con el PDF de vuelta en su sitio, sube como si nada.
    fs::write(&damaged, original)?;
    assert_eq!(bench.backup(&google)??.uploaded, 1);
    assert_eq!(
        bench.library.store().files()?[0].sync_status,
        SyncStatus::Synced
    );
    Ok(())
}

#[test]
fn a_full_drive_stops_the_backup_but_the_database_is_safe() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    google.world().quota = Some(100_000);
    assert!(matches!(bench.backup(&google)?, Err(DriveError::Full)));
    assert_eq!(google.world().kind("database").len(), 1);
    assert_eq!(google.world().kind("pdf").len(), 0);
    let files = bench.library.store().files()?;
    assert!(
        files
            .iter()
            .all(|file| file.sync_status == SyncStatus::Pending)
    );

    google.world().quota = None;
    assert_eq!(bench.backup(&google)??.uploaded, 2);
    bench.assert_backed_up(&google, "con espacio")
}

#[test]
fn a_revoked_session_asks_to_sign_in_again() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    google.world().revoked = true;
    assert!(matches!(bench.backup(&google)?, Err(DriveError::Expired)));
    Ok(())
}

/// Google explica en inglés qué falta por configurar: hay que enseñarlo tal cual.
#[test]
fn googles_explanation_is_shown() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    let refused = Fault::Refused(403, "accessNotConfigured");
    google.world().faults.insert(1, refused);
    match bench.backup(&google)? {
        Err(DriveError::Refused(message)) => assert_eq!(message, "Motivo: accessNotConfigured."),
        other => return Err(format!("se esperaba un rechazo: {other:?}").into()),
    }
    Ok(())
}

#[test]
fn progress_goes_from_nothing_to_everything() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    let mut seen = Vec::new();
    google
        .drive()?
        .backup(&mut bench.library, &mut |progress| {
            let Progress {
                name,
                number,
                total,
                bytes,
                size,
            } = progress;
            seen.push((name.to_owned(), number, total, bytes * 100 / size));
        })?;
    let seen: Vec<_> = seen
        .iter()
        .map(|(name, n, of, done)| (name.as_str(), *n, *of, *done))
        .collect();
    assert_eq!(
        seen,
        [
            ("mi biblioteca.kento.db.gz", 1, 1, 100),
            ("largo.pdf", 1, 2, 49),
            ("largo.pdf", 1, 2, 99),
            ("largo.pdf", 1, 2, 100),
            ("corto.pdf", 2, 2, 100),
        ]
    );
    Ok(())
}
