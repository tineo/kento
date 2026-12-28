//! La extracción completa: un PDF real, Poppler y unos servicios de mentira.
//! Necesita Poppler instalado.

mod pdf;
mod server;

use std::{error::Error, fs, path::PathBuf};

use kento_core::{
    Contributor, Extraction, Extractor, Ingested, ItemData, ItemType, Library, Proposal, Source,
};
use kento_extractor::{PdfExtractor, Poppler, ServicesConfig};
use serde_json::json;
use tempfile::TempDir;

use server::{Server, arxiv, crossref};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

const TITLE: &str = "Minería informal y calidad del agua en Puno";

/// Una primera página de artículo, con el DOI que se indique.
fn article(doi_line: &str) -> Vec<u8> {
    pdf::write(
        &[],
        &[&[
            (9, "Revista de Ingeniería 12 (2020) 45–58"),
            (9, doi_line),
            (18, "Minería informal y calidad"),
            (18, "del agua en Puno"),
            (10, "José Quispe, Ana Paz"),
            (10, "Resumen"),
            (
                10,
                "El presente trabajo estudia el impacto de la minería informal en la",
            ),
            (
                10,
                "calidad del agua de los ríos y propone medidas para las comunidades.",
            ),
            (10, "Palabras clave: minería, agua"),
        ]],
    )
}

struct Bench {
    folder: TempDir,
}

impl Bench {
    fn new() -> TestResult<Self> {
        Ok(Self {
            folder: tempfile::tempdir()?,
        })
    }

    fn write(&self, content: &[u8]) -> TestResult<PathBuf> {
        let path = self.folder.path().join("-raro.pdf");
        fs::write(&path, content)?;
        Ok(path)
    }

    fn online(&self, server: &Server, pdf: &[u8]) -> TestResult<Extraction> {
        let extractor = PdfExtractor::online(Poppler::default(), server.services()?);
        Ok(extractor
            .extract(&self.write(pdf)?)
            .map_err(|error| error.to_string())?)
    }

    fn offline(&self, pdf: &[u8]) -> TestResult<Extraction> {
        let extractor = PdfExtractor::offline(Poppler::default());
        Ok(extractor
            .extract(&self.write(pdf)?)
            .map_err(|error| error.to_string())?)
    }
}

fn sources(extraction: &Extraction) -> Vec<Source> {
    extraction
        .proposals
        .iter()
        .map(|proposal| proposal.source)
        .collect()
}

fn doi(data: &ItemData) -> Option<&str> {
    data.doi.as_ref().map(|doi| doi.as_str())
}

#[test]
fn an_article_is_completed_by_crossref_and_openalex() -> TestResult {
    let server = Server::start(vec![
        (
            "/crossref/works/10.1000%2Fpuno",
            200,
            crossref(json!({
                "type": "journal-article", "DOI": "10.1000/puno", "title": [TITLE],
                "author": [{"given": "José", "family": "Quispe"}], "container-title": ["Revista de Ingeniería"],
                "issued": {"date-parts": [[2020, 5]]}
            })),
        ),
        (
            "/openalex/works/https%3A%2F%2Fdoi.org%2F10.1000%2Fpuno",
            200,
            json!({
                "type": "article", "title": TITLE, "publication_year": 2020, "language": "es",
                "abstract_inverted_index": {"Del": [0], "índice.": [1]}
            })
            .to_string(),
        ),
    ])?;
    let found = Bench::new()?.online(&server, &article("doi:10.1000/puno."))?;

    assert_eq!(found.warnings, [""; 0]);
    assert_eq!(
        sources(&found),
        [Source::Crossref, Source::OpenAlex, Source::Pdf]
    );
    let draft = Proposal::merge(&found.proposals);
    assert_eq!(draft.item_type, ItemType::Article);
    assert_eq!(draft.title.as_deref(), Some(TITLE));
    assert_eq!(
        draft.authors,
        [Contributor::person(Some("José"), "Quispe")?]
    );
    assert_eq!(draft.abstract_text.as_deref(), Some("Del índice."));
    assert!(found.text.contains("calidad del agua de los ríos"));
    Ok(())
}

