//! Lo que importa del respaldo: se corte donde se corte, al repetirlo no falta ni sobra nada.

use std::{
    fs::File,
    sync::{Mutex, PoisonError},
    thread,
    time::Duration,
};

use kento_core::Library;
use kento_drive_sync::{Drive, DriveConfig, DriveError};

use crate::{
    Bench, TestResult,
    google::{Fault, Google, UNIT},
};

/// Cuántas peticiones hace un respaldo sin contratiempos.
fn requests_of_a_backup() -> TestResult<usize> {
    let google = Google::start()?;
    Bench::with_two_pdfs()?.backup(&google)??;
    Ok(google.world().log.len())
}

/// Se va la luz en cada punto posible, antes o después de que Drive haga caso. Al volver,
/// desde otro proceso, el respaldo se completa sin duplicar nada.
#[test]
fn it_can_be_cut_at_any_point() -> TestResult {
    let total = requests_of_a_backup()?;
    assert!(total >= 12, "{total}");
    let cases = (0..total).flat_map(|n| [(n, Fault::Lost), (n, Fault::Unanswered)]);
    let cases = cases.flat_map(|(n, fault)| [(n, fault, false), (n, fault, true)]);
    in_parallel(cases, |(n, fault, edited)| {
        let context = format!("petición {n} de {total}, {fault:?}, con cambios: {edited}");
        let google = Google::start()?;
        let mut bench = Bench::with_two_pdfs()?;
        google.world().faults.insert(n, fault);
        google.world().down_from = Some(n + 1);
        let interrupted = bench.backup(&google)?;
        assert!(
            matches!(interrupted, Err(DriveError::Unreachable(_))),
            "{context}: {interrupted:?}"
        );

        google.world().down_from = None;
        bench.reopen()?;
        if edited {
            let item = bench.library.store().files()?[0].item_id;
            bench.library.store_mut().tag_item(item, "agua")?;
        }
        bench.backup(&google)??;
        bench.assert_backed_up(&google, &context)?;

        let before = google.world().received;
        bench.reopen()?;
        bench.backup(&google)??;
        assert_eq!(
            google.world().received,
            before,
            "{context}: subió algo de más"
        );
        Ok(())
    })
}

/// Lo mismo cuando Drive tarda en listar lo recién subido y, las primeras veces que se le
/// pregunta por ello, dice que no existe.
#[test]
fn a_slow_listing_does_not_cause_duplicates() -> TestResult {
    let total = requests_of_a_backup()?;
    in_parallel(0..total, |n| {
        let context = format!("petición {n} de {total}");
        let google = Google::start()?;
        let mut bench = Bench::with_two_pdfs()?;
        google.world().slow_to_show = 2;
        google.world().faults.insert(n, Fault::Unanswered);
        google.world().down_from = Some(n + 1);
        assert!(bench.backup(&google)?.is_err(), "{context}");
        google.world().down_from = None;
        google.world().listed_until = Some(0);
        bench.reopen()?;
        bench.backup(&google)??;

        let before = google.world().received;
        bench.reopen()?;
        bench.backup(&google)??;
        let world = google.world();
        assert_eq!(world.received, before, "{context}: subió algo de más");
        assert_eq!(world.kind("pdf").len(), 2, "{context}");
        assert_eq!(world.kind("database").len(), 1, "{context}");
        Ok(())
    })
}

/// Un tropiezo suelto en cada petición: el respaldo se repone solo.
#[test]
fn a_passing_failure_is_not_even_noticed() -> TestResult {
    let faults = [
        Fault::Lost,
        Fault::Unanswered,
        Fault::Cut(0),
        Fault::Cut(UNIT / 2),
        Fault::Truncated(5),
        Fault::Refused(503, "backendError"),
        Fault::Refused(429, "rateLimitExceeded"),
        Fault::Refused(403, "userRateLimitExceeded"),
        Fault::Refused(401, "authError"),
    ];
    let cases = (0..requests_of_a_backup()?).flat_map(|n| faults.map(|fault| (n, fault)));
    // El servidor de sesiones no contesta con los errores de Drive.
    let cases = cases.filter(|(n, fault)| *n > 0 || !matches!(fault, Fault::Refused(400..500, _)));
    in_parallel(cases, |(n, fault)| {
        let context = format!("petición {n}, {fault:?}");
        let google = Google::start()?;
        let mut bench = Bench::with_two_pdfs()?;
        google.world().faults.insert(n, fault);
        let report = bench.backup(&google)?;
        let report = report.map_err(|error| format!("{context}: {error}"))?;
        assert_eq!((report.uploaded, report.failed.len()), (2, 0), "{context}");
        bench.assert_backed_up(&google, &context)
    })
}

