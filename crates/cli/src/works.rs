//! Las órdenes sobre las obras de la biblioteca.

use std::{
    env,
    ffi::OsStr,
    io::{self, BufRead, IsTerminal, Write},
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

use kento_core::{
    Field, FieldReview, Ingested, ItemFilter, ItemId, ItemSummary, Library, LibraryError, Match,
    Review, ReviewStatus, SnippetPart, Source, StoreError, SyncStatus,
};
use kento_export::Format;
use kento_extractor::{PdfExtractor, Poppler, Services, ServicesConfig};

use crate::{Result, args::Selection, text};

/// Abre la biblioteca, que tiene que existir: una ruta mal escrita no debe crear otra.
pub fn library(root: &Path) -> Result<Library> {
    if Library::exists(root) {
        return Ok(Library::open(root)?);
    }
    let root = root.display();
    Err(format!("todavía no hay una biblioteca en «{root}»: empieza con `kento add`").into())
}

pub fn add(root: &Path, pdfs: &[PathBuf], offline: bool, out: &mut dyn Write) -> Result {
    let is_new = !Library::exists(root);
    let mut library = Library::open(root)?;
    if is_new {
        writeln!(out, "Biblioteca nueva en «{}».", root.display())?;
    }
    let extractor = if offline {
        PdfExtractor::offline(Poppler::default())
    } else {
        online()?
    };

    let mut failed = 0;
    let mut unfinished = Vec::new();
    for pdf in pdfs {
        writeln!(out, "\n{}", pdf.display())?;
        match library.ingest(pdf, &extractor) {
            Ok(Ingested::Added {
                item,
                warnings,
                incomplete,
                ..
            }) => {
                show_new(&library, item, &warnings, out)?;
                unfinished.extend(incomplete.then_some(item));
            }
            Ok(Ingested::Duplicate(file)) => {
                writeln!(out, "  Ya estaba: es la obra {}.", file.item_id)?;
            }
            // Esto no es cosa del PDF: a los demás les pasaría lo mismo.
            Err(error @ LibraryError::Extract(_)) => return Err(error.into()),
            Err(error) => {
                writeln!(out, "  No se añadió: {}.", text::with_causes(&error))?;
                failed += 1;
            }
        }
    }
    suggest_refresh(&unfinished, out)?;
    if failed > 0 {
        return Err(format!("sin añadir: {failed} de {}", pdfs.len()).into());
    }
    Ok(())
}

/// El extractor que consulta a los servicios. Las claves son opcionales.
pub fn online() -> Result<PdfExtractor> {
    let services = Services::new(ServicesConfig {
        openalex_key: env::var("OPENALEX_API_KEY").ok(),
        contact_email: env::var("KENTO_EMAIL").ok(),
        ..ServicesConfig::default()
    })?;
    Ok(PdfExtractor::online(Poppler::default(), services))
}

pub fn refresh(library: &mut Library, items: &[ItemId], out: &mut dyn Write) -> Result {
    let extractor = online()?;
    let mut unfinished = Vec::new();
    for &item in items {
        writeln!(out)?;
        let refreshed = library.refresh(item, &extractor)?;
        show_new(library, item, &refreshed.warnings, out)?;
        unfinished.extend(refreshed.incomplete.then_some(item));
    }
    suggest_refresh(&unfinished, out)
}

fn suggest_refresh(items: &[ItemId], out: &mut dyn Write) -> Result {
    if !items.is_empty() {
        let items: Vec<String> = items.iter().map(ToString::to_string).collect();
        let items = items.join(" ");
        writeln!(
            out,
            "\nAlgún servicio no contestó. Para volver a preguntar:"
        )?;
        writeln!(out, "kento refresh {items}")?;
    }
    Ok(())
}

fn show_new(library: &Library, item: ItemId, warnings: &[String], out: &mut dyn Write) -> Result {
    let review = library.store().review(item)?;
    let review = review.ok_or(StoreError::ItemNotFound(item))?;
    let item = review.item.summary();
    writeln!(out, "  Obra {}: {}", item.id, text::title(&item))?;
    let kind = item.item_type.label();
    writeln!(out, "  {} · {kind}", text::byline(&item))?;
    show_pending(&review, out)?;
    for warning in warnings {
        writeln!(out, "  Aviso: {warning}.")?;
    }
    Ok(())
}

/// Lo que hay que mirar de una obra antes de darla por buena.
fn show_pending(review: &Review, out: &mut dyn Write) -> Result {
    if !review.missing.is_empty() {
        let missing: Vec<&str> = review.missing.iter().map(|field| field.label()).collect();
        writeln!(out, "  Falta para citarla: {}.", missing.join(", "))?;
    }
    if let [first, ..] = review.unsplit_names.as_slice() {
        let count = review.unsplit_names.len();
        writeln!(
            out,
            "  Nombres sin separar el apellido: {count}, como «{}».",
            first.name
        )?;
    }
    for other in &review.matches {
        writeln!(
            out,
            "  ¿La misma que la {}? {}",
            other.item.id,
            describe(other)
        )?;
    }
    Ok(())
}

/// «Título» y por qué se parece.
fn describe(other: &Match) -> String {
    let reasons: Vec<String> = other.reasons.iter().map(ToString::to_string).collect();
    let title = text::shorten(&text::title(&other.item), 60);
    format!("«{title}» ({})", reasons.join(", "))
}

pub fn list(library: &Library, out: &mut dyn Write) -> Result {
    let items = library.store().list_items(&ItemFilter::default())?;
    // La lista viene con lo último primero; en una terminal, lo que se ve es el final.
    for item in items.iter().rev() {
        write_line(item, out)?;
    }
    let drafts = items
        .iter()
        .filter(|item| item.review_status == ReviewStatus::Draft);
    writeln!(
        out,
        "\nObras: {}. Por confirmar: {}.",
        items.len(),
        drafts.count()
    )?;
    Ok(())
}

/// Una obra en una lista: su número, el título y de quién es.
fn write_line(item: &ItemSummary, out: &mut dyn Write) -> Result {
    let mark = match item.review_status {
        ReviewStatus::Draft => ' ',
        ReviewStatus::Confirmed => '✓',
    };
    let title = text::shorten(&text::title(item), 70);
    writeln!(out, "{:>5} {mark} {title}", item.id)?;
    writeln!(out, "        {}", text::byline(item))?;
    Ok(())
}

pub fn search(library: &Library, words: &str, out: &mut dyn Write) -> Result {
    let hits = library.store().search(words, 20)?;
    if hits.is_empty() {
        writeln!(out, "Nada con «{words}».")?;
    }
    let bold = io::stdout().is_terminal();
    for hit in hits {
        write_line(&hit.item, out)?;
        let mark = |part: &SnippetPart| match (part.matched, bold) {
            (true, true) => format!("\x1b[1m{}\x1b[0m", part.text),
            _ => part.text.clone(),
        };
        let snippet: String = hit.snippet.iter().map(mark).collect();
        for line in text::wrap(&snippet, 8) {
            writeln!(out, "        {line}")?;
        }
        writeln!(out)?;
    }
    Ok(())
}

pub fn show(library: &Library, item: ItemId, out: &mut dyn Write) -> Result {
    let review = library.store().review(item)?;
    let review = review.ok_or(StoreError::ItemNotFound(item))?;
    let status = match review.item.review_status {
        ReviewStatus::Draft => "sin confirmar",
        ReviewStatus::Confirmed => "confirmada",
    };
    writeln!(out, "Obra {item}, {status}\n")?;
    for field in &review.fields {
        show_field(field, out)?;
    }
    writeln!(out)?;
    show_pending(&review, out)?;
    for file in &review.item.files {
        let backup = match (file.sync_status, &file.sync_error) {
            (SyncStatus::Synced, _) => "respaldado en Drive".to_owned(),
            (_, Some(error)) => format!("sin respaldar: {error}"),
            (_, None) => "sin respaldar".to_owned(),
        };
        writeln!(out, "  PDF: {} ({backup})", file.original_name)?;
    }
    if let Some((field, source)) = first_alternative(&review) {
        let field = field.label();
        writeln!(
            out,
            "\nPara usar otro valor: kento use {item} {field} {}",
            source.as_str()
        )?;
    }
    Ok(())
}

fn first_alternative(review: &Review) -> Option<(Field, Source)> {
    let mut fields = review.fields.iter();
    fields.find_map(|field| Some((field.field, *field.alternatives.first()?.sources.first()?)))
}

fn show_field(review: &FieldReview, out: &mut dyn Write) -> Result {
    let label = review.field.label();
    let value = match (&review.value, review.sources.as_slice()) {
        (None, _) => "(vacío)".to_owned(),
        (Some(value), []) => format!("{} [a mano]", text::value(review.field, value)),
        (Some(value), sources) => with_sources(review.field, value, sources),
    };
    write_cell(label, &value, out)?;
    for other in &review.alternatives {
        let value = with_sources(review.field, &other.value, &other.sources);
        write_cell("  o bien", &value, out)?;
    }
    Ok(())
}

fn with_sources(field: Field, value: &str, sources: &[Source]) -> String {
    format!("{} [{}]", text::value(field, value), text::sources(sources))
}

/// Un nombre y su valor, en dos columnas.
fn write_cell(name: &str, value: &str, out: &mut dyn Write) -> Result {
    const COLUMN: usize = 14;
    let mut name = name;
    for line in text::wrap(value, 2 + COLUMN) {
        writeln!(out, "  {name:<COLUMN$}{line}")?;
        name = "";
    }
    Ok(())
}

pub fn open(library: &Library, item: ItemId, out: &mut dyn Write) -> Result {
    let found = library
        .store()
        .item(item)?
        .ok_or(StoreError::ItemNotFound(item))?;
    if found.files.is_empty() {
        return Err(format!("la obra {item} no tiene ningún PDF").into());
    }
    for file in &found.files {
        let path = library.path_of(&file.relative_path);
        writeln!(out, "{} → {}", file.original_name, path.display())?;
        if !path.exists() {
            return Err("ese PDF no está en este equipo: `kento restore` lo baja de Drive".into());
        }
        open_outside(path.as_os_str())?;
    }
    Ok(())
}

/// Abre un archivo o una dirección con el programa que corresponda.
pub fn open_outside(target: &OsStr) -> Result {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    Command::new(program)
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|error| format!("no se pudo abrir con «{program}»: {error}"))?;
    Ok(())
}

