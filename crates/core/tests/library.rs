//! La ingesta de PDF en una biblioteca en disco, con un extractor de mentira.

use std::{
    cell::{Cell, RefCell},
    error::Error,
    fs,
    path::{Path, PathBuf},
};

use kento_core::{
    Contributor, Doi, Extraction, Extractor, ExtractorError, FileRecord, Ingested, ItemData,
    ItemFilter, ItemType, Library, LibraryError, MatchReason, Proposal, ReviewStatus, Source,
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
    })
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
        matches,
    } = bench.library.ingest(&pdf, &extractor)?
    else {
        return Err("no se añadió".into());
    };
    assert_eq!(warnings, ["OpenAlex no respondió"]);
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
    bench.library.store_mut().remove_file(record.id)?;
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
    bench.library.store_mut().remove_file(record.id)?;
    bench.library.store_mut().delete_item(record.item_id)?;

    bench.library.ingest(&pdf, &Scripted::default())?;
    assert_eq!(bench.only_file()?.relative_path, record.relative_path);
    assert_eq!(bench.stored()?.len(), 1);
    Ok(())
}
