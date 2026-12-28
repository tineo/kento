//! Añade PDF a una biblioteca y muestra el borrador de cada uno, con la fuente de
//! cada dato:
//!
//! ```sh
//! cargo run -p kento-extractor --example ingest -- mi-biblioteca articulo.pdf tesis.pdf
//! ```
//!
//! Con `KENTO_OFFLINE=1` no consulta a ningún servicio. `OPENALEX_API_KEY` y
//! `KENTO_EMAIL` son opcionales.

use std::{env, error::Error, path::PathBuf};

use kento_core::{Ingested, ItemData, Library, Proposal};
use kento_extractor::{PdfExtractor, Poppler, Services, ServicesConfig};
use serde_json::Value;

fn main() -> Result<(), Box<dyn Error>> {
    let mut paths = env::args_os().skip(1).map(PathBuf::from);
    let root = paths.next().ok_or("uso: ingest <biblioteca> <pdf>...")?;
    let mut library = Library::open(&root)?;

    let extractor = if env::var_os("KENTO_OFFLINE").is_some() {
        PdfExtractor::offline(Poppler::default())
    } else {
        let services = Services::new(ServicesConfig {
            openalex_key: env::var("OPENALEX_API_KEY").ok(),
            contact_email: env::var("KENTO_EMAIL").ok(),
            ..ServicesConfig::default()
        })?;
        PdfExtractor::online(Poppler::default(), services)
    };

    for pdf in paths {
        println!("\n{}", pdf.display());
        match library.ingest(&pdf, &extractor) {
            Ok(Ingested::Added { item, warnings, .. }) => {
                let saved = library.store().item(item)?.ok_or("el item desapareció")?;
                show(&saved.data, &library.store().proposals(item)?)?;
                for warning in warnings {
                    println!("  aviso: {warning}");
                }
            }
            Ok(Ingested::Duplicate(existing)) => {
                println!("  ya estaba: item {}", existing.item_id);
            }
            Err(error) => {
                println!("  error: {error}");
                let mut cause = error.source();
                while let Some(error) = cause {
                    println!("    por: {error}");
                    cause = error.source();
                }
            }
        }
    }
    Ok(())
}

/// Una línea por dato, con la primera fuente que lo dio.
fn show(draft: &ItemData, proposals: &[Proposal]) -> serde_json::Result<()> {
    let proposals: Vec<(&str, Value)> = proposals
        .iter()
        .map(|proposal| {
            Ok((
                proposal.source.as_str(),
                serde_json::to_value(&proposal.data)?,
            ))
        })
        .collect::<serde_json::Result<_>>()?;
    let draft = serde_json::to_value(draft)?;
    for (field, value) in draft.as_object().into_iter().flatten() {
        let is_missing = value.is_null() || value.as_array().is_some_and(Vec::is_empty);
        if is_missing {
            continue;
        }
        let source = proposals.iter().find(|(_, data)| data[field] == *value);
        let value = match value {
            Value::String(text) => text.replace('\n', " "),
            other => other.to_string(),
        };
        let short: String = value.chars().take(110).collect();
        let source = source.map_or("—", |(source, _)| source);
        println!("  {field:<16} {short}  [{source}]");
    }
    Ok(())
}
