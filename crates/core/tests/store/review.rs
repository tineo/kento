use kento_core::{
    AddEntry, Alternative, Contributor, Doi, Field, FieldReview, ItemData, ItemId, ItemType,
    NewEntry, Proposal, Review, ReviewStatus, Source, Store, StoreError,
};

use crate::{TestResult, pdf, person, titled};

/// Un item visto por tres fuentes que no coinciden en todo.
fn reviewed() -> TestResult<(Store, ItemId)> {
    let mut store = Store::open_in_memory()?;
    let crossref = ItemData {
        volume: Some("12".into()),
        authors: vec![person("José", "Quispe Mamani")?],
        ..titled("Minería en Puno")
    };
    let openalex = ItemData {
        volume: Some("12".into()),
        language: Some("es".into()),
        ..titled("Mineria en Puno")
    };
    let from_pdf = ItemData {
        volume: Some("XII".into()),
        ..titled("Mineria en Puno")
    };
    let proposals = [
        (Source::Crossref, crossref),
        (Source::OpenAlex, openalex),
        (Source::Pdf, from_pdf),
    ]
    .map(|(source, data)| Proposal { source, data });
    let entry = NewEntry {
        data: &Proposal::merge(&proposals),
        file: &pdf(1)?,
        text: "",
        proposals: &proposals,
    };
    match store.add_entry(entry)? {
        AddEntry::Added { item, .. } => Ok((store, item)),
        AddEntry::Duplicate(_) => Err("no se añadió".into()),
    }
}

fn review(store: &Store, item: ItemId) -> TestResult<Review> {
    Ok(store.review(item)?.ok_or("falta el item")?)
}

fn field(review: &Review, field: Field) -> TestResult<&FieldReview> {
    Ok(review
        .fields
        .iter()
        .find(|review| review.field == field)
        .ok_or("falta el campo")?)
}

#[test]
fn each_value_shows_where_it_came_from_and_the_alternatives() -> TestResult {
    let (store, item) = reviewed()?;
    let review = review(&store, item)?;
    assert_eq!(
        *field(&review, Field::Title)?,
        FieldReview {
            field: Field::Title,
            value: Some("Minería en Puno".into()),
            sources: vec![Source::Crossref],
            alternatives: vec![Alternative {
                value: "Mineria en Puno".into(),
                sources: vec![Source::OpenAlex, Source::Pdf],
            }],
        }
    );
    let volume = field(&review, Field::Volume)?;
    assert_eq!(volume.sources, [Source::Crossref, Source::OpenAlex]);
    assert_eq!(volume.alternatives.len(), 1);
    // Lo que nadie sabe no ocupa sitio, pero sí se echa en falta.
    assert!(field(&review, Field::Doi).is_err());
    assert_eq!(review.missing, [Field::Date, Field::ContainerTitle]);
    assert_eq!(store.review(ItemId(99))?, None);
    Ok(())
}

#[test]
fn a_hand_written_value_has_no_source_and_keeps_its_alternatives() -> TestResult {
    let (mut store, item) = reviewed()?;
    let mut data = store.item(item)?.ok_or("falta")?.data;
    data.title = Some("Minería en Puno y Cusco".into());
    data.language = None;
    store.update_item(item, &data)?;

    let review = review(&store, item)?;
    let title = field(&review, Field::Title)?;
    assert_eq!((title.sources.len(), title.alternatives.len()), (0, 2));
    // Un dato borrado se puede recuperar.
    let language = field(&review, Field::Language)?;
    assert_eq!((&language.value, language.alternatives.len()), (&None, 1));
    Ok(())
}

#[test]
fn editing_changes_only_that_field() -> TestResult {
    let (mut store, item) = reviewed()?;
    let before = store.item(item)?.ok_or("falta")?.data;
    store.edit_item(item, Field::Volume, " 14 ")?;
    let after = store.item(item)?.ok_or("falta")?.data;
    assert_eq!(
        after,
        ItemData {
            volume: Some("14".into()),
            ..before
        }
    );

    // Ya no lo dice ninguna fuente, pero lo que decían sigue a mano.
    let review = review(&store, item)?;
    let volume = field(&review, Field::Volume)?;
    assert_eq!((volume.sources.len(), volume.alternatives.len()), (0, 2));

    let wrong = store.edit_item(item, Field::Date, "ayer");
    assert!(matches!(wrong, Err(StoreError::InvalidValue(_))));
    assert_eq!(store.item(item)?.ok_or("falta")?.data, after);
    let ghost = store.edit_item(ItemId(99), Field::Title, "x");
    assert!(matches!(ghost, Err(StoreError::ItemNotFound(_))));
    store.confirm_item(item)?;
    let untitled = store.edit_item(item, Field::Title, "");
    assert!(matches!(untitled, Err(StoreError::MissingTitle(_))));
    Ok(())
}

#[test]
fn using_a_proposal_changes_only_that_field() -> TestResult {
    let (mut store, item) = reviewed()?;
    let before = store.item(item)?.ok_or("falta")?.data;
    store.use_proposal(item, Field::Volume, Source::Pdf)?;
    let after = store.item(item)?.ok_or("falta")?.data;
    assert_eq!(
        after,
        ItemData {
            volume: Some("XII".into()),
            ..before
        }
    );

    // Quien no propuso nada no puede borrar lo que hay.
    assert!(matches!(
        store.use_proposal(item, Field::Authors, Source::Pdf),
        Err(StoreError::NoProposal {
            field: Field::Authors,
            by: Source::Pdf,
            ..
        })
    ));
    assert!(matches!(
        store.use_proposal(item, Field::Title, Source::Arxiv),
        Err(StoreError::NoProposal {
            by: Source::Arxiv,
            ..
        })
    ));
    assert_eq!(store.item(item)?.ok_or("falta")?.data, after);
    Ok(())
}

