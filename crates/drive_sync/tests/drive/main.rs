//! El respaldo entero contra un Google de mentira, que cumple las reglas de Drive y falla
//! cuando se le pide.

mod backup;
mod google;
mod interruptions;
mod restore;
mod sign_in;

use std::{
    error::Error,
    fs,
    io::Read,
    path::{Path, PathBuf},
};

use flate2::read::GzDecoder;
use google::Google;
use kento_core::{
    Extraction, Extractor, ExtractorError, FileRecord, Ingested, ItemData, ItemType, Library,
    Proposal, Source, SyncStatus,
};
use kento_drive_sync::{BackupReport, DriveError};
use tempfile::TempDir;

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

/// Usa el nombre del archivo como título, y como texto algo que buscar.
struct ByName;

impl Extractor for ByName {
    fn extract(&self, pdf: &Path) -> Result<Extraction, ExtractorError> {
        let content = fs::read(pdf)?;
        let data = ItemData {
            title: Some(format!("Artículo de {} bytes", content.len())),
            ..ItemData::new(ItemType::Article)
        };
        Ok(Extraction {
            proposals: vec![Proposal {
                source: Source::Pdf,
                data,
            }],
            text: "relaves con mercurio".into(),
            ..Extraction::default()
        })
    }
}

/// Una biblioteca en una carpeta temporal.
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

    /// Una biblioteca con un PDF de tres trozos y otro muy corto.
    fn with_two_pdfs() -> TestResult<Self> {
        let mut bench = Self::new()?;
        bench.add("largo.pdf", 2 * google::UNIT + 10)?;
        bench.add("corto.pdf", 100)?;
        Ok(bench)
    }

    fn root(&self) -> PathBuf {
        self.folder.path().join("mi biblioteca")
    }

    /// Añade un PDF de ese tamaño. Dos del mismo tamaño son el mismo PDF.
    fn add(&mut self, name: &str, size: usize) -> TestResult<FileRecord> {
        let mut content = format!("%PDF-1.4 {size} ").into_bytes();
        content.extend((content.len()..size).map(|n| u8::try_from(n % 251).unwrap_or(0)));
        let path = self.folder.path().join(name);
        fs::write(&path, &content)?;
        match self.library.ingest(&path, &ByName)? {
            Ingested::Added { file, .. } => {
                let files = self.library.store().files()?;
                Ok(files.into_iter().find(|f| f.id == file).ok_or("falta")?)
            }
            Ingested::Duplicate(_) => Err("ya estaba".into()),
        }
    }

    fn backup(&mut self, google: &Google) -> TestResult<Result<BackupReport, DriveError>> {
        Ok(google.drive()?.backup(&mut self.library, &mut |_| {}))
    }

    /// Lo que se vería al abrir la biblioteca más tarde, desde otro proceso.
    fn reopen(&mut self) -> TestResult {
        self.library = Library::open(&self.root())?;
        Ok(())
    }

    /// La misma biblioteca en otro equipo, con todos sus archivos tal cual.
    fn duplicate(&self) -> TestResult<Self> {
        fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
            fs::create_dir_all(to)?;
            for entry in fs::read_dir(from)? {
                let entry = entry?;
                let to = to.join(entry.file_name());
                if entry.file_type()?.is_dir() {
                    copy(&entry.path(), &to)?;
                } else {
                    fs::copy(entry.path(), to)?;
                }
            }
            Ok(())
        }
        let folder = tempfile::tempdir()?;
        let root = folder.path().join("mi biblioteca");
        copy(&self.root(), &root)?;
        let library = Library::open(&root)?;
        Ok(Self { folder, library })
    }

    /// Comprueba que Drive tiene la biblioteca entera, una sola vez, y que ella lo sabe.
    fn assert_backed_up(&self, google: &Google, context: &str) -> TestResult {
        let world = google.world();
        let folders = world.kind("folder");
        assert_eq!(folders.len(), 1, "{context}: carpetas");
        let files = self.library.store().files()?;
        let pdfs = world.kind("pdf");
        assert_eq!(pdfs.len(), files.len(), "{context}: PDF en Drive");
        for file in &files {
            assert_eq!(file.sync_status, SyncStatus::Synced, "{context}: {file:?}");
            let copy = pdfs
                .iter()
                .find(|pdf| Some(&pdf.id) == file.drive_file_id.as_ref());
            let copy = copy.ok_or_else(|| format!("{context}: falta {file:?}"))?;
            assert_eq!(copy.sha256()?, file.sha256, "{context}");
            assert_eq!(copy.name, file.original_name, "{context}");
            assert_eq!(copy.folder.as_ref(), Some(&folders[0].id), "{context}");
        }
        let databases = world.kind("database");
        assert_eq!(databases.len(), 1, "{context}: copias de la base");
        assert!(
            databases[0].content == self.compressed()?,
            "{context}: la base no está al día"
        );
        Ok(())
    }

    /// La base tal como debe estar en Drive.
    fn compressed(&self) -> TestResult<Vec<u8>> {
        let path = self.folder.path().join("esperada.db");
        self.library.store().snapshot(&path)?;
        let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        std::io::copy(&mut fs::File::open(&path)?, &mut gz)?;
        fs::remove_file(path)?;
        Ok(gz.finish()?)
    }
}

/// Todo lo que hay en Drive tras descomprimir una copia de la base.
fn decompressed(gz: &[u8]) -> TestResult<Vec<u8>> {
    let mut content = Vec::new();
    GzDecoder::new(gz).read_to_end(&mut content)?;
    Ok(content)
}
