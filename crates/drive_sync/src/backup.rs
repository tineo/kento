//! El respaldo y la restauración de una biblioteca.
//!
//! Se pueden interrumpir y repetir en cualquier momento. Lo que decide qué falta es el
//! contenido que Drive dice tener, no lo que se anotó la última vez.

use std::{
    collections::HashMap,
    fs::{self, File, TryLockError},
    io,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Utc};
use flate2::{Compression, read::GzDecoder, write::GzEncoder};
use kento_core::{DatabaseCopy, FileRecord, Library, LibraryError, Sha256};
use tempfile::{NamedTempFile, TempDir};

use crate::{
    Drive, DriveError,
    drive::{Kind, RemoteFile, Target},
};

/// Cómo va un respaldo o una restauración, para mostrarlo.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Progress<'a> {
    /// El archivo que se está pasando.
    pub name: &'a str,
    /// Cuántos van, contando este, y cuántos son.
    pub number: usize,
    pub total: usize,
    /// Cuánto ha pasado de este archivo, y cuánto ocupa.
    pub bytes: u64,
    pub size: u64,
}

/// Resultado de [`Drive::backup`].
#[derive(Debug, Default)]
pub struct BackupReport {
    /// Si la metadata había cambiado y se subió una copia nueva de la base.
    pub database: bool,
    /// Cuántos PDF se subieron.
    pub uploaded: usize,
    /// Los que no se pudieron subir, y por qué. Se vuelve a intentar la próxima vez.
    pub failed: Vec<(FileRecord, DriveError)>,
}

/// Resultado de bajar los PDF que faltaban en este equipo.
#[derive(Debug, Default)]
pub struct DownloadReport {
    pub downloaded: usize,
    pub failed: Vec<(FileRecord, DriveError)>,
}

/// La copia de una biblioteca que hay en Drive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LibraryCopy {
    /// Cómo se llamaba la carpeta de la biblioteca.
    pub name: String,
    pub saved_at: DateTime<Utc>,
    /// Lo que ocupa la base comprimida, sin contar los PDF.
    pub size_bytes: u64,
    id: String,
    sha256: Sha256,
}

/// Con qué termina el nombre de una copia de la base, que empieza con el de la biblioteca.
const COPY_SUFFIX: &str = ".kento.db.gz";