#[test]
fn confirming_needs_a_title_and_can_be_undone() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let untitled = store.create_item(&ItemData::new(ItemType::Thesis))?;
    assert!(
        matches!(store.confirm_item(untitled), Err(StoreError::MissingTitle(id)) if id == untitled)
    );

    let item = store.create_item(&titled("a"))?;
    let status = |store: &Store| -> TestResult<ReviewStatus> {
        Ok(store.item(item)?.ok_or("falta")?.review_status)
    };
    store.confirm_item(item)?;
    assert_eq!(status(&store)?, ReviewStatus::Confirmed);

    // Se puede seguir corrigiendo, pero no dejarlo sin título.
    store.update_item(item, &titled("b"))?;
    assert_eq!(status(&store)?, ReviewStatus::Confirmed);
    assert!(
        matches!(store.update_item(item, &titled(" ")), Err(StoreError::MissingTitle(id)) if id == item)
    );
    assert_eq!(
        store.item(item)?.ok_or("falta")?.data.title.as_deref(),
        Some("b")
    );

    store.reopen_item(item)?;
    assert_eq!(status(&store)?, ReviewStatus::Draft);
    store.update_item(item, &titled(" "))?;

    let ghost = ItemId(99);
    assert!(matches!(store.confirm_item(ghost), Err(StoreError::ItemNotFound(id)) if id == ghost));
    assert!(matches!(store.reopen_item(ghost), Err(StoreError::ItemNotFound(id)) if id == ghost));
    Ok(())
}

#[test]
fn whole_names_come_with_ways_to_split_them() -> TestResult {
    let mut store = Store::open_in_memory()?;
    store.create_item(&ItemData {
        authors: vec![person("José Luis", "Quispe Mamani")?],
        ..titled("Otra obra suya")
    })?;
    let item = store.create_item(&ItemData {
        authors: vec![
            Contributor::literal("José Luis Quispe Mamani")?,
            person("Ana", "Paz")?,
            Contributor::literal("OMS")?,
        ],
        advisors: vec![Contributor::literal("Rosa Núñez")?],
        ..titled("a")
    })?;

    let review = review(&store, item)?;
    let [jose, rosa] = review.unsplit_names.as_slice() else {
        return Err(format!("se esperaban dos: {:?}", review.unsplit_names).into());
    };
    // Primero como ya está en la biblioteca, y sin repetirlo después.
    assert_eq!(jose.name, "José Luis Quispe Mamani");
    assert_eq!(
        jose.options,
        [
            person("José Luis", "Quispe Mamani")?,
            person("José", "Luis Quispe Mamani")?,
            person("José Luis Quispe", "Mamani")?,
        ]
    );
    assert_eq!(rosa.options, [person("Rosa", "Núñez")?]);
    Ok(())
}

#[test]
fn the_review_warns_about_possible_copies() -> TestResult {
    let (mut store, item) = reviewed()?;
    let copy = store.create_item(&ItemData {
        doi: Some(Doi::parse("10.1/x")?),
        ..titled("MINERÍA EN PUNO")
    })?;
    let matches = review(&store, item)?.matches;
    assert_eq!(
        matches
            .iter()
            .map(|other| other.item.id)
            .collect::<Vec<_>>(),
        [copy]
    );
    Ok(())
}

/// Al volver a preguntar, Crossref corrige el volumen y arXiv habla por primera vez.
#[test]
fn asking_again_updates_what_nobody_touched() -> TestResult {
    let (mut store, item) = reviewed()?;
    let mut data = store.item(item)?.ok_or("falta")?.data;
    data.title = Some("Título corregido a mano".into());
    data.language = None;
    store.update_item(item, &data)?;

    let latest = [
        (
            Source::Arxiv,
            ItemData {
                issue: Some("3".into()),
                ..titled("Preprint")
            },
        ),
        (
            Source::Crossref,
            ItemData {
                volume: Some("13".into()),
                ..titled("Minería en Puno, corregido")
            },
        ),
    ]
    .map(|(source, data)| Proposal { source, data });
    store.update_proposals(item, &latest)?;

    let after = store.item(item)?.ok_or("falta")?.data;
    // Lo cambiado y lo borrado a mano se respetan; lo demás se pone al día.
    let expected = ItemData {
        volume: Some("13".into()),
        issue: Some("3".into()),
        ..data
    };
    assert_eq!(after, expected);
    // Crossref ya no dice nada de los autores, pero no por eso se pierden.
    assert_eq!(after.authors.len(), 1);
    // De quien no contestó queda lo de antes, y el orden sigue siendo el de fiabilidad.
    let sources: Vec<_> = store.proposals(item)?.iter().map(|p| p.source).collect();
    assert_eq!(
        sources,
        [
            Source::Crossref,
            Source::OpenAlex,
            Source::Arxiv,
            Source::Pdf
        ]
    );
    Ok(())
}

#[test]
fn asking_again_does_not_change_a_confirmed_item() -> TestResult {
    let (mut store, item) = reviewed()?;
    store.confirm_item(item)?;
    let before = store.item(item)?.ok_or("falta")?;
    let data = titled("Otro título");
    let latest = Proposal {
        source: Source::Crossref,
        data,
    };
    store.update_proposals(item, &[latest])?;
    assert_eq!(store.item(item)?.ok_or("falta")?.data, before.data);
    let review = review(&store, item)?;
    assert_eq!(field(&review, Field::Title)?.alternatives.len(), 2);
    let ghost = store.update_proposals(ItemId(99), &[]);
    assert!(matches!(ghost, Err(StoreError::ItemNotFound(_))));
    Ok(())
}
