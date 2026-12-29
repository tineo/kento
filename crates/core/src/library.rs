#[cfg(unix)]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::{
    fs::{self, File},
    io::{self, Read, Write},
    num::NonZeroU64,
    path::{Path, PathBuf},
};

use sha2::{Digest, Sha256 as Hasher};
use tempfile::NamedTempFile;

use crate::{
    domain::{FileId, FileRecord, ItemId, LibraryPath, NewFile, Proposal, Sha256},
    extract::{Extraction, Extractor, ExtractorError},
    store::{AddEntry, Match, NewEntry, Store, StoreError},
};

/// La base y la carpeta de los PDF, dentro de la biblioteca.
const DATABASE: &str = "kento.db";
const FILES: &str = "files";

/// Una biblioteca en disco: una carpeta con la base y las copias de los PDF.
#[derive(Debug)]
pub struct Library {
    root: PathBuf,
    store: Store,
}

/// Resultado de [`Library::ingest`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ingested {
    Added {
        item: ItemId,
        file: FileId,
        /// Lo que no salió bien al extraer, para mostrarlo.
        warnings: Vec<String>,
        /// Si algún servicio no contestó: ver [`Library::refresh`].
        incomplete: bool,
        /// Otros items que podrían ser la misma obra.
        matches: Vec<Match>,
    },
    /// Ese mismo PDF ya estaba. No se tocó nada.
    Duplicate(FileRecord),
}

