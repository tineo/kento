use std::path::Path;

use kento_core::{
    ArxivId, Doi, Extraction, Extractor, ExtractorError, ItemData, ItemType, PartialDate, Proposal,
    Source,
};

use crate::{
    abstracts,
    identifiers::{self, Identifiers},
    language,
    opening::Opening,
    poppler::{PdfContent, Poppler, PopplerError},
    sources::{Services, SourceError},
    thesis, title,
};

/// Cuántos identificadores probar por servicio antes de rendirse.
const ATTEMPTS: usize = 4;

/// Lee la metadata de un PDF y, si tiene servicios, la completa con ellos.
pub struct PdfExtractor {
    poppler: Poppler,
    services: Option<Services>,
}

impl PdfExtractor {
    /// Solo con lo que dice el propio PDF.
    pub const fn offline(poppler: Poppler) -> Self {
        Self {
            poppler,
            services: None,
        }
    }

    pub const fn online(poppler: Poppler, services: Services) -> Self {
        Self {
            poppler,
            services: Some(services),
        }
    }
}

impl Extractor for PdfExtractor {
    fn extract(&self, pdf: &Path) -> Result<Extraction, ExtractorError> {
        let only = |warning: String| Extraction {
            warnings: vec![warning],
            ..Extraction::default()
        };
        let content = match self.poppler.read(pdf) {
            Ok(content) => content,
            Err(PopplerError::Protected) => {
                return Ok(only("El PDF está protegido con contraseña".into()));
            }
            Err(PopplerError::Unreadable(reason)) => {
                let warning = format!("No se pudo leer el PDF: puede que esté dañado ({reason})");
                return Ok(only(warning));
            }
            Err(error) => return Err(error.into()),
        };

        let found = identifiers::find(&content);
        let Lookup {
            mut proposals,
            mut warnings,
            incomplete,
            foreign_dois,
            foreign_arxiv_ids,
        } = match &self.services {
            Some(services) => look_up(services, &found, &Opening::new(&content.pages)),
            None => Lookup::default(),
        };

        // Lo que resultó ser de otra obra no se propone.
        let found = Identifiers {
            dois: without(found.dois, &foreign_dois),
            arxiv_ids: without(found.arxiv_ids, &foreign_arxiv_ids),
            ..found
        };
        let known_type = proposals.first().map(|proposal| proposal.data.item_type);
        let own = read_locally(&content, found, known_type);
        if own != ItemData::new(ItemType::Other) {
            proposals.push(Proposal {
                source: Source::Pdf,
                data: own,
            });
        }

        let text = content.pages.join("\n");
        if text.trim().is_empty() {
            warnings.push("El PDF no tiene texto: puede que esté escaneado".to_owned());
        }
        Ok(Extraction {
            proposals,
            text,
            warnings,
            incomplete,
        })
    }
}

fn without<T: PartialEq>(list: Vec<T>, unwanted: &[T]) -> Vec<T> {
    list.into_iter()
        .filter(|value| !unwanted.contains(value))
        .collect()
}

// Lo que dice el PDF ---------------------------------------------------------

fn read_locally(
    content: &PdfContent,
    found: Identifiers,
    known_type: Option<ItemType>,
) -> ItemData {
    // Un artículo puede decir en una nota que deriva de una tesis.
    let may_be_a_thesis = matches!(known_type, None | Some(ItemType::Thesis | ItemType::Other));
    let mut cover = may_be_a_thesis
        .then(|| thesis::read(&content.pages))
        .flatten();
    let title = title::find(content, cover.is_some(), |line| {
        cover.as_ref().is_some_and(|cover| cover.explains(line))
    });
    if let Some(cover) = &mut cover {
        let embedded = content.info.author.as_deref();
        cover.guess_author(content.front(), title.as_deref(), embedded);
    }
    let language = language::detect(&content.pages.join("\n"));
    let summary = abstracts::find(&content.pages, language);

    let doi = found.dois.into_iter().next();
    let arxiv_id = found.arxiv_ids.into_iter().next();
    let item_type = if cover.is_some() {
        ItemType::Thesis
    } else if arxiv_id.is_some() {
        ItemType::Preprint
    } else if doi.is_some() || found.issn.is_some() || summary.is_some() {
        ItemType::Article
    } else {
        ItemType::Other
    };
    let cover = cover.unwrap_or_default();
    ItemData {
        title,
        abstract_text: summary.map(|summary| summary.text),
        language: language.map(str::to_owned),
        date: cover
            .year
            .and_then(|year| PartialDate::new(year, None, None).ok()),
        doi,
        arxiv_id,
        handle: found.handle,
        isbn: found.isbn,
        issn: found.issn,
        institution: cover.institution,
        faculty: cover.faculty,
        degree: cover.degree,
        repository_url: found.repository_url,
        authors: cover.authors,
        advisors: cover.advisors,
        ..ItemData::new(item_type)
    }
}