pub fn use_proposal(
    library: &mut Library,
    item: ItemId,
    field: Field,
    source: Source,
    out: &mut dyn Write,
) -> Result {
    match library.store_mut().use_proposal(item, field, source) {
        Err(StoreError::NoProposal { .. }) => {
            let (field, source) = (field.label(), source.as_str());
            return Err(format!("{source} no dice nada de «{field}» para la obra {item}").into());
        }
        result => result?,
    }
    show_one(library, item, field, out)
}

pub fn edit(
    library: &mut Library,
    item: ItemId,
    field: Field,
    value: &str,
    out: &mut dyn Write,
) -> Result {
    library.store_mut().edit_item(item, field, value)?;
    show_one(library, item, field, out)
}

/// Cómo quedó un dato tras cambiarlo.
fn show_one(library: &Library, item: ItemId, field: Field, out: &mut dyn Write) -> Result {
    let review = library.store().review(item)?;
    let review = review.ok_or(StoreError::ItemNotFound(item))?;
    match review.fields.iter().find(|review| review.field == field) {
        Some(changed) => show_field(changed, out),
        None => write_cell(field.label(), "(vacío)", out),
    }
}

pub fn confirm(library: &mut Library, item: ItemId, out: &mut dyn Write) -> Result {
    library.store_mut().confirm_item(item)?;
    writeln!(out, "Obra {item} confirmada.")?;
    let review = library.store().review(item)?;
    show_pending(&review.ok_or(StoreError::ItemNotFound(item))?, out)
}

