//! Lo que se exporta de una biblioteca.

use std::{error::Error, num::NonZeroU64};

use kento_core::{
    ArxivId, Contributor, Doi, Handle, Isbn, Issn, ItemData, ItemId, ItemType, LibraryPath,
    NewFile, PartialDate, Sha256, Store, StoreError,
};
use kento_export::{Exported, Format, export};
use serde_json::{Value, json};

type TestResult<T = ()> = Result<T, Box<dyn Error>>;

fn text(text: &str) -> Option<String> {
    Some(text.to_owned())
}

fn thesis() -> TestResult<ItemData> {
    Ok(ItemData {
        title: text("Implementación de un sistema web en una empresa de Lima"),
        language: text("es"),
        date: Some(PartialDate::new(2021, None, None)?),
        institution: text("Universidad Nacional Mayor de San Marcos"),
        faculty: text("Facultad de Ingeniería de Sistemas e Informática"),
        degree: text("Ingeniero de Sistemas"),
        repository_url: text("https://cybertesis.unmsm.edu.pe/handle/20.500.12672/17777"),
        handle: Handle::parse("20.500.12672/17777").ok(),
        authors: vec![Contributor::person(Some("César Augusto"), "Quispe Tineo")?],
        advisors: vec![Contributor::person(Some("Rosa Elena"), "Núñez Ayala")?],
        ..ItemData::new(ItemType::Thesis)
    })
}

fn article() -> TestResult<ItemData> {
    Ok(ItemData {
        title: text("Mercury & gold mining in Puno: 100 % of CO₂"),
        abstract_text: text("Un resumen."),
        language: text("en"),
        date: Some(PartialDate::new(2020, Some(9), Some(3))?),
        container_title: text("Revista Peruana de Ingeniería"),
        volume: text("12"),
        issue: text("3"),
        pages: text("45-58"),
        publisher: text("Editorial"),
        doi: Doi::parse("10.1234/rpi_2020").ok(),
        repository_url: text("https://ejemplo.pe/1"),
        issn: Issn::parse("0378-5955").ok(),
        authors: vec![
            Contributor::person(Some("Ana"), "Paz Soto")?,
            Contributor::literal("Organización Mundial de la Salud")?,
        ],
        ..ItemData::new(ItemType::Article)
    })
}

fn preprint() -> TestResult<ItemData> {
    Ok(ItemData {
        title: text("Attention Is All You Need"),
        date: Some(PartialDate::new(2017, Some(6), None)?),
        arxiv_id: ArxivId::parse("1706.03762").ok(),
        authors: vec![Contributor::literal("Ashish Vaswani")?],
        ..ItemData::new(ItemType::Preprint)
    })
}

fn library(items: &[ItemData]) -> TestResult<(Store, Vec<ItemId>)> {
    let mut store = Store::open_in_memory()?;
    let ids: Result<_, StoreError> = items.iter().map(|data| store.create_item(data)).collect();
    Ok((store, ids?))
}

