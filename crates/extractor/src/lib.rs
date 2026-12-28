//! Extrae la metadata de un PDF sin IA: lee el texto con Poppler, busca en él
//! identificadores y bloques conocidos, y pregunta por ellos a Crossref, OpenAlex y
//! arXiv.
//!
//! ```no_run
//! use std::path::Path;
//!
//! use kento_core::Library;
//! use kento_extractor::{PdfExtractor, Poppler, Services, ServicesConfig};
//!
//! # fn main() -> Result<(), Box<dyn std::error::Error>> {
//! let services = Services::new(ServicesConfig::default())?;
//! let extractor = PdfExtractor::online(Poppler::default(), services);
//! let mut library = Library::open(Path::new("biblioteca"))?;
//! library.ingest(Path::new("articulo.pdf"), &extractor)?;
//! # Ok(())
//! # }
//! ```

mod abstracts;
mod extractor;
mod identifiers;
mod language;
mod names;
mod opening;
mod poppler;
mod sources;
mod text;
mod thesis;
mod title;

pub use extractor::PdfExtractor;
pub use poppler::Poppler;
pub use sources::{Services, ServicesConfig};
