use std::collections::{BTreeMap, BTreeSet};

use kento_core::{
    Contributor, FileId, ItemData, ItemId, ItemType, SearchHit, Store, canonical_key,
};

use crate::{OnDisk, TestResult, attach, person, titled};

fn ids(hits: &[SearchHit]) -> Vec<ItemId> {
    hits.iter().map(|hit| hit.item.id).collect()
}

fn library_with_a_thesis() -> TestResult<(Store, ItemId)> {
    let mut store = Store::open_in_memory()?;
    let id = store.create_item(&ItemData {
        item_type: ItemType::Thesis,
        abstract_text: Some("Estudia el impacto en el agua".into()),
        authors: vec![person("José", "Quispe Mamani")?],
        advisors: vec![Contributor::literal("Dra. Núñez Ayala")?],
        ..titled("Minería informal en Puno")
    })?;
    let file = attach(&mut store, id, 1)?;
    store.set_file_text(file, "Los relaves contienen\nmercurio en exceso.")?;
    store.create_item(&titled("Otra cosa"))?;
    Ok((store, id))
}

#[test]
fn finds_by_any_field_ignoring_accents_and_case() -> TestResult {
    let (store, thesis) = library_with_a_thesis()?;
    for query in [
        "mineria",
        "MINERÍA",
        "quispe",
        "nunez",
        "impacto",
        "mercurio",
        "relave",          // comienzo de «relaves»
        "quispe mercurio", // cada palabra en un campo distinto
        "mercurio, (Puno)",
        "mercurio - puno",
        "mineri\u{301}a", // acento como carácter aparte
    ] {
        assert_eq!(ids(&store.search(query, 10)?), [thesis], "{query:?}");
    }
    for query in ["mercurio plomo", "erías", "", "  ", "¿?", "-"] {
        assert_eq!(ids(&store.search(query, 10)?), [], "{query:?}");
    }
    Ok(())
}

#[test]
fn the_snippet_marks_what_matched() -> TestResult {
    let (store, _) = library_with_a_thesis()?;
    let hits = store.search("mercurio", 10)?;
    let parts: Vec<_> = hits[0]
        .snippet
        .iter()
        .map(|part| (part.text.as_str(), part.matched))
        .collect();
    assert_eq!(
        parts,
        [
            ("Los relaves contienen ", false),
            ("mercurio", true),
            (" en exceso.", false)
        ]
    );
    Ok(())
}

#[test]
fn a_title_outranks_the_body_and_the_limit_keeps_the_best() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let in_title = store.create_item(&titled("El litio"))?;
    let mut in_body = Vec::new();
    for n in 1..=3 {
        let item = store.create_item(&titled("Informe"))?;
        let file = attach(&mut store, item, n)?;
        store.set_file_text(file, "litio litio litio")?;
        in_body.push(item);
    }

    let hits = ids(&store.search("litio", 10)?);
    assert_eq!(hits.len(), 4);
    assert_eq!(hits[0], in_title);
    assert_eq!(ids(&store.search("litio", 1)?), [in_title]);
    Ok(())
}

#[test]
fn whatever_a_person_types_is_text_and_not_syntax() -> TestResult {
    let mut store = Store::open_in_memory()?;
    let item = store.create_item(&titled("Efecto «OR» de C-14: título AND NOT cierto (NEAR)"))?;
    for query in [
        "OR",
        "AND NOT",
        "c-14:",
        "NEAR(",
        "título:",
        "\"efecto",
        "cierto\"\"",
        "or*",
    ] {
        assert_eq!(ids(&store.search(query, 10)?), [item], "{query:?}");
    }

    // Nada de lo que se escriba debe dar error, tenga o no resultados.
    let pieces = [
        "\"", "'", "*", "^", ":", "-", "+", "(", ")", "{", "}", "[", "\\", ";", "%", "\0", "\u{2}",
        "\u{301}", "Ⓐ", "漢", "🙂", "OR", "NEAR", "title", "a", " ", "\n",
    ];
    let mut random = Random(1);
    for _ in 0..2_000 {
        let query: String = (0..1 + random.below(8))
            .map(|_| *random.pick(&pieces))
            .collect();
        store
            .search(&query, 5)
            .map_err(|error| format!("{query:?}: {error:?}"))?;
    }
    // Un abstract entero pegado en el buscador.
    store.search(&"efecto ".repeat(2_000), 5)?;
    Ok(())
}

