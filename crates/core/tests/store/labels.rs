use kento_core::{CollectionId, ItemId, Store, StoreError};

use crate::{TestResult, titled};

fn tag_names(store: &Store) -> TestResult<Vec<String>> {
    Ok(store.tags()?.into_iter().map(|tag| tag.name).collect())
}

#[test]
fn collections_group_items_without_owning_them() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let item = store.create_item(&titled("a"))?;
    let water = store.create_collection(" Agua ")?;
    let mining = store.create_collection("Minería")?;
    store.add_to_collection(water, item)?;
    store.add_to_collection(water, item)?;
    store.add_to_collection(mining, item)?;

    let names = |store: &Store| -> TestResult<Vec<String>> {
        let item = store.item(item)?.ok_or("falta")?;
        Ok(item.collections.into_iter().map(|c| c.name).collect())
    };
    assert_eq!(names(&store)?, ["Agua", "Minería"]);

    store.remove_from_collection(mining, item)?;
    store.remove_from_collection(mining, item)?;
    assert_eq!(names(&store)?, ["Agua"]);

    store.delete_collection(water)?;
    assert_eq!(names(&store)?, [""; 0]);
    assert_eq!(store.collections()?.len(), 1);
    Ok(())
}

#[test]
fn collection_names_are_unique_whatever_the_case() -> TestResult {
    let mut store = Store::open_in_memory()?;
    store.create_collection("Ética")?;
    assert!(matches!(
        store.create_collection("ÉTICA"),
        Err(StoreError::CollectionExists(name)) if name == "ÉTICA"
    ));
    assert!(matches!(
        store.create_collection("  "),
        Err(StoreError::BlankName(_))
    ));
    assert_eq!(store.collections()?.len(), 1);
    Ok(())
}

#[test]
fn missing_targets_are_reported() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let item = store.create_item(&titled("a"))?;
    let collection = store.create_collection("Agua")?;
    let (no_item, no_collection) = (ItemId(70), CollectionId(80));

    assert!(matches!(
        store.add_to_collection(collection, no_item),
        Err(StoreError::ItemNotFound(id)) if id == no_item
    ));
    assert!(matches!(
        store.add_to_collection(no_collection, item),
        Err(StoreError::CollectionNotFound(id)) if id == no_collection
    ));
    assert!(matches!(
        store.delete_collection(no_collection),
        Err(StoreError::CollectionNotFound(id)) if id == no_collection
    ));
    Ok(())
}

#[test]
fn a_tag_is_recognised_whatever_the_case() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let a = store.create_item(&titled("a"))?;
    let b = store.create_item(&titled("b"))?;
    let tag = store.tag_item(a, "Ética")?;
    assert_eq!(store.tag_item(a, "ética")?, tag);
    assert_eq!(store.tag_item(b, " ÉTICA ")?, tag);
    assert_ne!(store.tag_item(b, "Etica")?, tag);

    assert_eq!(store.item(a)?.ok_or("falta")?.tags.len(), 1);
    assert_eq!(store.item(b)?.ok_or("falta")?.tags.len(), 2);
    assert!(matches!(
        store.tag_item(a, " "),
        Err(StoreError::BlankName(_))
    ));
    Ok(())
}

#[test]
fn a_tag_lives_while_some_item_carries_it() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let a = store.create_item(&titled("a"))?;
    let b = store.create_item(&titled("b"))?;
    let tag = store.tag_item(a, "ia")?;
    store.tag_item(b, "ia")?;

    store.untag_item(a, tag)?;
    assert_eq!(tag_names(&store)?, ["ia"]);
    store.untag_item(b, tag)?;
    assert_eq!(tag_names(&store)?, [""; 0]);

    // Al volver a usarla vale la escritura nueva, no la que se borró.
    store.tag_item(b, "IA")?;
    assert_eq!(tag_names(&store)?, ["IA"]);
    store.delete_item(b)?;
    assert_eq!(tag_names(&store)?, [""; 0]);
    Ok(())
}

#[test]
fn a_failed_write_leaves_nothing_behind() -> TestResult {
    let mut store = Store::open_in_memory()?;
    assert!(store.tag_item(ItemId(7), "huérfana").is_err());
    assert_eq!(tag_names(&store)?, [""; 0]);
    Ok(())
}