impl Drive {
    /// Sube lo que falte en Drive: primero la base, que lleva lo que se corrigió a mano, y
    /// luego los PDF.
    ///
    /// Un PDF ya subido nunca se cambia ni se borra. Si un archivo falla, se sigue con los
    /// demás; solo se deja a medias por algo que afecte a todos, como quedarse sin conexión.
    pub fn backup(
        &self,
        library: &mut Library,
        progress: &mut dyn FnMut(Progress<'_>),
    ) -> Result<BackupReport, DriveError> {
        let _lock = lock(library)?;
        let remote = self.list()?;
        let folder = remote.iter().find(|file| file.is(Kind::Folder));
        let mut folder = folder.map(|folder| folder.id.clone());

        let mut report = BackupReport {
            database: self.back_up_database(library, &remote, &mut folder, progress)?,
            ..BackupReport::default()
        };
        self.compare(library, &remote)?;
        let mut pending = library.store().files()?;
        pending.retain(FileRecord::needs_upload);
        let total = pending.len();
        for (n, file) in pending.into_iter().enumerate() {
            let mut progress = |bytes, size| {
                progress(Progress {
                    name: &file.original_name,
                    number: n + 1,
                    total,
                    bytes,
                    size,
                });
            };
            match self.back_up_pdf(library, &file, &mut folder, &mut progress) {
                Ok(uploaded) => report.uploaded += usize::from(uploaded),
                Err(error) if error.affects_everything() => return Err(error),
                Err(error) => {
                    let store = library.store_mut();
                    store.mark_sync_error(file.sha256, &error.in_full())?;
                    report.failed.push((file, error));
                }
            }
        }
        Ok(report)
    }

    /// Las bibliotecas que hay en Drive, la más reciente primero. Cada equipo tiene la suya.
    pub fn copies(&self) -> Result<Vec<LibraryCopy>, DriveError> {
        let mut copies: Vec<LibraryCopy> = self
            .list()?
            .into_iter()
            .filter(|file| file.is(Kind::Database))
            .filter_map(|file| {
                Some(LibraryCopy {
                    sha256: file.sha256()?,
                    size_bytes: file.size()?,
                    name: match file.name.strip_suffix(COPY_SUFFIX) {
                        Some(name) => name.to_owned(),
                        None => file.name,
                    },
                    saved_at: file.modified_time,
                    id: file.id,
                })
            })
            .collect();
        copies.sort_by_key(|copy| std::cmp::Reverse(copy.saved_at));
        Ok(copies)
    }

    /// Rehace una biblioteca en una carpeta donde no haya otra, y baja sus PDF.
    ///
    /// Si se corta mientras baja los PDF, la biblioteca ya se puede usar, y
    /// [`Drive::download_missing`] sigue donde se quedó.
    pub fn restore(
        &self,
        copy: &LibraryCopy,
        root: &Path,
        progress: &mut dyn FnMut(Progress<'_>),
    ) -> Result<(Library, DownloadReport), DriveError> {
        if Library::exists(root) {
            return Err(LibraryError::AlreadyExists(root.to_owned()).into());
        }
        let mut file = NamedTempFile::new().map_err(at(&std::env::temp_dir()))?;
        self.download(&copy.id, &mut file, &mut |bytes| {
            progress(Progress {
                name: &copy.name,
                number: 1,
                total: 1,
                bytes,
                size: copy.size_bytes,
            });
        })?;
        let path = file.path();
        let mut database = File::open(path).map_err(at(path))?;
        if Sha256::of(&mut database).map_err(at(path))? != copy.sha256 {
            return Err(DriveError::Mismatch);
        }
        let database = File::open(path).map_err(at(path))?;
        let mut library = Library::restore(root, &mut GzDecoder::new(database))?;
        let report = self.download_missing(&mut library, progress)?;
        Ok((library, report))
    }

    /// Baja los PDF de la biblioteca que no están en este equipo.
    pub fn download_missing(
        &self,
        library: &mut Library,
        progress: &mut dyn FnMut(Progress<'_>),
    ) -> Result<DownloadReport, DriveError> {
        let _lock = lock(library)?;
        let missing = |library: &Library| -> Result<Vec<FileRecord>, DriveError> {
            let mut files = library.store().files()?;
            files.retain(|file| !library.path_of(&file.relative_path).exists());
            Ok(files)
        };
        let mut report = DownloadReport::default();
        if missing(library)?.is_empty() {
            return Ok(report);
        }
        self.compare(library, &self.list()?)?;
        let files = missing(library)?;
        let total = files.len();
        for (n, file) in files.into_iter().enumerate() {
            let mut progress = |bytes| {
                progress(Progress {
                    name: &file.original_name,
                    number: n + 1,
                    total,
                    bytes,
                    size: file.size_bytes.get(),
                });
            };
            match self.fetch_pdf(library, &file, &mut progress) {
                Ok(()) => report.downloaded += 1,
                Err(error) if error.affects_everything() => return Err(error),
                Err(error) => report.failed.push((file, error)),
            }
        }
        Ok(report)
    }

    /// Pone al día en la biblioteca qué archivos tiene Drive, y con qué id.
    fn compare(&self, library: &mut Library, remote: &[RemoteFile]) -> Result<(), DriveError> {
        let mut in_drive = HashMap::new();
        for file in remote {
            if let Some(content) = file.sha256() {
                in_drive.entry(content).or_insert(&file.id);
            }
        }
        let (mut found, mut lost) = (Vec::new(), Vec::new());
        for file in library.store().files()? {
            match (in_drive.get(&file.sha256), &file.drive_file_id) {
                (Some(id), _) => {
                    if file.needs_upload() || file.drive_file_id.as_ref() != Some(*id) {
                        found.push((file.sha256, (*id).clone()));
                    }
                }
                (None, None) => {}
                // Drive puede tardar en listar lo recién subido: se pregunta por su id.
                (None, Some(id)) => match self.get(id)? {
                    Some(remote) if remote.holds(file.sha256) => {
                        found.push((file.sha256, id.clone()));
                    }
                    // Una subida que se cortó: su id sigue libre, y se volverá a usar.
                    None if file.drive_uploaded_sha256.is_none() => {}
                    _ => lost.push(file.sha256),
                },
            }
        }
        library.store_mut().mark_lost(&lost)?;
        library.store_mut().mark_synced(&found)?;
        Ok(())
    }

    fn back_up_pdf(
        &self,
        library: &mut Library,
        file: &FileRecord,
        folder: &mut Option<String>,
        progress: &mut dyn FnMut(u64, u64),
    ) -> Result<bool, DriveError> {
        let path = library.intact_path(file)?;
        let id = library
            .store_mut()
            .start_upload(file.sha256, &self.new_id()?)?;
        // Mientras tanto, otro proceso lo quitó de la biblioteca o ya lo subió.
        let Some(id) = id else {
            return Ok(false);
        };
        let target = Target::New {
            id: &id,
            kind: Kind::Pdf,
            name: &file.original_name,
            folder: &self.folder(folder)?,
        };
        self.put(target, &path, file.sha256, progress)?;
        library.store_mut().mark_synced(&[(file.sha256, id)])?;
        Ok(true)
    }

    /// Sube la base si Drive no la tiene tal como está ahora.
    fn back_up_database(
        &self,
        library: &mut Library,
        remote: &[RemoteFile],
        folder: &mut Option<String>,
        progress: &mut dyn FnMut(Progress<'_>),
    ) -> Result<bool, DriveError> {
        let copy = CompressedCopy::of(library)?;
        let known = library.store().database_copy()?;
        let ours = match &known {
            Some(known) => self.get(&known.drive_file_id)?,
            None => None,
        };
        if remote
            .iter()
            .chain(&ours)
            .any(|file| file.holds(copy.sha256))
        {
            return Ok(false);
        }

        let (id, replace) = match (known, ours) {
            // Solo se escribe encima de lo que subió esta misma biblioteca.
            (Some(known), Some(file))
                if !file.trashed
                    && (known.uploaded.is_none() || known.uploaded == file.sha256()) =>
            {
                (known.drive_file_id, true)
            }
            (Some(known), None) if known.uploaded.is_none() => (known.drive_file_id, false),
            _ => (self.new_id()?, false),
        };
        // Hasta que Drive confirme, no se sabe qué hay ahí, pero sí que es de aquí.
        let mut ours = DatabaseCopy {
            drive_file_id: id.clone(),
            uploaded: None,
        };
        library.store_mut().set_database_copy(&ours)?;
        let name = copy_name(library);
        let target = if replace {
            Target::Replace { id: &id }
        } else {
            Target::New {
                id: &id,
                kind: Kind::Database,
                name: &name,
                folder: &self.folder(folder)?,
            }
        };
        self.put(target, &copy.path, copy.sha256, &mut |bytes, size| {
            progress(Progress {
                name: &name,
                number: 1,
                total: 1,
                bytes,
                size,
            });
        })?;
        ours.uploaded = Some(copy.sha256);
        library.store_mut().set_database_copy(&ours)?;
        Ok(true)
    }

    /// La carpeta de Kento, que se crea la primera vez que hace falta.
    fn folder(&self, known: &mut Option<String>) -> Result<String, DriveError> {
        if let Some(id) = known {
            return Ok(id.clone());
        }
        let id = self.create_folder()?;
        *known = Some(id.clone());
        Ok(id)
    }

    fn fetch_pdf(
        &self,
        library: &Library,
        file: &FileRecord,
        progress: &mut dyn FnMut(u64),
    ) -> Result<(), DriveError> {
        let id = file.drive_file_id.as_ref().ok_or(DriveError::NotFound)?;
        let mut pdf = library.temporary_file()?;
        self.download(id, &mut pdf, progress)?;
        match library.put_file(file, pdf) {
            Err(LibraryError::Altered(_)) => Err(DriveError::Mismatch),
            result => Ok(result?),
        }
    }
}

/// Impide que dos procesos respalden a la vez la misma biblioteca, porque cada uno crearía
/// su carpeta y su copia de la base. El sistema lo suelta solo, aunque el proceso muera.
fn lock(library: &Library) -> Result<File, DriveError> {
    let path = library.root().join("respaldo.lock");
    let file = File::create(&path).map_err(at(&path))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(DriveError::InProgress),
        Err(TryLockError::Error(source)) => Err(DriveError::File { path, source }),
    }
}

/// Una copia de la base lista para subir. Desaparece al soltarla.
struct CompressedCopy {
    path: PathBuf,
    sha256: Sha256,
    _folder: TempDir,
}

impl CompressedCopy {
    /// Se prepara dentro de la biblioteca, donde la protegen los mismos permisos.
    fn of(library: &Library) -> Result<Self, DriveError> {
        let root = library.root();
        let folder = tempfile::tempdir_in(root).map_err(at(root))?;
        let database = folder.path().join("kento.db");
        library.store().snapshot(&database)?;

        let path = folder.path().join("kento.db.gz");
        File::open(&database)
            .and_then(|mut database| {
                let mut gz = GzEncoder::new(File::create(&path)?, Compression::default());
                io::copy(&mut database, &mut gz)?;
                gz.finish()
            })
            .map_err(at(&path))?;
        fs::remove_file(&database).map_err(at(&database))?;
        let sha256 = File::open(&path)
            .and_then(|mut gz| Sha256::of(&mut gz))
            .map_err(at(&path))?;
        Ok(Self {
            path,
            sha256,
            _folder: folder,
        })
    }
}

/// El nombre de la copia es para quien mire en Drive: Kento no lo usa para reconocerla.
fn copy_name(library: &Library) -> String {
    let root = library.root().canonicalize().ok();
    let name = root.as_deref().and_then(Path::file_name);
    let name = name.map_or("biblioteca".into(), |name| name.to_string_lossy());
    format!("{name}{COPY_SUFFIX}")
}

fn at(path: &Path) -> impl FnOnce(io::Error) -> DriveError + use<> {
    let path = path.to_owned();
    |source| DriveError::File { path, source }
}