pub fn reopen(library: &mut Library, item: ItemId, out: &mut dyn Write) -> Result {
    library.store_mut().reopen_item(item)?;
    writeln!(out, "Obra {item} sin confirmar.")?;
    Ok(())
}

pub fn duplicates(library: &Library, out: &mut dyn Write) -> Result {
    let pairs = library.store().duplicates()?;
    if pairs.is_empty() {
        writeln!(out, "No hay obras que parezcan la misma.")?;
    }
    for (item, other) in pairs {
        write_line(&other.item, out)?;
        write_line(&item, out)?;
        let reasons: Vec<String> = other.reasons.iter().map(ToString::to_string).collect();
        writeln!(out, "        Parecen la misma por: {}.", reasons.join(", "))?;
        let (first, second) = (other.item.id, item.id);
        writeln!(
            out,
            "        kento merge {first} {second} · kento distinct {first} {second}\n"
        )?;
    }
    Ok(())
}

pub fn merge(
    library: &mut Library,
    keep: ItemId,
    discard: ItemId,
    sure: bool,
    out: &mut dyn Write,
) -> Result {
    // Si alguna no existe, lo dirá `merge_items`.
    let (kept, discarded) = (library.store().item(keep)?, library.store().item(discard)?);
    if let (Some(kept), Some(discarded), false) = (kept, discarded, sure) {
        write_line(&kept.summary(), out)?;
        write_line(&discarded.summary(), out)?;
        writeln!(
            out,
            "La obra {discard} desaparece: sus PDF, etiquetas y colecciones pasan a la {keep}, y sus\n\
             datos solo rellenan los que falten. No se puede deshacer."
        )?;
        if !agrees("¿Unirlas?", out)? {
            return Ok(());
        }
    }
    library.store_mut().merge_items(keep, discard)?;
    writeln!(out, "Unidas en la obra {keep}.")?;
    Ok(())
}

