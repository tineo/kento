//! La ingesta de PDF en una biblioteca en disco, con un extractor de mentira.

use std::{
    cell::{Cell, RefCell},
    error::Error,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use kento_core::{
    Contributor, Doi, Extraction, Extractor, ExtractorError, FileRecord, Ingested, ItemData,
    ItemFilter, ItemId, ItemType, Library, LibraryError, MatchReason, Proposal, Refreshed,
    ReviewStatus, Source, StoreError,
};
use tempfile::TempDir;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

/// Responde siempre lo mismo y cuenta cuántas veces se le pregunta.
#[derive(Default)]
struct Scripted {
    extraction: Extraction,
    fails: bool,
    calls: Cell<u32>,
    read: RefCell<PathBuf>,
}

impl Extractor for Scripted {
    fn extract(&self, pdf: &Path) -> Result<Extraction, ExtractorError> {
        self.calls.set(self.calls.get() + 1);
        assert!(pdf.is_file(), "se extrae de un archivo que existe");
        self.read.replace(pdf.to_owned());
        if self.fails {
            return Err("falta un programa".into());
        }
        Ok(self.extraction.clone())
    }
}

struct Bench {
    folder: TempDir,
    library: Library,
}

impl Bench {
    fn new() -> TestResult<Self> {
        let folder = tempfile::tempdir()?;
        let library = Library::open(&folder.path().join("mi biblioteca"))?;
        Ok(Self { folder, library })
    }

    fn write(&self, name: &str, content: &str) -> TestResult<PathBuf> {
        let path = self.folder.path().join(name);
        fs::write(&path, content)?;
        Ok(path)
    }

    /// Todos los archivos bajo `files/`, temporales incluidos.
    fn stored(&self) -> TestResult<Vec<PathBuf>> {
        let mut found = Vec::new();
        let mut pending = vec![self.folder.path().join("mi biblioteca/files")];
        while let Some(folder) = pending.pop() {
            for entry in fs::read_dir(folder)? {
                let path = entry?.path();
                if path.is_dir() {
                    pending.push(path);
                } else {
                    found.push(path);
                }
            }
        }
        Ok(found)
    }

    fn only_file(&self) -> TestResult<FileRecord> {
        let store = self.library.store();
        let items = store.list_items(&ItemFilter::default())?;
        let [item] = items.as_slice() else {
            return Err(format!("se esperaba un item: {items:?}").into());
        };
        let mut files = store.item(item.id)?.ok_or("falta")?.files;
        assert_eq!(files.len(), 1);
        files.pop().ok_or_else(|| "sin archivo".into())
    }
}

fn thesis_seen_by_two_sources() -> TestResult<Extraction> {
    let from_pdf = ItemData {
        title: Some("MINERÍA EN PUNO".into()),
        institution: Some("Universidad Nacional del Altiplano".into()),
        advisors: vec![Contributor::literal("Rosa Núñez")?],
        ..ItemData::new(ItemType::Thesis)
    };
    let from_crossref = ItemData {
        title: Some("Minería en Puno".into()),
        doi: Some(Doi::parse("10.1/x")?),
        ..ItemData::new(ItemType::Thesis)
    };
    Ok(Extraction {
        proposals: vec![
            Proposal {
                source: Source::Crossref,
                data: from_crossref,
            },
            Proposal {
                source: Source::Pdf,
                data: from_pdf,
            },
        ],
        text: "Los relaves contienen mercurio".into(),
        warnings: vec!["OpenAlex no respondió".into()],
        incomplete: true,
    })
}

/// En la base va la llave con la que se cifra lo que llega a los paneles de Google Docs.
#[cfg(unix)]
#[test]
fn only_its_owner_can_read_a_library() -> TestResult {
    use std::os::unix::fs::PermissionsExt;

    let Bench { folder, library } = Bench::new()?;
    let root = library.root().to_owned();
    let files = ["kento.db", "kento.db-wal", "kento.db-shm"].map(|name| root.join(name));
    let mode =
        |file: &Path| -> TestResult<u32> { Ok(fs::metadata(file)?.permissions().mode() & 0o777) };
    for file in &files {
        assert_eq!(mode(file)?, 0o600, "{}", file.display());
    }

    // Una de antes, que además sigue abierta con la versión anterior.
    for file in &files {
        fs::set_permissions(file, fs::Permissions::from_mode(0o644))?;
    }
    let again = Library::open(&root)?;
    for file in &files {
        assert_eq!(mode(file)?, 0o600, "{}", file.display());
    }

    // Quita permisos, no los da: esta es de solo lectura.
    drop((library, again));
    fs::set_permissions(&files[0], fs::Permissions::from_mode(0o444))?;
    let _ = Library::open(&root);
    assert_eq!(mode(&files[0])?, 0o400);
    drop(folder);
    Ok(())
}

#[test]
fn a_new_pdf_becomes_a_draft_with_everything_known_about_it() -> TestResult {
    let mut bench = Bench::new()?;
    let pdf = bench.write("Tesis final (2).pdf", "%PDF-1.4 contenido")?;
    let extractor = Scripted {
        extraction: thesis_seen_by_two_sources()?,
        ..Scripted::default()
    };

    let Ingested::Added {
        item,
        file,
        warnings,
        incomplete,
        matches,
    } = bench.library.ingest(&pdf, &extractor)?
    else {
        return Err("no se añadió".into());
    };
    assert_eq!(warnings, ["OpenAlex no respondió"]);
    assert!(incomplete);
    assert_eq!(matches, []);
    // El original podría cambiar mientras se lee; la copia, no.
    assert!(
        extractor
            .read
            .borrow()
            .starts_with(bench.folder.path().join("mi biblioteca"))
    );

    let store = bench.library.store();
    let saved = store.item(item)?.ok_or("falta")?;
    assert_eq!(saved.review_status, ReviewStatus::Draft);
    assert_eq!(saved.data.title.as_deref(), Some("Minería en Puno"));
    assert_eq!(
        saved.data.institution.as_deref(),
        Some("Universidad Nacional del Altiplano")
    );
    assert_eq!(store.proposals(item)?, extractor.extraction.proposals);
    assert_eq!(store.search("mercurio", 5)?.len(), 1);

    let record = &saved.files[0];
    assert_eq!(record.id, file);
    assert_eq!(record.original_name, "Tesis final (2).pdf");
    assert_eq!(record.size_bytes.get(), 18);
    let copy = bench.library.path_of(&record.relative_path);
    assert_eq!(fs::read(copy)?, fs::read(&pdf)?);
    assert_eq!(bench.stored()?.len(), 1);
    Ok(())
}

#[test]
fn the_same_pdf_is_recognised_whatever_its_name() -> TestResult {
    let mut bench = Bench::new()?;
    let first = bench.write("a.pdf", "%PDF-1.4 igual")?;
    let second = bench.write("copia (1).pdf", "%PDF-1.4 igual")?;
    let extractor = Scripted::default();

    bench.library.ingest(&first, &extractor)?;
    let original = bench.only_file()?;
    assert_eq!(
        bench.library.ingest(&second, &extractor)?,
        Ingested::Duplicate(original)
    );
    assert_eq!(
        extractor.calls.get(),
        1,
        "un duplicado no se vuelve a extraer"
    );
    assert_eq!(bench.stored()?.len(), 1);
    Ok(())
}

/// Otra versión de la misma obra: el PDF es distinto, pero el DOI es el mismo.
#[test]
fn another_version_of_the_same_work_is_reported() -> TestResult {
    let mut bench = Bench::new()?;
    let extractor = Scripted {
        extraction: thesis_seen_by_two_sources()?,
        ..Scripted::default()
    };
    let first = bench.write("preprint.pdf", "%PDF-1.4 preprint")?;
    let second = bench.write("publicado.pdf", "%PDF-1.4 publicado")?;
    let Ingested::Added { item: original, .. } = bench.library.ingest(&first, &extractor)? else {
        return Err("no se añadió".into());
    };
    let Ingested::Added { matches, .. } = bench.library.ingest(&second, &extractor)? else {
        return Err("no se añadió".into());
    };
    let [found] = matches.as_slice() else {
        return Err(format!("se esperaba una coincidencia: {matches:?}").into());
    };
    assert_eq!(found.item.id, original);
    assert_eq!(found.reasons, [MatchReason::Doi, MatchReason::Title]);
    Ok(())
}

/// Al añadirlo solo contestó el propio PDF, y más tarde también Crossref.
#[test]
fn a_work_can_be_asked_about_again() -> TestResult {
    let mut bench = Bench::new()?;
    let pdf = bench.write("tesis.pdf", "%PDF-1.4 tesis")?;
    let complete = thesis_seen_by_two_sources()?;
    let mut poor = complete.clone();
    poor.proposals.remove(0);
    poor.text = "solo la portada".into();
    let scripted = |extraction| Scripted {
        extraction,
        ..Scripted::default()
    };
    let Ingested::Added { item, .. } = bench.library.ingest(&pdf, &scripted(poor))? else {
        return Err("no se añadió".into());
    };
    let title = |library: &Library| -> TestResult<Option<String>> {
        Ok(library.store().item(item)?.ok_or("falta")?.data.title)
    };
    assert_eq!(title(&bench.library)?.as_deref(), Some("MINERÍA EN PUNO"));

    // OpenAlex sigue sin contestar: hay que saberlo para insistir.
    let refreshed = bench.library.refresh(item, &scripted(complete.clone()))?;
    assert!(refreshed.incomplete);
    assert_eq!(refreshed.warnings, ["OpenAlex no respondió"]);

    let mut answered = complete;
    answered.warnings.clear();
    answered.incomplete = false;
    let refreshed = bench.library.refresh(item, &scripted(answered))?;
    assert_eq!(refreshed, Refreshed::default());
    assert_eq!(title(&bench.library)?.as_deref(), Some("Minería en Puno"));
    assert_eq!(bench.library.store().proposals(item)?.len(), 2);
    assert_eq!(bench.library.store().search("mercurio", 5)?.len(), 1);

    // Sin el PDF en su sitio no hay qué leer, y nada cambia.
    let file = bench.only_file()?;
    fs::remove_file(bench.library.path_of(&file.relative_path))?;
    let result = bench.library.refresh(item, &Scripted::default());
    assert!(matches!(result, Err(LibraryError::Read { .. })));
    assert_eq!(bench.library.store().proposals(item)?.len(), 2);
    let result = bench.library.refresh(ItemId(99), &Scripted::default());
    assert!(matches!(
        result,
        Err(LibraryError::Store(StoreError::ItemNotFound(_)))
    ));
    Ok(())
}

#[test]
fn a_pdf_nobody_understands_still_gets_in() -> TestResult {
    let mut bench = Bench::new()?;
    let pdf = bench.write("escaneado.pdf", "basura antes %PDF-1.4 imágenes")?;
    bench.library.ingest(&pdf, &Scripted::default())?;
    let items = bench.library.store().list_items(&ItemFilter::default())?;
    assert_eq!(items.len(), 1);
    assert_eq!(
        (items[0].item_type, &items[0].title),
        (ItemType::Other, &None)
    );
    Ok(())
}

#[test]
fn nothing_is_left_behind_when_ingestion_fails() -> TestResult {
    let mut bench = Bench::new()?;
    let word = bench.write("tesis.docx.pdf", "PK no soy un pdf")?;
    let empty = bench.write("vacío.pdf", "")?;
    for path in [word, empty] {
        assert!(matches!(
            bench.library.ingest(&path, &Scripted::default()),
            Err(LibraryError::NotAPdf(reported)) if reported == path
        ));
    }
    let missing = bench.folder.path().join("no existe.pdf");
    assert!(matches!(
        bench.library.ingest(&missing, &Scripted::default()),
        Err(LibraryError::Read { path, .. }) if path == missing
    ));
    let good = bench.write("a.pdf", "%PDF-1.4")?;
    let broken = Scripted {
        fails: true,
        ..Scripted::default()
    };
    assert!(matches!(
        bench.library.ingest(&good, &broken),
        Err(LibraryError::Extract(_))
    ));

    assert!(bench.stored()?.is_empty());
    assert_eq!(
        bench.library.store().list_items(&ItemFilter::default())?,
        []
    );
    Ok(())
}

/// Quien anota un PDF dentro de la biblioteca cambia su contenido, pero no su
/// nombre. Volver a añadir el original no puede llevarse esas notas.
#[test]
fn an_existing_file_is_never_overwritten() -> TestResult {
    let mut bench = Bench::new()?;
    let pdf = bench.write("a.pdf", "%PDF-1.4 original")?;
    bench.library.ingest(&pdf, &Scripted::default())?;
    let record = bench.only_file()?;
    let annotated = bench.library.path_of(&record.relative_path);
    fs::write(&annotated, "%PDF-1.4 original con mis notas")?;
    bench.library.store_mut().delete_item(record.item_id)?;

    bench.library.ingest(&pdf, &Scripted::default())?;
    let again = bench.only_file()?;
    assert_ne!(again.relative_path, record.relative_path);
    assert_eq!(
        fs::read_to_string(&annotated)?,
        "%PDF-1.4 original con mis notas"
    );
    assert_eq!(
        fs::read(bench.library.path_of(&again.relative_path))?,
        fs::read(&pdf)?
    );
    Ok(())
}

/// Si una ingesta se cortó tras copiar el PDF y antes de registrarlo, repetirla
/// aprovecha esa copia.
#[test]
fn an_unregistered_copy_is_reused() -> TestResult {
    let mut bench = Bench::new()?;
    let pdf = bench.write("a.pdf", "%PDF-1.4 original")?;
    bench.library.ingest(&pdf, &Scripted::default())?;
    let record = bench.only_file()?;
    bench.library.store_mut().delete_item(record.item_id)?;

    bench.library.ingest(&pdf, &Scripted::default())?;
    assert_eq!(bench.only_file()?.relative_path, record.relative_path);
    assert_eq!(bench.stored()?.len(), 1);
    Ok(())
}

#[test]
fn a_removed_work_leaves_only_the_original() -> TestResult {
    let mut bench = Bench::new()?;
    let (a, b) = (
        bench.write("a.pdf", "%PDF-1.4 a")?,
        bench.write("b.pdf", "%PDF-1.4 b")?,
    );
    let Ingested::Added { item, .. } = bench.library.ingest(&a, &Scripted::default())? else {
        return Err("ya estaba".into());
    };
    bench.library.ingest(&b, &Scripted::default())?;
    bench.library.remove(item)?;
    assert_eq!(bench.only_file()?.original_name, "b.pdf");
    assert_eq!(bench.stored()?.len(), 1);
    assert!(a.exists());
    assert!(matches!(
        bench.library.remove(item),
        Err(LibraryError::Store(StoreError::ItemNotFound(id))) if id == item
    ));

    // Que el PDF ya no esté no impide borrar la obra.
    let record = bench.only_file()?;
    fs::remove_file(bench.library.path_of(&record.relative_path))?;
    bench.library.remove(record.item_id)?;
    assert_eq!(bench.library.store().files()?, []);
    Ok(())
}

/// Restaurar en otro equipo: primero la base y luego los PDF que faltan.
#[test]
fn a_library_is_rebuilt_from_a_copy_of_its_database() -> TestResult {
    let mut bench = Bench::new()?;
    let pdf = bench.write("tesis.pdf", "%PDF-1.4 tesis")?;
    let extractor = Scripted {
        extraction: thesis_seen_by_two_sources()?,
        ..Scripted::default()
    };
    bench.library.ingest(&pdf, &extractor)?;
    let file = bench.only_file()?;
    let copy = bench.folder.path().join("copia.db");
    bench.library.store().snapshot(&copy)?;

    let root = bench.folder.path().join("otro equipo/biblioteca");
    let restored = Library::restore(&root, &mut fs::File::open(&copy)?)?;
    let store = restored.store();
    assert_eq!(store.files()?, std::slice::from_ref(&file));
    // El índice viajó vacío y se rehízo, con la metadata y con el texto del PDF.
    assert_eq!(store.search("mineria nunez mercurio", 5)?.len(), 1);
    let again = bench.folder.path().join("otra copia.db");
    store.snapshot(&again)?;
    assert!(
        fs::read(again)? == fs::read(&copy)?,
        "son la misma biblioteca"
    );

    assert!(matches!(
        restored.intact_path(&file),
        Err(LibraryError::Read { .. })
    ));
    let pdf_from = |content: &str| -> TestResult<_> {
        let mut pdf = restored.temporary_file()?;
        pdf.write_all(content.as_bytes())?;
        Ok(pdf)
    };
    for wrong in ["%PDF-1.4 otra", "<html>no es un PDF", ""] {
        assert!(matches!(
            restored.put_file(&file, pdf_from(wrong)?),
            Err(LibraryError::Altered(_))
        ));
    }
    let place = restored.path_of(&file.relative_path);
    assert!(!place.exists());
    restored.put_file(&file, pdf_from("%PDF-1.4 tesis")?)?;
    assert_eq!(restored.intact_path(&file)?, place);

    // Lo que alguien anotó en su sitio no se pisa, pero se nota.
    fs::write(&place, "%PDF-1.4 tesis anotada")?;
    assert!(
        matches!(restored.intact_path(&file), Err(LibraryError::Altered(path)) if path == place)
    );
    assert!(
        restored
            .put_file(&file, pdf_from("%PDF-1.4 tesis")?)
            .is_err()
    );
    assert_eq!(fs::read_to_string(&place)?, "%PDF-1.4 tesis anotada");
    fs::write(&place, "")?;
    assert!(matches!(
        restored.intact_path(&file),
        Err(LibraryError::Altered(_))
    ));
    Ok(())
}

#[test]
fn restoring_never_replaces_a_library() -> TestResult {
    let bench = Bench::new()?;
    let copy = bench.folder.path().join("copia.db");
    bench.library.store().snapshot(&copy)?;
    let restore = |root: &Path, from: &Path| -> TestResult<Result<Library, LibraryError>> {
        Ok(Library::restore(root, &mut fs::File::open(from)?))
    };
    let root = bench.folder.path().join("mi biblioteca");
    assert!(
        matches!(restore(&root, &copy)?, Err(LibraryError::AlreadyExists(path)) if path == root)
    );

    // Una copia rota no deja nada a medias, y se puede volver a intentar.
    let broken = bench.write("rota.db", &"no es una base ".repeat(100))?;
    let root = bench.folder.path().join("nueva");
    assert!(matches!(
        restore(&root, &broken)?,
        Err(LibraryError::Store(_))
    ));
    assert_eq!(fs::read_dir(&root)?.count(), 0);
    assert!(restore(&root, &copy)?.is_ok());
    Ok(())
}