/// Cualquier cambio hecho por otro programa deja anotado qué items reindexar, y el
/// índice se pone al día en cuanto Kento vuelve a escribir.
#[test]
fn changes_made_outside_are_picked_up() -> TestResult {
    let disk = OnDisk::new()?;
    let mut store = disk.store()?;
    let a = store.create_item(&titled("primero"))?;
    let b = store.create_item(&titled("segundo"))?;
    let file = attach(&mut store, a, 1)?;
    let new_item = ItemId(100);
    let sql = disk.sql()?;

    let steps: [(&str, &str, &[ItemId]); 14] = [
        (
            "UPDATE items SET title = 'zafiro' WHERE id = :a",
            "zafiro",
            &[a],
        ),
        (
            "UPDATE items SET abstract = 'topacio' WHERE id = :a",
            "topacio",
            &[a],
        ),
        (
            "INSERT INTO items (id, item_type, title) VALUES (100, 'article', 'jade')",
            "jade",
            &[new_item],
        ),
        ("DELETE FROM items WHERE id = 100", "jade", &[]),
        (
            "INSERT INTO authors (item_id, position, family_name) VALUES (:a, 1, 'Quispe')",
            "quispe",
            &[a],
        ),
        ("UPDATE authors SET family_name = 'Mamani'", "mamani", &[a]),
        ("UPDATE authors SET item_id = :b", "mamani", &[b]),
        ("DELETE FROM authors", "mamani", &[]),
        (
            "INSERT INTO file_texts VALUES (:file, 'mercurio')",
            "mercurio",
            &[a],
        ),
        ("UPDATE file_texts SET content = 'plomo'", "plomo", &[a]),
        ("UPDATE files SET item_id = :b", "plomo", &[b]),
        ("DELETE FROM file_texts", "plomo", &[]),
        (
            "INSERT INTO file_texts VALUES (:file, 'cadmio')",
            "cadmio",
            &[b],
        ),
        ("DELETE FROM files", "cadmio", &[]),
    ];
    for (change, query, expected) in steps {
        let change = change
            .replace(":a", &a.to_string())
            .replace(":b", &b.to_string())
            .replace(":file", &file.to_string());
        sql.execute(&change, [])?;
        store.create_item(&titled("cualquier otra escritura"))?;
        assert_eq!(ids(&store.search(query, 10)?), expected, "{change}");
    }

    let leftovers: u32 = sql.query_row(
        "SELECT count(*) FROM items_fts WHERE rowid NOT IN (SELECT id FROM items)",
        [],
        |row| row.get(0),
    )?;
    assert_eq!(leftovers, 0, "el índice conserva texto de items borrados");
    Ok(())
}

/// Aplica operaciones al azar y, tras cada una, compara lo que encuentra `search`
/// con una búsqueda ingenua sobre una copia de los datos en memoria.
#[test]
fn the_index_follows_every_change() -> TestResult {
    const WORDS: [&str; 10] = [
        "agua", "aguas", "minería", "red", "redes", "acción", "cusco", "río", "lima", "limón",
    ];

    /// El texto buscable de cada item y de cada archivo, ya normalizado.
    #[derive(Default)]
    struct Model {
        items: BTreeMap<ItemId, String>,
        files: BTreeMap<FileId, (ItemId, String)>,
    }

    impl Model {
        fn search(&self, prefix: &str) -> BTreeSet<ItemId> {
            let bodies = self.files.values().map(|(item, text)| (item, text));
            self.items
                .iter()
                .chain(bodies)
                .filter(|(_, text)| text.split(' ').any(|word| word.starts_with(prefix)))
                .map(|(item, _)| *item)
                .collect()
        }
    }

    let normalized = |text: &str| canonical_key(text).unwrap_or_default();
    let mut done = [0; 6];
    for seed in 1..=4 {
        let mut random = Random(seed);
        let mut store = Store::open_in_memory()?;
        let mut model = Model::default();
        for step in 0..100 {
            let mut phrase = || {
                let words: Vec<_> = (0..random.below(4)).map(|_| *random.pick(&WORDS)).collect();
                words.join(" ")
            };
            let texts = [phrase(), phrase(), phrase(), phrase(), phrase()];
            let [title, summary, author, advisor, body] = &texts;
            let data = ItemData {
                title: Some(title.clone()),
                abstract_text: Some(summary.clone()),
                authors: Contributor::literal(author).into_iter().collect(),
                advisors: Contributor::literal(advisor).into_iter().collect(),
                ..ItemData::new(ItemType::Article)
            };
            let metadata = normalized(&texts[..4].join(" "));

            let items: Vec<_> = model.items.keys().copied().collect();
            let files: Vec<_> = model.files.keys().copied().collect();
            match random.below(9) {
                0 | 1 => {
                    let item = store.create_item(&data)?;
                    model.items.insert(item, metadata);
                    done[0] += 1;
                }
                2 if !items.is_empty() => {
                    let item = *random.pick(&items);
                    store.update_item(item, &data)?;
                    model.items.insert(item, metadata);
                    done[1] += 1;
                }
                3 if !items.is_empty() => {
                    let item = *random.pick(&items);
                    let has_files = model.files.values().any(|(owner, _)| *owner == item);
                    assert_eq!(store.delete_item(item).is_err(), has_files);
                    if !has_files {
                        model.items.remove(&item);
                        done[2] += 1;
                    }
                }
                4 | 5 if !items.is_empty() => {
                    let item = *random.pick(&items);
                    let file = attach(&mut store, item, step)?;
                    model.files.insert(file, (item, String::new()));
                    done[3] += 1;
                }
                6 | 7 if !files.is_empty() => {
                    let file = *random.pick(&files);
                    store.set_file_text(file, body)?;
                    let text = normalized(body);
                    model.files.entry(file).and_modify(|entry| entry.1 = text);
                    done[4] += 1;
                }
                8 if !files.is_empty() => {
                    let file = *random.pick(&files);
                    store.remove_file(file)?;
                    model.files.remove(&file);
                    done[5] += 1;
                }
                _ => {}
            }

            for word in WORDS {
                let found: BTreeSet<_> = ids(&store.search(word, 1_000)?).into_iter().collect();
                let expected = model.search(&normalized(word));
                assert_eq!(found, expected, "semilla {seed}, paso {step}: {word}");
            }
        }
    }
    assert!(
        done.iter().all(|times| *times > 10),
        "faltó ejercitar algo: {done:?}"
    );
    Ok(())
}

/// Generador xorshift: reproducible y sin dependencias.
struct Random(u64);

impl Random {
    fn below(&mut self, limit: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as usize % limit
    }

    fn pick<'a, T>(&mut self, options: &'a [T]) -> &'a T {
        &options[self.below(options.len())]
    }
}