pub fn remove(library: &mut Library, item: ItemId, sure: bool, out: &mut dyn Write) -> Result {
    // Si no existe, lo dirá `remove`.
    if let (Some(found), false) = (library.store().item(item)?, sure) {
        write_line(&found.summary(), out)?;
        let names: Vec<&str> = found
            .files
            .iter()
            .map(|file| &*file.original_name)
            .collect();
        let pdfs = match names.as_slice() {
            [] => String::new(),
            names => format!(" y su PDF ({})", names.join(", ")),
        };
        writeln!(
            out,
            "Desaparece de la biblioteca, con sus datos{pdfs}. El archivo que añadiste no se\n\
             toca y, si estaba en Google Drive, allí se queda. No se puede deshacer."
        )?;
        if !agrees("¿Borrarla?", out)? {
            return Ok(());
        }
    }
    library.remove(item)?;
    writeln!(out, "Borrada la obra {item}.")?;
    Ok(())
}

/// Pregunta antes de algo que no se puede deshacer.
fn agrees(question: &str, out: &mut dyn Write) -> Result<bool> {
    write!(out, "{question} [s/N] ")?;
    out.flush()?;
    let mut answer = String::new();
    io::stdin().lock().read_line(&mut answer)?;
    let agrees = matches!(answer.trim().to_lowercase().as_str(), "s" | "si" | "sí");
    if !agrees {
        writeln!(out, "No se ha tocado nada.")?;
    }
    Ok(agrees)
}

/// Escribe las referencias en `out`, y los avisos aparte para que no acaben en el archivo.
pub fn export(library: &Library, what: Selection, format: Format, out: &mut dyn Write) -> Result {
    let listed = |filter: &ItemFilter| -> Result<Vec<ItemId>> {
        let items = library.store().list_items(filter)?;
        Ok(items.into_iter().map(|item| item.id).collect())
    };
    let items = match what {
        Selection::All => listed(&ItemFilter::default())?,
        Selection::Confirmed => listed(&ItemFilter {
            review_status: Some(ReviewStatus::Confirmed),
            ..ItemFilter::default()
        })?,
        Selection::Only(items) => items,
    };
    let exported = kento_export::export(library.store(), &items, format)?;
    write!(out, "{}", exported.text)?;
    out.flush()?;

    let mut notes = io::stderr().lock();
    for (note, items) in [
        ("Les falta algún dato para citarlas", &exported.incomplete),
        ("Con nombres sin separar del apellido", &exported.unsplit),
    ] {
        if let [first, ..] = items.as_slice() {
            let numbers: Vec<String> = items.iter().map(ToString::to_string).collect();
            let numbers = text::shorten(&numbers.join(", "), 60);
            writeln!(notes, "{note}: {numbers}. Mira `kento show {first}`.")?;
        }
    }
    Ok(())
}

pub fn distinct(library: &mut Library, a: ItemId, b: ItemId, out: &mut dyn Write) -> Result {
    library.store_mut().mark_distinct(a, b)?;
    writeln!(out, "Anotado: la {a} y la {b} son obras distintas.")?;
    Ok(())
}
