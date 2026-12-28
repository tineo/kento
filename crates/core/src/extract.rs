use std::{error::Error, path::Path};

use crate::domain::Proposal;

/// Lo que se averiguó de un PDF.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Extraction {
    /// La más fiable primero.
    pub proposals: Vec<Proposal>,
    /// Lo que se podrá buscar.
    pub text: String,
    /// Lo que no salió bien, en palabras para quien usa la aplicación.
    pub warnings: Vec<String>,
    /// Si algún servicio no contestó, y vale la pena volver a preguntar más tarde.
    pub incomplete: bool,
}

pub type ExtractorError = Box<dyn Error + Send + Sync>;

/// Quien sabe leer un PDF y buscar su metadata.
pub trait Extractor {
    /// Un PDF sin texto o un servicio caído no son errores: dan una extracción más
    /// pobre, con su aviso. El error queda para lo que haría fallar igual a
    /// cualquier otro PDF, como que falte un programa.
    fn extract(&self, pdf: &Path) -> Result<Extraction, ExtractorError>;
}
