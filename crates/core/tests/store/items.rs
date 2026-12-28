use std::{thread::sleep, time::Duration};

use kento_core::{
    ArxivId, Contributor, Doi, Handle, Isbn, Issn, ItemData, ItemFilter, ItemId, ItemSummary,
    ItemType, NewFile, PartialDate, ReviewStatus, Store, StoreError,
};

use crate::{OnDisk, TestResult, attach, pdf, person, titled};

fn complete_thesis() -> TestResult<ItemData> {
    let text = |s: &str| Some(s.to_owned());
    Ok(ItemData {
        item_type: ItemType::Thesis,
        title: text("Minería informal en Puno"),
        abstract_text: text("Estudia el impacto en el agua.\nCon dos párrafos."),
        language: text("es"),
        date: Some(PartialDate::new(2021, Some(11), Some(30))?),
        container_title: text("Actas"),
        volume: text("12A"),
        issue: text("3"),
        pages: text("1–120"),
        publisher: text("Fondo Editorial"),
        doi: Some(Doi::parse("10.1000/xyz")?),
        arxiv_id: Some(ArxivId::parse("1706.03762")?),
        handle: Some(Handle::parse("20.500.12404/18000")?),
        isbn: Some(Isbn::parse("9780262033848")?),
        issn: Some(Issn::parse("2434-561X")?),
        institution: text("Universidad Nacional del Altiplano"),
        faculty: text("Ingeniería de Minas"),
        degree: text("Ingeniero de Minas"),
        repository_url: text("https://repositorio.example.edu/1"),
        authors: vec![
            person("José", "Quispe Mamani")?,
            Contributor::person(None, "Condori")?,
            Contributor::literal("Colectivo Agua")?,
        ],
        advisors: vec![person("Rosa", "Núñez Ayala")?],
    })
}

#[test]
fn every_field_survives_the_round_trip() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let data = complete_thesis()?;
    let id = store.create_item(&data)?;

    let item = store.item(id)?.ok_or("no se guardó")?;
    assert_eq!(item.data, data);
    assert_eq!(item.id, id);
    assert_eq!(item.review_status, ReviewStatus::Draft);
    assert_eq!(
        item.canonical_key.as_deref(),
        Some("mineria informal en puno")
    );
    assert!(item.files.is_empty() && item.collections.is_empty() && item.tags.is_empty());
    Ok(())
}

#[test]
fn a_pdf_with_no_metadata_can_still_be_an_item() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let data = ItemData::new(ItemType::Other);
    let id = store.create_item(&data)?;

    let item = store.item(id)?.ok_or("no se guardó")?;
    assert_eq!(item.data, data);
    assert_eq!(item.canonical_key, None);
    Ok(())
}

#[test]
fn text_is_trimmed_and_blank_means_none() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let id = store.create_item(&ItemData {
        abstract_text: Some("\n\t ".into()),
        language: Some(String::new()),
        volume: Some(" 7 ".into()),
        ..titled("\u{a0} ")
    })?;

    let data = store.item(id)?.ok_or("no se guardó")?.data;
    assert_eq!(data.title, None);
    assert_eq!(data.abstract_text, None);
    assert_eq!(data.language, None);
    assert_eq!(data.volume.as_deref(), Some("7"));
    Ok(())
}

#[test]
fn update_replaces_everything() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let id = store.create_item(&complete_thesis()?)?;
    let before = store.item(id)?.ok_or("no se guardó")?;

    sleep(Duration::from_millis(5));
    let data = ItemData {
        authors: vec![person("Ana", "Paz")?],
        ..titled("Otro título")
    };
    store.update_item(id, &data)?;

    let after = store.item(id)?.ok_or("desapareció")?;
    assert_eq!(after.data, data);
    assert_eq!(after.canonical_key.as_deref(), Some("otro titulo"));
    assert_eq!(after.created_at, before.created_at);
    assert!(after.updated_at > before.updated_at);
    Ok(())
}

#[test]
fn missing_items_are_reported() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let ghost = ItemId(7);
    assert_eq!(store.item(ghost)?, None);
    assert!(matches!(
        store.update_item(ghost, &titled("x")),
        Err(StoreError::ItemNotFound(id)) if id == ghost
    ));
    assert!(matches!(
        store.delete_item(ghost),
        Err(StoreError::ItemNotFound(id)) if id == ghost
    ));
    Ok(())
}