/// Resultado de [`Library::refresh`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Refreshed {
    pub warnings: Vec<String>,
    /// Si tampoco esta vez contestaron todos los servicios.
    pub incomplete: bool,
}

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum LibraryError {
    #[error("no se pudo leer «{}»", path.display())]
    Read { path: PathBuf, source: io::Error },
    #[error("no se pudo escribir en «{}»", path.display())]
    Write { path: PathBuf, source: io::Error },
    #[error("«{}» no es un PDF", .0.display())]
    NotAPdf(PathBuf),
    #[error("«{}» cambió mientras se leía", .0.display())]
    Changed(PathBuf),
    #[error("«{}» ya no es el PDF que se añadió", .0.display())]
    Altered(PathBuf),
    #[error("en «{}» ya hay una biblioteca", .0.display())]
    AlreadyExists(PathBuf),
    #[error("no se pudo extraer la metadata")]
    Extract(#[source] ExtractorError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl Library {
    /// Abre la biblioteca de esa carpeta, o la crea si no existe.
    pub fn open(root: &Path) -> Result<Self, LibraryError> {
        create_folder(&root.join(FILES))?;
        let database = root.join(DATABASE);
        #[cfg(unix)]
        keep_private(&database).map_err(|source| LibraryError::Write {
            path: database.clone(),
            source,
        })?;
        Ok(Self {
            store: Store::open(&database)?,
            root: root.to_owned(),
        })
    }

    /// Si en esa carpeta ya hay una biblioteca.
    pub fn exists(root: &Path) -> bool {
        root.join(DATABASE).exists()
    }

    /// Crea en `root` la biblioteca de la que salió `snapshot`, una copia hecha con
    /// [`Store::snapshot`]. Sus PDF hay que recuperarlos aparte, con [`Library::put_file`].
    pub fn restore(root: &Path, snapshot: &mut dyn Read) -> Result<Self, LibraryError> {
        if Self::exists(root) {
            return Err(LibraryError::AlreadyExists(root.to_owned()));
        }
        create_folder(root)?;
        let database = root.join(DATABASE);
        // Se prepara aparte: si algo falla, no queda una biblioteca a medias.
        let failed = |source| LibraryError::Write {
            path: database.clone(),
            source,
        };
        let folder = tempfile::tempdir_in(root).map_err(failed)?;
        let copy = folder.path().join(DATABASE);
        File::create_new(&copy)
            .and_then(|mut file| io::copy(snapshot, &mut file))
            .map_err(failed)?;
        Store::open(&copy)?.rebuild_search()?;
        fs::rename(&copy, &database).map_err(failed)?;
        Self::open(root)
    }

    pub const fn store(&self) -> &Store {
        &self.store
    }

    pub const fn store_mut(&mut self) -> &mut Store {
        &mut self.store
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Dónde está un archivo de la biblioteca en este equipo.
    pub fn path_of(&self, file: &LibraryPath) -> PathBuf {
        self.root.join(file.as_str())
    }

    /// Dónde está un archivo, tras comprobar que sigue siendo el que se añadió.
    pub fn intact_path(&self, file: &FileRecord) -> Result<PathBuf, LibraryError> {
        let path = self.path_of(&file.relative_path);
        match fingerprint(&path, |_| Ok(())) {
            Ok(found) if found.sha256 == file.sha256 => Ok(path),
            Ok(_) | Err(LibraryError::NotAPdf(_)) => Err(LibraryError::Altered(path)),
            Err(error) => Err(error),
        }
    }

    /// Un archivo temporal de la biblioteca, para bajar un PDF antes de darle su sitio.
    pub fn temporary_file(&self) -> Result<NamedTempFile, LibraryError> {
        let folder = self.root.join(FILES);
        tempfile::Builder::new()
            .suffix(".pdf")
            .tempfile_in(&folder)
            .map_err(|source| LibraryError::Write {
                path: folder,
                source,
            })
    }

    /// Pone en su sitio un PDF que faltaba en este equipo, si es el que se añadió. Lo que
    /// ya hubiera ahí no se toca.
    pub fn put_file(&self, file: &FileRecord, pdf: NamedTempFile) -> Result<(), LibraryError> {
        let path = self.path_of(&file.relative_path);
        match fingerprint(pdf.path(), |_| Ok(())) {
            Ok(found) if found.sha256 == file.sha256 => {}
            Ok(_) | Err(LibraryError::NotAPdf(_)) => return Err(LibraryError::Altered(path)),
            Err(error) => return Err(error),
        }
        if let Some(folder) = path.parent() {
            create_folder(folder)?;
        }
        let placed = pdf.as_file().sync_all().and_then(|()| {
            let placed = pdf.persist_noclobber(&path);
            placed.map_err(|error| error.error)
        });
        match placed {
            Ok(_) => Ok(()),
            Err(source) => Err(LibraryError::Write { path, source }),
        }
    }

    /// Copia un PDF a la biblioteca y crea su item, como borrador, con lo que
    /// averigüe `extractor`. El original no se toca.
    pub fn ingest(
        &mut self,
        pdf: &Path,
        extractor: &dyn Extractor,
    ) -> Result<Ingested, LibraryError> {
        let fingerprint = fingerprint(pdf, |_| Ok(()))?;
        if let Some(existing) = self.store.file_by_sha256(fingerprint.sha256)? {
            return Ok(Ingested::Duplicate(existing));
        }

        // Se extrae de la copia, que ya no puede cambiar. Si algo falla antes de
        // darle su sitio definitivo, el archivo temporal se borra solo.
        let copy = self.copy(pdf, fingerprint)?;
        let Extraction {
            proposals,
            text,
            warnings,
            incomplete,
        } = extractor
            .extract(copy.path())
            .map_err(LibraryError::Extract)?;

        let file = NewFile {
            sha256: fingerprint.sha256,
            size_bytes: fingerprint.size_bytes,
            relative_path: self.place(copy, fingerprint.sha256)?,
            original_name: pdf
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default(),
        };
        let added = self.store.add_entry(NewEntry {
            data: &Proposal::merge(&proposals),
            file: &file,
            text: &text,
            proposals: &proposals,
        })?;
        Ok(match added {
            AddEntry::Added { item, file } => Ingested::Added {
                item,
                file,
                warnings,
                incomplete,
                matches: self.store.matches(item)?,
            },
            // Otro proceso lo añadió entretanto. Su copia y la nuestra son la misma.
            AddEntry::Duplicate(existing) => Ingested::Duplicate(existing),
        })
    }

    /// Borra una obra con todo lo suyo, también sus PDF. No toca los originales que se
    /// añadieron, ni lo que haya en Drive.
    pub fn remove(&mut self, item: ItemId) -> Result<(), LibraryError> {
        let mut result = Ok(());
        for file in self.store.delete_item(item)? {
            let path = self.path_of(&file.relative_path);
            if let Err(source) = fs::remove_file(&path)
                && source.kind() != io::ErrorKind::NotFound
            {
                result = Err(LibraryError::Write { path, source });
            }
        }
        result
    }

    /// Vuelve a leer los PDF de un item y a preguntar por él. Sirve si algún servicio no
    /// contestó al añadirlo. Lo que alguien haya cambiado se respeta: ver
    /// [`Store::update_proposals`].
    pub fn refresh(
        &mut self,
        item: ItemId,
        extractor: &dyn Extractor,
    ) -> Result<Refreshed, LibraryError> {
        let found = self.store.item(item)?;
        let mut proposals = Vec::new();
        let mut refreshed = Refreshed::default();
        for file in found.ok_or(StoreError::ItemNotFound(item))?.files {
            let extraction = extractor
                .extract(&self.intact_path(&file)?)
                .map_err(LibraryError::Extract)?;
            self.store.set_file_text(file.id, &extraction.text)?;
            proposals = Proposal::combine(proposals, extraction.proposals);
            refreshed.warnings.extend(extraction.warnings);
            refreshed.incomplete |= extraction.incomplete;
        }
        self.store.update_proposals(item, &proposals)?;
        Ok(refreshed)
    }

    /// Copia el PDF a un archivo temporal de la biblioteca y comprueba que sigue
    /// siendo el que se leyó: podría estar aún descargándose.
    fn copy(&self, pdf: &Path, expected: Fingerprint) -> Result<NamedTempFile, LibraryError> {
        let mut copy = self.temporary_file()?;
        let failed = |source| LibraryError::Write {
            path: self.root.join(FILES),
            source,
        };
        let copied = fingerprint(pdf, |bytes| copy.write_all(bytes).map_err(failed))?;
        if copied != expected {
            return Err(LibraryError::Changed(pdf.to_owned()));
        }
        copy.as_file().sync_all().map_err(failed)?;
        Ok(copy)
    }

    /// Da a la copia su sitio definitivo, con un nombre sacado del contenido.
    fn place(&self, copy: NamedTempFile, sha256: Sha256) -> Result<LibraryPath, LibraryError> {
        let hex = sha256.to_string();
        let mut name = format!("{hex}.pdf");
        let mut attempt = 1;
        loop {
            let place = LibraryPath::from_checked(format!("{FILES}/{}/{name}", &hex[..2]));
            let path = self.path_of(&place);
            // Un archivo que quedó sin registrar sirve si es el mismo. Si no, puede
            // ser una copia que alguien anotó: jamás se sobrescribe.
            if path.exists() {
                if fingerprint(&path, |_| Ok(()))?.sha256 == sha256 {
                    return Ok(place);
                }
                attempt += 1;
                name = format!("{hex}-{attempt}.pdf");
                continue;
            }
            if let Some(folder) = path.parent() {
                create_folder(folder)?;
            }
            copy.persist(&path).map_err(|error| LibraryError::Write {
                path,
                source: error.error,
            })?;
            return Ok(place);
        }
    }
}

fn create_folder(path: &Path) -> Result<(), LibraryError> {
    fs::create_dir_all(path).map_err(|source| LibraryError::Write {
        path: path.to_owned(),
        source,
    })
}

/// Hace que la base solo la pueda leer su dueño, porque dentro va la llave de los paneles de Google
/// Docs. SQLite deja igual los archivos que pone al lado.
#[cfg(unix)]
fn keep_private(database: &Path) -> io::Result<()> {
    let mut new = File::options();
    match new.write(true).create_new(true).mode(0o600).open(database) {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        created => return created.map(drop),
    }
    close_to_others(database)?;
    // Los de al lado pueden ser de antes, si no se cerró bien o si la tiene abierta otra versión.
    for beside in ["db-wal", "db-shm"] {
        let _ = close_to_others(&database.with_extension(beside));
    }
    Ok(())
}

/// Quita a los demás los permisos de un archivo. No lo abre: al cerrarlo, este proceso soltaría los
/// candados que SQLite tenga en él.
#[cfg(unix)]
fn close_to_others(file: &Path) -> io::Result<()> {
    let mut permissions = fs::metadata(file)?.permissions();
    let mode = permissions.mode();
    if mode & 0o077 != 0 {
        permissions.set_mode(mode & 0o700);
        // En un disco que no guarda permisos, como el de una memoria USB, no se puede.
        let _ = fs::set_permissions(file, permissions);
    }
    Ok(())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Fingerprint {
    sha256: Sha256,
    size_bytes: NonZeroU64,
}

/// Recorre el PDF una vez: calcula su huella mientras pasa cada trozo a `sink`.
fn fingerprint(
    pdf: &Path,
    mut sink: impl FnMut(&[u8]) -> Result<(), LibraryError>,
) -> Result<Fingerprint, LibraryError> {
    let failed = |source| LibraryError::Read {
        path: pdf.to_owned(),
        source,
    };
    let mut file = File::open(pdf).map_err(failed)?;
    let mut hasher = Hasher::new();
    let mut size = 0;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        let read = match file.read(&mut buffer) {
            Ok(0) => break,
            Ok(read) => &buffer[..read],
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(failed(error)),
        };
        // La marca puede venir tras unos bytes de basura, pero en el primer KB.
        let start = &read[..read.len().min(1024)];
        if size == 0 && !start.windows(5).any(|bytes| bytes == b"%PDF-") {
            break;
        }
        hasher.update(read);
        sink(read)?;
        size += read.len() as u64;
    }
    Ok(Fingerprint {
        sha256: Sha256::from_bytes(hasher.finalize().into()),
        size_bytes: NonZeroU64::new(size).ok_or_else(|| LibraryError::NotAPdf(pdf.to_owned()))?,
    })
}

#[cfg(test)]
mod tests {
    use std::{error::Error, fs};

    use super::{Library, LibraryError, fingerprint};

    #[test]
    fn a_pdf_that_changes_while_being_read_is_not_accepted() -> Result<(), Box<dyn Error>> {
        let folder = tempfile::tempdir()?;
        let library = Library::open(&folder.path().join("biblioteca"))?;
        let pdf = folder.path().join("a.pdf");
        fs::write(&pdf, "%PDF-1.4 a medio descargar")?;
        let before = fingerprint(&pdf, |_| Ok(()))?;
        fs::write(&pdf, "%PDF-1.4 a medio descargar y el resto")?;
        assert!(matches!(
            library.copy(&pdf, before),
            Err(LibraryError::Changed(path)) if path == pdf
        ));
        Ok(())
    }
}