/// Un archivo de veinte trozos con cortes cada poco: solo se repite lo que no llegó.
#[test]
fn a_long_upload_continues_where_it_was() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::new()?;
    bench.backup(&google)??;
    let size = 20 * UNIT;
    bench.add("muy largo.pdf", size)?;
    let start = google.world().log.len();
    let before = google.world().received;
    for n in (start + 10..start + 50).step_by(6) {
        google.world().faults.insert(n, Fault::Cut(UNIT));
        google.world().faults.insert(n + 3, Fault::Lost);
    }
    assert_eq!(bench.backup(&google)??.uploaded, 1);
    bench.assert_backed_up(&google, "cortes")?;
    let received = google.world().received - before;
    assert!(
        received < size + 2 * UNIT,
        "llegaron {received} bytes de {size}"
    );
    Ok(())
}

/// Si Drive olvida una subida a medias, se empieza de nuevo.
#[test]
fn a_forgotten_upload_starts_over() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::new()?;
    bench.backup(&google)??;
    bench.add("largo.pdf", 3 * UNIT)?;
    // El segundo trozo del PDF: antes van las peticiones de la base.
    let chunk = google.world().log.len() + 8;
    let forgotten = Fault::Refused(404, "notFound");
    google.world().faults.insert(chunk, forgotten);
    assert_eq!(bench.backup(&google)??.uploaded, 1);
    bench.assert_backed_up(&google, "olvidada")?;
    assert!(google.world().log[chunk].contains("bytes 262144-"));
    Ok(())
}

/// Si los trozos no llegan nunca, no se insiste sin fin.
#[test]
fn an_upload_that_never_advances_is_given_up() -> TestResult {
    for fault in [
        Fault::Lost,
        Fault::Cut(0),
        Fault::Refused(503, "backendError"),
        Fault::Refused(404, "notFound"),
    ] {
        let google = Google::start()?;
        let mut bench = Bench::with_two_pdfs()?;
        google.world().every_chunk = Some(fault);
        let result = bench.backup(&google)?;
        assert!(
            matches!(result, Err(DriveError::Busy)),
            "{fault:?}: {result:?}"
        );
        let requests = google.world().log.len();
        assert!(requests < 30, "{fault:?}: {requests} peticiones");

        google.world().every_chunk = None;
        assert_eq!(bench.backup(&google)??.uploaded, 2);
        bench.assert_backed_up(&google, "al final")?;
    }
    Ok(())
}

/// Drive puede ir cambiando la dirección a la que mandar los trozos.
#[test]
fn an_upload_follows_its_address() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    google.world().moving = true;
    google.world().faults.insert(8, Fault::Cut(0));
    assert_eq!(bench.backup(&google)??.uploaded, 2);
    bench.assert_backed_up(&google, "de un sitio a otro")
}

/// Drive solo admite trozos múltiplos de 256 KiB: cualquier otro tamaño se redondea.
#[test]
fn chunks_have_a_size_that_drive_accepts() -> TestResult {
    for chunk_size in [1, UNIT + 1] {
        let google = Google::start()?;
        let mut bench = Bench::with_two_pdfs()?;
        let config = DriveConfig {
            chunk_size,
            ..google.config()
        };
        let report = Drive::connect(google.session()?, config)?;
        let report = report.backup(&mut bench.library, &mut |_| {})?;
        assert_eq!(
            (report.uploaded, report.failed.len()),
            (2, 0),
            "{chunk_size}"
        );
        bench.assert_backed_up(&google, "trozos")?;
    }
    Ok(())
}

#[test]
fn two_backups_at_once_do_not_get_in_the_way() -> TestResult {
    let google = Google::start()?;
    let mut bench = Bench::with_two_pdfs()?;
    let other = File::create(bench.root().join("respaldo.lock"))?;
    other.lock()?;
    assert!(matches!(
        bench.backup(&google)?,
        Err(DriveError::InProgress)
    ));
    let result = google
        .drive()?
        .download_missing(&mut bench.library, &mut |_| {});
    assert!(matches!(result, Err(DriveError::InProgress)));
    assert_eq!(google.world().log.len(), 0);
    drop(other);

    // Los dos quieren hacerlo todo; cada uno espera su turno.
    let root = bench.root();
    in_parallel(0..4, |_| {
        let mut library = Library::open(&root)?;
        loop {
            match google.drive()?.backup(&mut library, &mut |_| {}) {
                Err(DriveError::InProgress) => thread::sleep(Duration::from_millis(5)),
                result => return Ok(result.map(drop)?),
            }
        }
    })?;
    bench.reopen()?;
    bench.assert_backed_up(&google, "a la vez")
}

/// Hace la prueba con cada caso, varios a la vez.
fn in_parallel<T: Send>(
    cases: impl Iterator<Item = T> + Send,
    test: impl Fn(T) -> TestResult + Sync,
) -> TestResult {
    let cases = Mutex::new(cases);
    let next = || cases.lock().unwrap_or_else(PoisonError::into_inner).next();
    thread::scope(|scope| {
        let work = || -> Result<(), String> {
            while let Some(case) = next() {
                test(case).map_err(|error| error.to_string())?;
            }
            Ok(())
        };
        let workers: Vec<_> = (0..4).map(|_| scope.spawn(work)).collect();
        for worker in workers {
            worker.join().map_err(|_| "falló un caso")??;
        }
        Ok(())
    })
}
