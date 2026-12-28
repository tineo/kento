use kento_core::{
    ArxivId, Doi, Handle, ItemData, ItemFilter, ItemId, ItemType, MatchReason, NewEntry, Proposal,
    ReviewStatus, Source, Store, StoreError,
};

use crate::{OnDisk, TestResult, attach, pdf, titled};

fn matches(store: &Store, item: ItemId) -> TestResult<Vec<(ItemId, Vec<MatchReason>)>> {
    let found = store.matches(item)?.into_iter();
    Ok(found.map(|other| (other.item.id, other.reasons)).collect())
}

#[test]
fn each_key_gives_its_reason_and_the_firmest_goes_first() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let complete = ItemData {
        doi: Some(Doi::parse("10.1/x")?),
        arxiv_id: Some(ArxivId::parse("1706.03762")?),
        handle: Some(Handle::parse("1/2")?),
        ..titled("Minería informal")
    };
    let item = store.create_item(&complete)?;
    let blank = ItemData::new(ItemType::Article);
    let by_doi = store.create_item(&ItemData {
        doi: complete.doi.clone(),
        ..blank.clone()
    })?;
    let by_arxiv = store.create_item(&ItemData {
        arxiv_id: complete.arxiv_id.clone(),
        ..blank.clone()
    })?;
    let by_handle = store.create_item(&ItemData {
        handle: complete.handle.clone(),
        ..blank.clone()
    })?;
    let by_title = store.create_item(&titled("MINERIA INFORMAL."))?;
    let by_all = store.create_item(&complete)?;
    store.create_item(&titled("Otra cosa"))?;
    store.create_item(&blank)?;

    use MatchReason::{ArxivId as Arxiv, Doi as ByDoi, Handle as ByHandle, Title};
    assert_eq!(
        matches(&store, item)?,
        [
            (by_doi, vec![ByDoi]),
            (by_arxiv, vec![Arxiv]),
            (by_handle, vec![ByHandle]),
            (by_title, vec![Title]),
            (by_all, vec![ByDoi, Arxiv, ByHandle, Title]),
        ]
    );
    // Dos items sin ningún dato no se parecen en nada.
    let blank = store.create_item(&blank)?;
    assert_eq!(matches(&store, blank)?, []);
    assert!(matches!(
        store.matches(ItemId(99)),
        Err(StoreError::ItemNotFound(ItemId(99)))
    ));
    Ok(())
}

#[test]
fn a_subtitle_does_not_hide_the_match() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let whole = store.create_item(&titled("Minería informal en Puno: impacto en el agua"))?;
    let short = store.create_item(&titled("Minería informal en Puno"))?;
    // Otra palabra, no otra que empieza igual.
    store.create_item(&titled("Minería informal en Punooooo"))?;
    // Tres palabras son el comienzo de demasiados títulos.
    store.create_item(&titled("Minería informal en"))?;

    assert_eq!(matches(&store, whole)?, [(short, vec![MatchReason::Title])]);
    assert_eq!(matches(&store, short)?, [(whole, vec![MatchReason::Title])]);
    // Un título idéntico cuenta una vez, no como igual y además como continuación.
    let same = store.create_item(&titled("MINERÍA INFORMAL EN PUNO"))?;
    assert_eq!(
        matches(&store, short)?,
        [
            (whole, vec![MatchReason::Title]),
            (same, vec![MatchReason::Title])
        ]
    );
    Ok(())
}

#[test]
fn every_pair_is_listed_once_until_someone_decides() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let ids: Vec<ItemId> = (0..3)
        .map(|_| store.create_item(&titled("Editorial")))
        .collect::<Result<_, _>>()?;
    let [a, b, c] = ids[..] else {
        return Err("tres items".into());
    };
    let pairs = |store: &Store| -> TestResult<Vec<(ItemId, ItemId)>> {
        let found = store.duplicates()?.into_iter();
        Ok(found
            .map(|(item, other)| (item.id, other.item.id))
            .collect())
    };
    assert_eq!(pairs(&store)?, [(c, a), (c, b), (b, a)]);

    // Da igual el orden, y repetirlo no molesta.
    store.mark_distinct(a, b)?;
    store.mark_distinct(b, a)?;
    assert_eq!(pairs(&store)?, [(c, a), (c, b)]);
    assert_eq!(matches(&store, a)?, [(c, vec![MatchReason::Title])]);
    assert_eq!(matches(&store, b)?, [(c, vec![MatchReason::Title])]);
    Ok(())
}

#[test]
fn merging_keeps_the_chosen_data_and_loses_no_files() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let proposal = |source, title: &str| Proposal {
        source,
        data: titled(title),
    };
    let published = ItemData {
        doi: Some(Doi::parse("10.1/x")?),
        ..titled("Versión publicada")
    };
    let keep = store.create_item(&published)?;
    let file = attach(&mut store, keep, 1)?;
    store.set_file_text(file, "texto publicado")?;

    let preprint = ItemData {
        arxiv_id: Some(ArxivId::parse("1706.03762")?),
        ..titled("Preprint")
    };
    let entry = NewEntry {
        data: &preprint,
        file: &pdf(2)?,
        text: "texto del preprint",
        proposals: &[
            proposal(Source::Arxiv, "de arXiv"),
            proposal(Source::Pdf, "del PDF"),
        ],
    };
    store.add_entry(entry)?;
    let discard = store.list_items(&ItemFilter::default())?[0].id;
    let (reading, archive) = (
        store.create_collection("Lecturas")?,
        store.create_collection("Archivo")?,
    );
    store.add_to_collection(reading, keep)?;
    store.add_to_collection(reading, discard)?;
    store.add_to_collection(archive, discard)?;
    store.tag_item(keep, "agua")?;
    store.tag_item(discard, "minería")?;

    store.merge_items(keep, discard)?;

    assert_eq!(store.item(discard)?, None);
    let merged = store.item(keep)?.ok_or("desapareció")?;
    assert_eq!(
        merged.data,
        ItemData {
            arxiv_id: preprint.arxiv_id,
            ..published
        }
    );
    assert_eq!(merged.files.len(), 2);
    assert_eq!(merged.collections.len(), 2);
    assert_eq!(merged.tags.len(), 2);
    assert_eq!(store.proposals(keep)?.len(), 2);
    // Los dos textos se buscan ahora desde el que queda.
    for query in ["publicado", "preprint"] {
        let hits: Vec<_> = store
            .search(query, 5)?
            .iter()
            .map(|hit| hit.item.id)
            .collect();
        assert_eq!(hits, [keep], "{query}");
    }
    Ok(())
}