// Lo que dicen los servicios -------------------------------------------------

#[derive(Debug, Default)]
struct Lookup {
    proposals: Vec<Proposal>,
    warnings: Vec<String>,
    incomplete: bool,
    foreign_dois: Vec<Doi>,
    foreign_arxiv_ids: Vec<ArxivId>,
}

fn look_up(services: &Services, found: &Identifiers, opening: &Opening) -> Lookup {
    let arxiv = search(&found.arxiv_ids, &found.own_arxiv_id, opening, |id| {
        services.arxiv(id)
    });

    // arXiv suele saber con qué DOI se publicó después el artículo.
    let mut dois = found.dois.clone();
    let published = arxiv.confirmed.as_ref().and_then(|data| data.doi.clone());
    dois.extend(published.filter(|doi| !found.dois.contains(doi)));
    let crossref = search(&dois, &found.own_doi, opening, |doi| services.crossref(doi));

    // OpenAlex conoce DOI que no son de Crossref y muchos abstracts que faltan ahí.
    let pending = match &crossref.confirmed {
        Some(data) if data.abstract_text.is_some() => Vec::new(),
        Some(data) => data.doi.iter().cloned().collect(),
        None => without(dois, &crossref.foreign_ids()),
    };
    let openalex = search(&pending, &found.own_doi, opening, |doi| {
        services.openalex(doi)
    });

    let mut warnings = Vec::new();
    for (name, failure) in [
        ("arXiv", &arxiv.failure),
        ("Crossref", &crossref.failure),
        ("OpenAlex", &openalex.failure),
    ] {
        warnings.extend(failure.as_ref().map(|failure| format!("{name} {failure}")));
    }
    // Hasta aquí, los avisos son todos de servicios que no contestaron.
    let incomplete = !warnings.is_empty();
    let foreign_dois = [crossref.foreign_ids(), openalex.foreign_ids()].concat();
    if crossref.confirmed.is_none() && openalex.confirmed.is_none() {
        let foreign = crossref.foreign.iter().chain(&openalex.foreign);
        warnings.extend(foreign.map(|(doi, title)| {
            format!("El DOI {doi} aparece en el PDF, pero es de otra obra: «{title}»")
        }));
    }

    let foreign_arxiv_ids = arxiv.foreign_ids();
    let confirmed = [
        (Source::Crossref, crossref.confirmed),
        (Source::OpenAlex, openalex.confirmed),
        (Source::Arxiv, arxiv.confirmed),
    ];
    let proposals = confirmed
        .into_iter()
        .filter_map(|(source, data)| {
            Some(Proposal {
                source,
                data: data?,
            })
        })
        .collect();
    Lookup {
        proposals,
        warnings,
        incomplete,
        foreign_dois,
        foreign_arxiv_ids,
    }
}

#[derive(Debug)]
struct Search<Id> {
    /// La metadata, cuando el título confirmó que es de esta obra.
    confirmed: Option<ItemData>,
    /// Identificadores de otras obras, con su título.
    foreign: Vec<(Id, String)>,
    failure: Option<SourceError>,
}

impl<Id: Clone> Search<Id> {
    fn foreign_ids(&self) -> Vec<Id> {
        self.foreign.iter().map(|(id, _)| id.clone()).collect()
    }
}

/// Pregunta por cada identificador hasta dar con el de esta obra. De `own` ya se sabe
/// que lo es: su título no tiene que coincidir, porque puede cambiar entre versiones o
/// estar traducido.
fn search<Id: Clone + PartialEq>(
    ids: &[Id],
    own: &Option<Id>,
    opening: &Opening,
    ask: impl Fn(&Id) -> Result<Option<ItemData>, SourceError>,
) -> Search<Id> {
    let mut search = Search {
        confirmed: None,
        foreign: Vec::new(),
        failure: None,
    };
    for id in ids.iter().take(ATTEMPTS) {
        let data = match ask(id) {
            Ok(Some(data)) => data,
            Ok(None) => continue,
            // Preguntarle por otro no lo va a arreglar.
            Err(error) => {
                search.failure = Some(error);
                break;
            }
        };
        match &data.title {
            Some(title) if own.as_ref() == Some(id) || opening.shows(title) => {
                search.confirmed = Some(data);
                break;
            }
            Some(title) => search.foreign.push((id.clone(), title.clone())),
            None => {}
        }
    }
    search
}
