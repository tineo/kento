//! Añade PDF a una biblioteca y muestra el borrador de cada uno para revisarlo: de
//! dónde salió cada dato, las alternativas, lo que falta y las posibles copias.
//!
//! ```sh
//! cargo run -p kento-extractor --example ingest -- mi-biblioteca articulo.pdf tesis.pdf
//! ```
//!
//! Con `KENTO_OFFLINE=1` no consulta a ningún servicio. `OPENALEX_API_KEY` y
//! `KENTO_EMAIL` son opcionales.

use std::{env, error::Error, fmt::Display, path::PathBuf};

use kento_core::{Contributor, Ingested, Library, Review};
use kento_extractor::{PdfExtractor, Poppler, Services, ServicesConfig};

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
                show(&library.store().review(item)?.ok_or("el item desapareció")?);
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

fn show(review: &Review) {
    for field in &review.fields {
        let value = field.value.as_deref().unwrap_or("—");
        println!(
            "  {:<16} {}  [{}]",
            field.field.as_str(),
            shorten(value),
            sources(&field.sources)
        );
        for other in &field.alternatives {
            println!(
                "  {:<16} o bien: {}  [{}]",
                "",
                shorten(&other.value),
                sources(&other.sources)
            );
        }
    }
    if !review.missing.is_empty() {
        println!(
            "  falta para citarla: {}",
            list(review.missing.iter().map(|field| field.as_str()))
        );
    }
    for name in review.unsplit_names.iter().take(5) {
        let options = name.options.iter().map(|option| match option {
            Contributor::Person {
                given: Some(given),
                family,
                ..
            } => format!("{given} | {family}"),
            other => other.to_string(),
        });
        println!("  separar el nombre: {}", list(options));
    }
    for other in &review.matches {
        let title = other.item.title.as_deref().unwrap_or("sin título");
        let reasons = list(other.reasons.iter());
        println!(
            "  ¿la misma obra que el item {}? «{}» ({reasons})",
            other.item.id,
            shorten(title)
        );
    }
}

fn sources(sources: &[kento_core::Source]) -> String {
    list(sources.iter().map(|source| source.as_str()))
}

fn list(values: impl Iterator<Item = impl Display>) -> String {
    values
        .map(|value| value.to_string())
        .collect::<Vec<_>>()
        .join(", ")
}

fn shorten(text: &str) -> String {
    let text = text.replace('\n', " ");
    match text.char_indices().nth(100) {
        Some((end, _)) => format!("{}…", &text[..end]),
        None => text,
    }
}