#[test]
fn a_doi_that_belongs_to_a_cited_work_is_discarded() -> TestResult {
    let other = |title: &str| crossref(json!({"type": "journal-article", "title": [title]}));
    let server = Server::start(vec![
        (
            "10.1000%2Fcitado",
            200,
            other("Historia de la minería colonial en Potosí"),
        ),
        (
            "10.1000%2Fpuno",
            200,
            crossref(json!({
                "type": "journal-article", "DOI": "10.1000/puno", "title": [TITLE], "abstract": "<jats:p>Bien.</jats:p>"
            })),
        ),
    ])?;
    // Primero aparece el ajeno, y después el propio.
    let bench = Bench::new()?;
    let found = bench.online(&server, &article("Véase 10.1000/citado y 10.1000/puno"))?;
    assert_eq!(
        doi(&Proposal::merge(&found.proposals)),
        Some("10.1000/puno")
    );
    assert_eq!(found.warnings, [""; 0]);

    // Solo el ajeno: no se propone, y se avisa.
    let found = bench.online(&server, &article("Véase 10.1000/citado"))?;
    let draft = Proposal::merge(&found.proposals);
    assert_eq!(sources(&found), [Source::Pdf]);
    assert_eq!((doi(&draft), draft.title.as_deref()), (None, Some(TITLE)));
    let [warning] = found.warnings.as_slice() else {
        return Err(format!("se esperaba un aviso: {:?}", found.warnings).into());
    };
    assert!(
        warning.contains("10.1000/citado") && warning.contains("Potosí"),
        "{warning}"
    );
    Ok(())
}

#[test]
fn a_preprint_that_was_published_later() -> TestResult {
    let published = "<arxiv:doi>10.1000/puno</arxiv:doi>";
    let server = Server::start(vec![
        (
            "/arxiv/api/query?id_list=1706.03762",
            200,
            arxiv("1706.03762v5", TITLE, published),
        ),
        (
            "10.1000%2Fpuno",
            200,
            crossref(json!({
                "type": "journal-article", "DOI": "10.1000/puno", "title": [TITLE],
                "container-title": ["Revista de Ingeniería"], "abstract": "<jats:p>Publicado.</jats:p>"
            })),
        ),
    ])?;
    let found = Bench::new()?.online(&server, &article("arXiv:1706.03762v5 [cs.CL] 6 Dec 2017"))?;
    assert_eq!(
        sources(&found),
        [Source::Crossref, Source::Arxiv, Source::Pdf]
    );
    let draft = Proposal::merge(&found.proposals);
    assert_eq!(draft.item_type, ItemType::Article);
    assert_eq!(
        draft.arxiv_id.map(|id| id.to_string()).as_deref(),
        Some("1706.03762")
    );
    assert_eq!(
        draft.container_title.as_deref(),
        Some("Revista de Ingeniería")
    );
    Ok(())
}

/// Entre versiones, un artículo puede cambiar de título; el sello no miente.
#[test]
fn the_arxiv_stamp_is_trusted_even_if_the_title_changed() -> TestResult {
    let feed = arxiv("1706.03762v9", "Un título que ya no es el del PDF", "");
    let server = Server::start(vec![("/arxiv/", 200, feed)])?;
    let bench = Bench::new()?;
    let stamped = bench.online(&server, &article("arXiv:1706.03762v5 [cs.CL] 6 Dec 2017"))?;
    assert_eq!(sources(&stamped), [Source::Arxiv, Source::Pdf]);

    // Una mención cualquiera puede ser una cita, y ahí el título sí decide.
    let mentioned = bench.online(&server, &article("Véase arXiv:1706.03762"))?;
    assert_eq!(sources(&mentioned), [Source::Pdf]);
    assert_eq!(mentioned.proposals[0].data.arxiv_id, None);
    Ok(())
}

#[test]
fn an_article_derived_from_a_thesis_is_not_a_thesis() -> TestResult {
    let server = Server::start(vec![(
        "10.1000%2Fpuno",
        200,
        crossref(json!({
            "type": "journal-article", "title": [TITLE], "abstract": "<jats:p>x</jats:p>"
        })),
    )])?;
    let note = "Tesis para optar el grado de Magíster en Minas. doi:10.1000/puno";
    let draft = Proposal::merge(&Bench::new()?.online(&server, &article(note))?.proposals);
    assert_eq!((draft.item_type, draft.degree), (ItemType::Article, None));
    Ok(())
}

/// Crossref admite una consulta a la vez por dirección, así que rechazar alguna es
/// normal cuando se comparte la conexión.
#[test]
fn a_busy_service_is_asked_again() -> TestResult {
    let work =
        json!({"type": "journal-article", "title": [TITLE], "abstract": "<jats:p>x</jats:p>"});
    let server = Server::start(vec![
        ("10.1000%2Fpuno", 429, String::new()),
        ("10.1000%2Fpuno", 503, String::new()),
        ("10.1000%2Fpuno", 200, crossref(work)),
    ])?;
    let found = Bench::new()?.online(&server, &article("doi:10.1000/puno"))?;
    assert_eq!(sources(&found), [Source::Crossref, Source::Pdf]);
    assert_eq!(found.warnings, [""; 0]);
    assert_eq!(server.requests().len(), 3);
    Ok(())
}

