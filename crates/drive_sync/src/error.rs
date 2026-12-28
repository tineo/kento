use std::{error::Error, io, path::PathBuf};

use kento_core::{LibraryError, StoreError};

#[derive(Debug, thiserror::Error)]
#[non_exhaustive]
pub enum DriveError {
    #[error("no son credenciales de Google de tipo «aplicación de escritorio»")]
    BadCredentials,
    #[error("nadie dio permiso en el navegador a tiempo")]
    TimedOut,
    #[error("no se dio permiso para usar Google Drive")]
    Denied,
    #[error("la sesión de Google caducó o se revocó: hay que volver a iniciarla")]
    Expired,
    #[error("no se pudo recibir la respuesta del navegador")]
    Listen(#[source] io::Error),

    #[error("no se pudo conectar con Google")]
    Unreachable(#[source] Box<dyn Error + Send + Sync>),
    #[error("Google está saturado; prueba más tarde")]
    Busy,
    #[error("no queda espacio en Google Drive")]
    Full,
    #[error("no está en Google Drive")]
    NotFound,
    #[error("ya está en Google Drive")]
    AlreadyExists,
    #[error("lo que hay en Google Drive no es lo que se envió")]
    Mismatch,
    #[error("Google no lo permite: {0}")]
    Refused(String),
    #[error("Google dio una respuesta que no se entiende")]
    Unreadable,

    #[error("ya hay un respaldo en marcha")]
    InProgress,
    #[error("no se pudo usar «{}»", path.display())]
    File { path: PathBuf, source: io::Error },
    #[error(transparent)]
    Library(#[from] LibraryError),
    #[error(transparent)]
    Store(#[from] StoreError),
}

impl DriveError {
    pub(crate) fn unreachable(error: impl Into<Box<dyn Error + Send + Sync>>) -> Self {
        Self::Unreachable(error.into())
    }

    /// Si puede que baste con repetir la petición.
    pub(crate) const fn is_temporary(&self) -> bool {
        matches!(self, Self::Unreachable(_) | Self::Busy)
    }

    /// Si a los demás archivos les pasaría lo mismo, y no tiene sentido seguir.
    pub(crate) const fn affects_everything(&self) -> bool {
        matches!(
            self,
            Self::Unreachable(_) | Self::Busy | Self::Full | Self::Expired | Self::Store(_)
        )
    }

    /// El mensaje con sus causas, para guardarlo como texto.
    pub(crate) fn in_full(&self) -> String {
        let mut text = self.to_string();
        let mut cause = self.source();
        while let Some(error) = cause {
            text.push_str(": ");
            text.push_str(&error.to_string());
            cause = error.source();
        }
        text
    }
}