#[test]
fn bibtex_has_what_each_kind_of_work_needs() -> TestResult {
    let (store, ids) = library(&[thesis()?, article()?, preprint()?])?;
    let Exported {
        text,
        incomplete,
        unsplit,
    } = export(&store, &ids, Format::Bibtex)?;
    let expected = r"@article{paz2020mercury,
  author = {Paz Soto, Ana and {Organizaci{\'o}n Mundial de la Salud}},
  title = {Mercury \& gold mining in {Puno}: 100 \% of {CO\textsubscript{2}}},
  journal = {Revista Peruana de Ingeniería},
  volume = {12},
  number = {3},
  pages = {45--58},
  year = {2020},
  month = sep,
  issn = {0378-5955},
  doi = {10.1234/rpi_2020},
  langid = {english},
}

@mastersthesis{quispe2021implementacion,
  author = {Quispe Tineo, C{\'e}sar Augusto},
  title = {Implementación de un sistema web en una empresa de {Lima}},
  school = {Universidad Nacional Mayor de San Marcos},
  type = {Tesis de pregrado},
  year = {2021},
  url = {https://cybertesis.unmsm.edu.pe/handle/20.500.12672/17777},
  langid = {spanish},
}

@misc{vaswani2017attention,
  author = {Vaswani, Ashish},
  title = {Attention Is All You Need},
  year = {2017},
  month = jun,
  eprint = {1706.03762},
  archiveprefix = {arXiv},
  url = {https://arxiv.org/abs/1706.03762},
}
";
    assert_eq!(text, expected);
    assert_eq!(unsplit, [ids[1]], "la OMS podría ser una persona");
    assert_eq!(incomplete, []);
    Ok(())
}

#[test]
fn csl_json_has_everything_that_is_known() -> TestResult {
    let (store, ids) = library(&[thesis()?, article()?, preprint()?])?;
    let exported = export(&store, &ids, Format::CslJson)?;
    let expected = json!([
        {
            "id": "paz2020mercury", "type": "article-journal", "language": "en",
            "title": "Mercury & gold mining in Puno: 100 % of CO₂", "abstract": "Un resumen.",
            "author": [
                {"family": "Paz Soto", "given": "Ana"},
                {"literal": "Organización Mundial de la Salud"},
            ],
            "issued": {"date-parts": [[2020, 9, 3]]},
            "container-title": "Revista Peruana de Ingeniería", "publisher": "Editorial",
            "volume": "12", "issue": "3", "page": "45-58",
            "DOI": "10.1234/rpi_2020", "ISSN": "0378-5955",
        },
        {
            "id": "quispe2021implementacion", "type": "thesis", "language": "es",
            "title": "Implementación de un sistema web en una empresa de Lima",
            "author": [{"family": "Quispe Tineo", "given": "César Augusto"}],
            "issued": {"date-parts": [[2021]]},
            "genre": "Tesis de pregrado", "publisher": "Universidad Nacional Mayor de San Marcos",
            "URL": "https://cybertesis.unmsm.edu.pe/handle/20.500.12672/17777",
        },
        {
            "id": "vaswani2017attention", "type": "article",
            "title": "Attention Is All You Need",
            "author": [{"family": "Vaswani", "given": "Ashish"}],
            "issued": {"date-parts": [[2017, 6]]},
            "publisher": "arXiv", "number": "arXiv:1706.03762",
            "URL": "https://arxiv.org/abs/1706.03762",
        },
    ]);
    assert_eq!(serde_json::from_str::<Value>(&exported.text)?, expected);
    Ok(())
}

#[test]
fn the_other_kinds_go_where_each_format_expects() -> TestResult {
    let of = |item_type| ItemData {
        title: text("Obra"),
        container_title: text("Actas"),
        publisher: text("Editorial"),
        issue: text("7"),
        ..ItemData::new(item_type)
    };
    let doctorate = ItemData {
        degree: text("Doctor en Derecho"),
        ..of(ItemType::Thesis)
    };
    let book = ItemData {
        isbn: Isbn::parse("9780306406157").ok(),
        ..of(ItemType::Book)
    };
    for (data, bibtex, csl, number) in [
        (
            of(ItemType::ConferencePaper),
            "@inproceedings{obra,\n  title = {Obra},\n  booktitle = {Actas},\n  publisher = {Editorial},\n}\n",
            "paper-conference",
            Value::Null,
        ),
        (
            of(ItemType::BookChapter),
            "@incollection{obra,\n  title = {Obra},\n  booktitle = {Actas},\n  publisher = {Editorial},\n}\n",
            "chapter",
            Value::Null,
        ),
        (
            of(ItemType::Report),
            "@techreport{obra,\n  title = {Obra},\n  institution = {Editorial},\n  number = {7},\n}\n",
            "report",
            json!("7"),
        ),
        (
            of(ItemType::Other),
            "@misc{obra,\n  title = {Obra},\n  howpublished = {Actas},\n}\n",
            "document",
            Value::Null,
        ),
        (
            doctorate,
            "@phdthesis{obra,\n  title = {Obra},\n  type = {Tesis doctoral},\n}\n",
            "thesis",
            Value::Null,
        ),
        (
            book,
            "@book{obra,\n  title = {Obra},\n  publisher = {Editorial},\n  isbn = {9780306406157},\n}\n",
            "book",
            Value::Null,
        ),
    ] {
        let (store, ids) = library(&[data])?;
        assert_eq!(export(&store, &ids, Format::Bibtex)?.text, bibtex);
        let json: Value = serde_json::from_str(&export(&store, &ids, Format::CslJson)?.text)?;
        assert_eq!(
            (&json[0]["type"], &json[0]["number"]),
            (&json!(csl), &number)
        );
    }
    Ok(())
}

/// Un informe lo publica a menudo la propia institución que lo escribe.
#[test]
fn a_report_without_a_publisher_has_its_institution() -> TestResult {
    let report = ItemData {
        title: text("Informe"),
        institution: text("SENAMHI"),
        ..ItemData::new(ItemType::Report)
    };
    let (store, ids) = library(&[report])?;
    let bibtex = export(&store, &ids, Format::Bibtex)?.text;
    assert!(bibtex.contains("institution = {SENAMHI}"), "{bibtex}");
    let json: Value = serde_json::from_str(&export(&store, &ids, Format::CslJson)?.text)?;
    assert_eq!(json[0]["publisher"], "SENAMHI");
    Ok(())
}

/// La clave de una obra no cambia según con cuáles se exporte.
#[test]
fn repeated_keys_are_numbered_in_the_whole_library() -> TestResult {
    let (store, ids) = library(&[thesis()?, article()?, thesis()?])?;
    let first_line = |items: &[ItemId]| -> TestResult<String> {
        let text = export(&store, items, Format::Bibtex)?.text;
        Ok(text.lines().next().unwrap_or_default().to_owned())
    };
    assert_eq!(
        first_line(&ids[..1])?,
        "@mastersthesis{quispe2021implementacion,"
    );
    assert_eq!(
        first_line(&ids[2..])?,
        "@mastersthesis{quispe2021implementacion-2,"
    );
    let repeated = export(&store, &[ids[1], ids[1]], Format::Bibtex)?;
    assert_eq!(repeated.text.matches('@').count(), 1);
    let (empty, only) = library(&[ItemData::new(ItemType::Book)])?;
    assert_eq!(export(&empty, &only, Format::Bibtex)?.incomplete, only);

    assert_eq!(export(&store, &[], Format::Bibtex)?.text, "");
    assert_eq!(export(&store, &[], Format::CslJson)?.text, "[]\n");
    let missing = export(&store, &[ItemId(9)], Format::Bibtex);
    assert!(matches!(missing, Err(StoreError::ItemNotFound(ItemId(9)))));
    Ok(())
}

/// Lo que necesita el panel de Google Docs para citar cada obra.
#[test]
fn apa_has_the_citation_and_the_reference_already_written() -> TestResult {
    let mut messy = article()?;
    messy.title = text("Un título\n partido");
    messy.doi = None;
    messy.repository_url = None;
    let (mut store, ids) = library(&[preprint()?, thesis()?, messy])?;
    // El PDF dice qué obra es, aunque cambie de biblioteca o se una con otra.
    let sha256 = |digit: &str| Sha256::parse(&digit.repeat(64));
    for (item, digit) in [(ids[1], "a"), (ids[1], "b"), (ids[0], "c")] {
        store.add_file(
            item,
            &NewFile {
                sha256: sha256(digit)?,
                size_bytes: NonZeroU64::MIN,
                relative_path: LibraryPath::parse(&format!("{digit}.pdf"))?,
                original_name: format!("{digit}.pdf"),
            },
        )?;
    }
    store.confirm_item(ids[1])?;
    let exported = export(&store, &ids, Format::Apa)?;
    assert_eq!(exported.unsplit, [ids[2]]);
    let all: Value = serde_json::from_str(&exported.text)?;
    assert_eq!(all["kento"], 1);
    let [messy, thesis, preprint] = &all["works"].as_array().ok_or("sin obras")?[..] else {
        return Err("no son tres".into());
    };
    let code = |digit: &str| digit.repeat(12);
    assert_eq!(
        *thesis,
        json!({
            "codes": [code("a"), code("b")],
            "title": "Implementación de un sistema web en una empresa de Lima",
            "kind": "tesis",
            "draft": false,
            "order": "quispetineo c a\t2021\timplementaciondeunsistemawebenunaempresadelima",
            "people": ["quispetineo"], "initials": "C. A.",
            "year": "2021",
            "names": ["Quispe Tineo"], "first": null,
            "link": "https://cybertesis.unmsm.edu.pe/handle/20.500.12672/17777",
            "apa7": [
                ["Quispe Tineo, C. A. (", ""], ["2021", "y"], ["). ", ""],
                ["Implementación de un sistema web en una empresa de Lima", "it"],
                [" [Tesis de pregrado, Universidad Nacional Mayor de San Marcos]. ", ""],
                ["https://cybertesis.unmsm.edu.pe/handle/20.500.12672/17777", "u"],
            ],
            "apa6": [
                ["Quispe Tineo, C. A. (", ""], ["2021", "y"], ["). ", ""],
                ["Implementación de un sistema web en una empresa de Lima", "it"],
                [" (Tesis de pregrado, Universidad Nacional Mayor de San Marcos). \
                  Recuperado de ", ""],
                ["https://cybertesis.unmsm.edu.pe/handle/20.500.12672/17777", "u"],
            ],
        })
    );
    // Un salto de línea dentro de un título partiría el párrafo donde se escriba.
    assert_eq!(messy["title"], "Un título partido");
    assert_eq!(messy["apa7"][3], json!(["Un título partido", "t"]));
    assert_eq!(
        messy["names"],
        json!(["Paz Soto y Organización Mundial de la Salud"])
    );
    assert_eq!(
        (&messy["link"], &messy["draft"]),
        (&Value::Null, &json!(true))
    );
    assert_eq!(preprint["names"], json!(["Vaswani"]));
    assert_eq!(preprint["codes"], json!([code("c")]));
    Ok(())
}

/// La sexta edición nombra a todos la primera vez, si son de tres a cinco.
#[test]
fn the_sixth_edition_names_up_to_five_authors() -> TestResult {
    for (count, expected) in [
        (2, Value::Null),
        (3, json!("A, B y C")),
        (5, json!("A, B, C, D y E")),
        (6, Value::Null),
    ] {
        let authors = ["A", "B", "C", "D", "E", "F"].iter().take(count);
        let authors = authors.map(|name| Contributor::person(Some("X"), name));
        let data = ItemData {
            authors: authors.collect::<Result<_, _>>()?,
            ..article()?
        };
        let (store, ids) = library(&[data])?;
        let work: Value = serde_json::from_str(&export(&store, &ids, Format::Apa)?.text)?;
        assert_eq!(work["works"][0]["first"], expected);
    }
    Ok(())
}