#[test]
fn of_two_proposals_from_the_same_source_the_kept_one_stays() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let data = titled("a");
    let mut add = |n, sources: &[Source], title: &str| -> TestResult<ItemId> {
        let proposals: Vec<_> = sources
            .iter()
            .map(|&source| Proposal {
                source,
                data: titled(title),
            })
            .collect();
        let file = pdf(n)?;
        store.add_entry(NewEntry {
            data: &data,
            file: &file,
            text: "",
            proposals: &proposals,
        })?;
        Ok(store.list_items(&ItemFilter::default())?[0].id)
    };
    let keep = add(1, &[Source::OpenAlex, Source::Pdf], "se queda")?;
    let discard = add(2, &[Source::Crossref, Source::Pdf], "se va")?;
    store.merge_items(keep, discard)?;

    let proposals = store.proposals(keep)?.into_iter();
    let titles: Vec<_> = proposals
        .map(|p| (p.source, p.data.title.unwrap_or_default()))
        .collect();
    assert_eq!(
        titles,
        [
            (Source::Crossref, "se va".to_owned()),
            (Source::OpenAlex, "se queda".to_owned()),
            (Source::Pdf, "se queda".to_owned()),
        ]
    );
    Ok(())
}

#[test]
fn nothing_unreviewed_enters_a_confirmed_item() -> TestResult {
    let volume = |store: &Store, item| -> TestResult<Option<String>> {
        Ok(store.item(item)?.ok_or("falta")?.data.volume)
    };
    for (keep_confirmed, discard_confirmed, expected) in [
        (true, false, None),
        (true, true, Some("7")),
        (false, true, Some("7")),
        (false, false, Some("7")),
    ] {
        let mut store = Store::open_in_memory()?;
        let keep = store.create_item(&titled("a"))?;
        let discard = store.create_item(&ItemData {
            volume: Some("7".into()),
            ..titled("b")
        })?;
        for (item, confirmed) in [(keep, keep_confirmed), (discard, discard_confirmed)] {
            if confirmed {
                store.confirm_item(item)?;
            }
        }
        store.merge_items(keep, discard)?;
        assert_eq!(volume(&store, keep)?.as_deref(), expected);
        let status = if keep_confirmed {
            ReviewStatus::Confirmed
        } else {
            ReviewStatus::Draft
        };
        assert_eq!(store.item(keep)?.ok_or("falta")?.review_status, status);
    }
    Ok(())
}

#[test]
fn what_was_distinct_from_the_discarded_item_stays_distinct() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let ids: Vec<ItemId> = (0..4)
        .map(|_| store.create_item(&titled("Editorial")))
        .collect::<Result<_, _>>()?;
    let [first, keep, discard, last] = ids[..] else {
        return Err("cuatro items".into());
    };
    store.mark_distinct(first, discard)?;
    store.mark_distinct(discard, last)?;
    store.mark_distinct(keep, discard)?; // Alguien cambió de idea.
    store.merge_items(keep, discard)?;
    assert_eq!(matches(&store, keep)?, []);
    assert_eq!(matches(&store, first)?, [(last, vec![MatchReason::Title])]);
    Ok(())
}

#[test]
fn an_item_is_never_merged_with_itself() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let item = store.create_item(&titled("a"))?;
    let ghost = ItemId(99);
    assert!(matches!(store.merge_items(item, item), Err(StoreError::SameItem(id)) if id == item));
    assert!(matches!(store.mark_distinct(item, item), Err(StoreError::SameItem(id)) if id == item));
    for (a, b) in [(item, ghost), (ghost, item)] {
        assert!(
            matches!(store.merge_items(a, b), Err(StoreError::ItemNotFound(id)) if id == ghost)
        );
        assert!(
            matches!(store.mark_distinct(a, b), Err(StoreError::ItemNotFound(id)) if id == ghost)
        );
    }
    assert!(store.item(item)?.is_some());
    Ok(())
}

/// Con miles de items, buscar coincidencias no puede recorrer la tabla cada vez.
#[test]
fn matching_a_large_library_is_quick() -> TestResult {
    let disk = OnDisk::new()?;
    let mut store = disk.store()?;
    disk.sql()?.execute_batch(
        "WITH RECURSIVE n (i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 3000)
         INSERT INTO items (item_type, title, doi, canonical_key)
         SELECT 'article', 'x', '10.1/' || i, 'un titulo cualquiera numero ' || i FROM n;",
    )?;
    store.create_item(&titled("Un título cualquiera número 7: con subtítulo"))?;
    let start = std::time::Instant::now();
    assert_eq!(store.duplicates()?.len(), 1);
    assert!(start.elapsed().as_millis() < 1_000, "{:?}", start.elapsed());
    Ok(())
}