#[test]
fn services_that_fail_only_leave_a_warning() -> TestResult {
    let bench = Bench::new()?;
    let pdf = article("doi:10.1000/puno");
    let check = |found: &Extraction, expected: &[&str]| {
        assert_eq!(sources(found), [Source::Pdf]);
        // Sin nadie que lo desmienta, el DOI se propone para que alguien lo revise.
        assert_eq!(doi(&found.proposals[0].data), Some("10.1000/puno"));
        assert_eq!(found.warnings, expected);
    };

    let server = Server::start(vec![
        ("/crossref/", 500, "<html>".into()),
        ("/openalex/", 401, r#"{"error": "API key required"}"#.into()),
    ])?;
    check(
        &bench.online(&server, &pdf)?,
        &[
            "Crossref respondió con un error 500",
            "OpenAlex pide una clave de API",
        ],
    );

    let server = Server::start(vec![
        ("/crossref/", 200, "<html>".into()),
        ("/openalex/", 429, String::new()),
    ])?;
    check(
        &bench.online(&server, &pdf)?,
        &[
            "Crossref dio una respuesta que no se entiende",
            "OpenAlex está saturado; prueba más tarde",
        ],
    );

    // Nadie escucha en el puerto 9.
    let nowhere = "http://127.0.0.1:9".to_owned();
    let config = ServicesConfig {
        crossref_url: nowhere.clone(),
        openalex_url: nowhere,
        ..server.config()
    };
    let extractor =
        PdfExtractor::online(Poppler::default(), kento_extractor::Services::new(config)?);
    let found = extractor
        .extract(&bench.write(&pdf)?)
        .map_err(|error| error.to_string())?;
    check(&found, &["Crossref no contestó", "OpenAlex no contestó"]);
    Ok(())
}

#[test]
fn personal_details_are_sent_only_when_configured() -> TestResult {
    let bench = Bench::new()?;
    let pdf = article("doi:10.1000/puno");
    let server = Server::start(Vec::new())?;
    bench.online(&server, &pdf)?;
    for request in server.requests() {
        let request = request.to_lowercase();
        assert!(
            !request.contains("mailto") && !request.contains("authorization"),
            "{request}"
        );
        assert!(request.contains("user-agent: kento/"), "{request}");
    }

    let server = Server::start(Vec::new())?;
    let config = ServicesConfig {
        contact_email: Some("ana@example.org".into()),
        openalex_key: Some("secreta".into()),
        ..server.config()
    };
    let extractor =
        PdfExtractor::online(Poppler::default(), kento_extractor::Services::new(config)?);
    extractor
        .extract(&bench.write(&pdf)?)
        .map_err(|error| error.to_string())?;
    let requests = server.requests();
    let [to_crossref, to_openalex] = requests.as_slice() else {
        return Err(format!("se esperaban dos peticiones: {requests:?}").into());
    };
    assert!(to_crossref.contains("mailto=ana%40example.org") && !to_crossref.contains("secreta"));
    assert!(to_openalex.contains("Bearer secreta") && !to_openalex.contains("ana"));
    assert!(
        !to_openalex
            .lines()
            .next()
            .unwrap_or_default()
            .contains("secreta"),
        "la clave no va en la URL"
    );
    Ok(())
}

#[test]
fn a_thesis_goes_from_pdf_to_searchable_draft() -> TestResult {
    let bench = Bench::new()?;
    let thesis = pdf::write(
        &[
            ("Title", "Microsoft Word - tesis_final2.docx"),
            ("Author", "Usuario"),
        ],
        &[
            &[
                (16, "UNIVERSIDAD NACIONAL MAYOR DE SAN MARCOS"),
                (12, "Facultad de Ingeniería Geológica, Minera y Metalúrgica"),
                (18, "Minería informal y calidad"),
                (18, "del agua en Puno"),
                (12, "TESIS"),
                (12, "Para optar el Título Profesional de Ingeniero de Minas"),
                (12, "AUTOR"),
                (12, "José Luis QUISPE MAMANI"),
                (12, "ASESOR"),
                (12, "Dra. Rosa Elena NÚÑEZ AYALA"),
                (12, "Lima, Perú"),
                (12, "2021"),
            ],
            &[(
                12,
                "https://cybertesis.unmsm.edu.pe/handle/20.500.12672/17777",
            )],
            &[
                (12, "ÍNDICE"),
                (12, "RESUMEN ................................ iv"),
            ],
            &[
                (12, "RESUMEN"),
                (
                    12,
                    "La presente tesis estudia el impacto de la minería informal en la calidad",
                ),
                (
                    12,
                    "del agua de los ríos de la región, y propone medidas para las comunidades.",
                ),
                (12, "Palabras clave: minería, agua"),
            ],
        ],
    );
    let pdf = bench.write(&thesis)?;
    let mut library = Library::open(&bench.folder.path().join("biblioteca"))?;
    let extractor = PdfExtractor::offline(Poppler::default());
    let Ingested::Added { item, warnings, .. } = library.ingest(&pdf, &extractor)? else {
        return Err("no se añadió".into());
    };
    assert_eq!(warnings, [""; 0]);

    let data = library.store().item(item)?.ok_or("falta")?.data;
    let expected = ItemData {
        title: Some(TITLE.into()),
        abstract_text: Some(
            "La presente tesis estudia el impacto de la minería informal en la calidad del agua \
             de los ríos de la región, y propone medidas para las comunidades."
                .into(),
        ),
        language: Some("es".into()),
        date: Some(kento_core::PartialDate::new(2021, None, None)?),
        handle: Some(kento_core::Handle::parse("20.500.12672/17777")?),
        institution: Some("Universidad Nacional Mayor de San Marcos".into()),
        faculty: Some("Facultad de Ingeniería Geológica, Minera y Metalúrgica".into()),
        degree: Some("Ingeniero de Minas".into()),
        repository_url: Some("https://cybertesis.unmsm.edu.pe/handle/20.500.12672/17777".into()),
        authors: vec![Contributor::person(Some("José Luis"), "Quispe Mamani")?],
        advisors: vec![Contributor::person(Some("Rosa Elena"), "Núñez Ayala")?],
        ..ItemData::new(ItemType::Thesis)
    };
    assert_eq!(data, expected);
    assert_eq!(library.store().search("nunez comunidades", 5)?.len(), 1);
    Ok(())
}

/// Como una tesis finlandesa de verdad: el título es corto y va en letra mayor que el
/// subtítulo, el autor no tiene etiqueta y el archivo lo guarda con el apellido delante.
#[test]
fn a_thesis_with_a_short_title_and_a_subtitle() -> TestResult {
    let bench = Bench::new()?;
    let thesis = pdf::write(
        &[("Author", "Tiensuu Tuomas")],
        &[
            &[
                (12, "Tuomas Tiensuu"),
                (18, "DevSecOps adoption"),
                (14, "Improving visibility in application security"),
                (12, "Master’s thesis"),
                (12, "Master’s Degree Programme in Cybersecurity"),
                (12, "2022"),
            ],
            &[
                (10, "Author (authors)"),
                (10, "Tuomas Tiensuu"),
                (10, "Degree title"),
                (10, "Master’s Degree Programme in Cybersecurity"),
                (10, "Time"),
                (10, "April 2022"),
                (10, "Thesis title"),
                (10, "DevSecOps adoption"),
                (10, "Improving visibility in application security"),
                (10, "Supervisor"),
                (10, "Kimmo Kääriäinen"),
                (10, "Abstract"),
                (
                    10,
                    "For organizations to be able to build digital products that are as secure",
                ),
                (
                    10,
                    "as possible for their customers, security must be implemented in every step",
                ),
                (
                    10,
                    "of the development. This thesis was written at the South-Eastern Finland",
                ),
                (10, "University of Applied Sciences."),
                (10, "Keywords: DevSecOps, security"),
            ],
        ],
    );
    let found = bench.offline(&thesis)?.proposals.remove(0).data;
    assert_eq!(
        found.title.as_deref(),
        Some("DevSecOps adoption: Improving visibility in application security")
    );
    assert_eq!(
        found.authors,
        [Contributor::person(Some("Tuomas"), "Tiensuu")?]
    );
    assert_eq!(found.advisors, [Contributor::literal("Kimmo Kääriäinen")?]);
    assert_eq!(
        found.institution.as_deref(),
        Some("South-Eastern Finland University of Applied Sciences")
    );
    assert_eq!(
        found.degree.as_deref(),
        Some("Master’s Degree Programme in Cybersecurity")
    );
    Ok(())
}

#[test]
fn unreadable_pdfs_get_in_with_a_warning() -> TestResult {
    let bench = Bench::new()?;
    let scanned = bench.offline(&pdf::write(&[], &[&[]]))?;
    assert_eq!(scanned.proposals, []);
    assert_eq!(
        scanned.warnings,
        ["El PDF no tiene texto: puede que esté escaneado"]
    );

    let protected = bench.offline(&pdf::protected())?;
    assert_eq!(protected.proposals, []);
    assert_eq!(protected.warnings, ["El PDF está protegido con contraseña"]);

    let damaged = bench.offline(b"%PDF-1.4 y nada mas")?;
    assert_eq!(damaged.proposals, []);
    assert!(
        damaged.warnings[0].starts_with("No se pudo leer el PDF: puede que esté dañado ("),
        "{:?}",
        damaged.warnings
    );
    Ok(())
}