#[test]
fn an_item_is_deleted_with_everything_it_has() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let id = store.create_item(&complete_thesis()?)?;
    let other = store.create_item(&titled("Otra"))?;
    let files = [attach(&mut store, id, 1)?, attach(&mut store, id, 2)?];
    let kept = attach(&mut store, other, 3)?;
    store.set_file_text(files[0], "mercurio")?;

    let removed = store.delete_item(id)?;
    assert_eq!(
        removed.iter().map(|file| file.id).collect::<Vec<_>>(),
        files
    );
    assert_eq!(store.item(id)?, None);
    assert_eq!(store.file_by_sha256(removed[0].sha256)?, None);
    assert_eq!(store.search("mercurio", 9)?, []);
    assert_eq!(
        store
            .files()?
            .iter()
            .map(|file| file.id)
            .collect::<Vec<_>>(),
        [kept]
    );
    Ok(())
}

#[test]
fn a_work_without_a_title_is_known_by_its_first_file() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let item = store.create_item(&ItemData::new(ItemType::Thesis))?;
    let summary = |store: &Store| -> TestResult<ItemSummary> {
        let listed = store.list_items(&ItemFilter::default())?.remove(0);
        let loaded = store.item(item)?.ok_or("sin obra")?;
        assert_eq!(listed, loaded.summary());
        Ok(listed)
    };
    assert_eq!(summary(&store)?.file_name, None);
    for (n, name) in [(1, "escaneado.pdf"), (2, "anexos.pdf")] {
        let file = NewFile {
            original_name: name.to_owned(),
            ..pdf(n)?
        };
        store.add_file(item, &file)?;
    }
    assert_eq!(summary(&store)?.file_name.as_deref(), Some("escaneado.pdf"));
    store.update_item(item, &titled("Con título"))?;
    assert_eq!(summary(&store)?.file_name, None);
    Ok(())
}

#[test]
fn listing_filters_and_puts_the_newest_first() -> TestResult {
    let disk = OnDisk::new()?;
    let mut store = disk.store()?;
    let article = store.create_item(&ItemData {
        date: Some(PartialDate::new(2020, Some(5), None)?),
        authors: vec![person("Ana", "Paz")?, person("Luis", "Soto")?],
        advisors: vec![person("Rosa", "Núñez")?],
        ..titled("Artículo")
    })?;
    let thesis = store.create_item(&ItemData {
        item_type: ItemType::Thesis,
        ..titled("Tesis")
    })?;
    let collection = store.create_collection("Lecturas")?;
    store.add_to_collection(collection, article)?;
    let other_collection = store.create_collection("Archivo")?;
    store.add_to_collection(other_collection, thesis)?;
    let tag = store.tag_item(thesis, "agua")?;
    store.tag_item(article, "suelo")?;
    disk.sql()?.execute(
        "UPDATE items SET review_status = 'confirmed' WHERE id = ?1",
        [thesis.0],
    )?;

    let ids = |filter: ItemFilter| -> TestResult<Vec<ItemId>> {
        Ok(store
            .list_items(&filter)?
            .iter()
            .map(|item| item.id)
            .collect())
    };
    let any = ItemFilter::default;
    assert_eq!(ids(any())?, [thesis, article]);
    assert_eq!(
        ids(ItemFilter {
            item_type: Some(ItemType::Article),
            ..any()
        })?,
        [article]
    );
    assert_eq!(
        ids(ItemFilter {
            review_status: Some(ReviewStatus::Draft),
            ..any()
        })?,
        [article]
    );
    assert_eq!(
        ids(ItemFilter {
            collection: Some(collection),
            ..any()
        })?,
        [article]
    );
    assert_eq!(
        ids(ItemFilter {
            tag: Some(tag),
            ..any()
        })?,
        [thesis]
    );
    assert_eq!(
        ids(ItemFilter {
            tag: Some(tag),
            collection: Some(collection),
            ..any()
        })?,
        []
    );

    let summary = &store.list_items(&any())?[1];
    assert_eq!(summary.title.as_deref(), Some("Artículo"));
    assert_eq!(summary.year, Some(2020));
    let authors: Vec<_> = summary.authors.iter().map(ToString::to_string).collect();
    assert_eq!(authors, ["Ana Paz", "Luis Soto"]);
    Ok(())
}
