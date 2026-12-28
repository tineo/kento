use std::{
    fmt,
    io::{self, Read},
    num::NonZeroU64,
};

use chrono::{DateTime, Utc};
use sha2::{Digest, Sha256 as Hasher};

use super::{FileId, ItemId, text_enum};

text_enum!(
    /// Estado del respaldo en Drive.
    SyncStatus {
        Pending = "pending",
        Synced = "synced",
        Error = "error",
    }
);

/// Lo que hace falta para registrar un PDF ya copiado a la biblioteca.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewFile {
    pub sha256: Sha256,
    pub size_bytes: NonZeroU64,
    pub relative_path: LibraryPath,
    /// Solo informativo: nunca identifica al archivo.
    pub original_name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecord {
    pub id: FileId,
    pub item_id: ItemId,
    pub sha256: Sha256,
    pub size_bytes: NonZeroU64,
    pub relative_path: LibraryPath,
    pub original_name: String,
    pub drive_file_id: Option<String>,
    /// Hash de lo último que se subió; si difiere de `sha256`, hay que resubir.
    pub drive_uploaded_sha256: Option<Sha256>,
    pub sync_status: SyncStatus,
    pub sync_error: Option<String>,
    pub last_synced_at: Option<DateTime<Utc>>,
    pub created_at: DateTime<Utc>,
}

impl FileRecord {
    /// Si falta subirlo a Drive, o si lo que se subió es otra cosa.
    pub fn needs_upload(&self) -> bool {
        self.sync_status != SyncStatus::Synced || self.drive_uploaded_sha256 != Some(self.sha256)
    }
}

/// Huella del contenido de un archivo.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Sha256([u8; 32]);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("sha256 no válido: «{0}»")]
pub struct InvalidSha256(String);

impl Sha256 {
    pub const fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(bytes)
    }

    /// La huella de todo lo que se lea de `content`.
    pub fn of(content: &mut dyn Read) -> io::Result<Self> {
        let mut hasher = Hasher::new();
        let mut buffer = vec![0; 64 * 1024];
        loop {
            match content.read(&mut buffer) {
                Ok(0) => return Ok(Self(hasher.finalize().into())),
                Ok(read) => hasher.update(&buffer[..read]),
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
    }

    /// Lee 64 cifras hexadecimales, en mayúsculas o minúsculas.
    pub fn parse(hex: &str) -> Result<Self, InvalidSha256> {
        decode_hex(hex)
            .map(Self)
            .ok_or_else(|| InvalidSha256(hex.to_owned()))
    }
}

fn decode_hex(hex: &str) -> Option<[u8; 32]> {
    let mut bytes = [0; 32];
    if hex.len() != 2 * bytes.len() {
        return None;
    }
    for (i, digit) in hex.chars().enumerate() {
        // `to_digit` y no `u8::from_str_radix`, que aceptaría «+f».
        let digit = u8::try_from(digit.to_digit(16)?).ok()?;
        bytes[i / 2] = bytes[i / 2] << 4 | digit;
    }
    Some(bytes)
}

impl fmt::Display for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|byte| write!(f, "{byte:02x}"))
    }
}

impl fmt::Debug for Sha256 {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Sha256({self})")
    }
}

/// Ruta de un archivo dentro de la carpeta de la biblioteca. Siempre es relativa
/// y usa `/`, para poder mover la biblioteca de carpeta o de sistema operativo.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct LibraryPath(String);

#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("la ruta «{0}» no está dentro de la biblioteca")]
pub struct InvalidPath(String);

impl LibraryPath {
    pub fn parse(path: &str) -> Result<Self, InvalidPath> {
        let inside = path
            .split('/')
            .all(|part| !matches!(part, "" | "." | "..") && !part.contains(['\\', ':', '\0']));
        if inside {
            Ok(Self(path.to_owned()))
        } else {
            Err(InvalidPath(path.to_owned()))
        }
    }

    /// Para lo leído de la base, que ya pasó por `parse`.
    pub(crate) const fn from_checked(path: String) -> Self {
        Self(path)
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[cfg(test)]
mod tests {
    use super::{InvalidSha256, LibraryPath, Sha256};

    #[test]
    fn sha256_round_trips_as_lowercase_hex() -> Result<(), InvalidSha256> {
        let hex = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
        let sha = Sha256::parse(&hex.to_uppercase())?;
        assert_eq!(sha.to_string(), hex);
        assert_eq!(Sha256::of(&mut std::io::empty()).ok(), Some(sha));

        let mut bytes = [0; 32];
        bytes[0] = 0x0a;
        bytes[31] = 0xff;
        let sha = Sha256::from_bytes(bytes);
        assert_eq!(sha.to_string(), format!("0a{}ff", "00".repeat(30)));
        assert_eq!(Sha256::parse(&sha.to_string())?, sha);
        Ok(())
    }

    #[test]
    fn sha256_rejects_anything_else() {
        for text in [
            String::new(),
            "a".repeat(63),
            "a".repeat(65),
            "g".repeat(64),
            "+f".repeat(32),
            "é".repeat(32),
        ] {
            assert!(Sha256::parse(&text).is_err(), "{text:?}");
        }
    }

    #[test]
    fn library_paths_stay_inside() {
        for path in ["a.pdf", "ab/cd ef.pdf", "tesis/año/..pdf"] {
            assert!(LibraryPath::parse(path).is_ok(), "{path:?}");
        }
        for path in [
            "", "/etc/x", "../x", "a/../x", "a//x", "./x", "a/", "C:/x", "a\\x", "a\0",
        ] {
            assert!(LibraryPath::parse(path).is_err(), "{path:?}");
        }
    }
}
