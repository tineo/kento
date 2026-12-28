-- Esquema inicial de Kento. Corre dentro de una transacción; los PRAGMA de
-- conexión (foreign_keys, journal_mode, busy_timeout) los fija `Store::open`.
-- Fechas: TEXT RFC 3339 en UTC. Las listas cerradas son CONSTRAINT con nombre
-- para poder ampliarlas con ALTER TABLE ... DROP/ADD CONSTRAINT.

-- Obras ---------------------------------------------------------------------

CREATE TABLE items (
    id              INTEGER PRIMARY KEY,
    item_type       TEXT NOT NULL CONSTRAINT items_type CHECK (item_type IN (
                        'article', 'thesis', 'preprint', 'conference_paper',
                        'book', 'book_chapter', 'report', 'other')),
    review_status   TEXT NOT NULL DEFAULT 'draft'
                        CONSTRAINT items_review_status
                        CHECK (review_status IN ('draft', 'confirmed')),

    title           TEXT CHECK (trim(title) <> ''),
    abstract        TEXT,
    language        TEXT,                       -- 'es', 'en', 'pt'...
    year            INTEGER CHECK (year BETWEEN 1000 AND 9999),
    month           INTEGER CHECK (month BETWEEN 1 AND 12),
    day             INTEGER CHECK (day BETWEEN 1 AND 31),
    container_title TEXT,                       -- revista, actas o libro
    volume          TEXT,
    issue           TEXT,
    pages           TEXT,
    publisher       TEXT,

    -- Los CHECK solo admiten la forma normalizada: si 'https://doi.org/10.1/X'
    -- y '10.1/x' pudieran convivir, el nivel 2 no los vería como iguales.
    doi             TEXT CHECK (doi = lower(doi) AND doi GLOB '10.[0-9]*/?*'),
    arxiv_id        TEXT CHECK (                -- sin versión: '1706.03762'
                        arxiv_id GLOB '[0-9][0-9][0-9][0-9].[0-9][0-9][0-9][0-9]'
                        OR arxiv_id GLOB '[0-9][0-9][0-9][0-9].[0-9][0-9][0-9][0-9][0-9]'
                        OR (arxiv_id GLOB '[a-z]*/[0-9][0-9][0-9][0-9][0-9][0-9][0-9]'
                            AND arxiv_id NOT GLOB '*[.A-Z]*')),
    handle          TEXT CHECK (handle GLOB '[0-9]*/?*'),
    isbn            TEXT CHECK (length(isbn) = 13 AND isbn NOT GLOB '*[^0-9]*'),
    issn            TEXT CHECK (issn GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9][0-9][0-9X]'),
    canonical_key   TEXT,                       -- título normalizado; la calcula Rust

    -- Tesis. El asesor va en `authors` con role = 'advisor'.
    institution     TEXT,
    faculty         TEXT,
    degree          TEXT,
    repository_url  TEXT,

    created_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),
    updated_at      TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),

    CHECK (review_status = 'draft' OR title IS NOT NULL),
    CHECK (month IS NULL OR year IS NOT NULL),
    CHECK (day IS NULL OR month IS NOT NULL)
) STRICT;

-- Nivel 2 de deduplicación. A propósito NO son únicos: una coincidencia es una
-- alerta para el usuario, no un error de inserción.
CREATE INDEX items_doi           ON items (doi)           WHERE doi IS NOT NULL;
CREATE INDEX items_arxiv_id      ON items (arxiv_id)      WHERE arxiv_id IS NOT NULL;
CREATE INDEX items_handle        ON items (handle)        WHERE handle IS NOT NULL;
CREATE INDEX items_canonical_key ON items (canonical_key) WHERE canonical_key IS NOT NULL;

-- Cada fila es la firma de alguien en una obra, no una persona única.
CREATE TABLE authors (
    id           INTEGER PRIMARY KEY,
    item_id      INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    role         TEXT NOT NULL DEFAULT 'author'
                     CONSTRAINT authors_role CHECK (role IN ('author', 'advisor')),
    position     INTEGER NOT NULL CHECK (position >= 1),
    given_name   TEXT,
    family_name  TEXT,
    literal_name TEXT,      -- institución, o nombre aún sin separar

    UNIQUE (item_id, role, position),
    CHECK ((family_name IS NULL) <> (literal_name IS NULL)),
    CHECK (given_name IS NULL OR family_name IS NOT NULL)
) STRICT;

-- Archivos y respaldo -------------------------------------------------------

CREATE TABLE files (
    id                    INTEGER PRIMARY KEY,
    -- RESTRICT y no CASCADE: borrar el item perdería `drive_file_id` y dejaría
    -- una copia huérfana en Drive.
    item_id               INTEGER NOT NULL REFERENCES items (id) ON DELETE RESTRICT,
    sha256                TEXT NOT NULL UNIQUE  -- nivel 1 de deduplicación
                              CHECK (length(sha256) = 64 AND sha256 NOT GLOB '*[^0-9a-f]*'),
    size_bytes            INTEGER NOT NULL CHECK (size_bytes > 0),
    relative_path         TEXT NOT NULL UNIQUE, -- dentro de la carpeta de la biblioteca
    original_name         TEXT NOT NULL,        -- informativo: nunca identifica

    drive_file_id         TEXT UNIQUE,
    drive_uploaded_sha256 TEXT CHECK (length(drive_uploaded_sha256) = 64
                                      AND drive_uploaded_sha256 NOT GLOB '*[^0-9a-f]*'),
    sync_status           TEXT NOT NULL DEFAULT 'pending'
                              CONSTRAINT files_sync_status
                              CHECK (sync_status IN ('pending', 'synced', 'error')),
    sync_error            TEXT,
    last_synced_at        TEXT,
    created_at            TEXT NOT NULL DEFAULT (strftime('%Y-%m-%dT%H:%M:%fZ', 'now')),

    CHECK (sync_status <> 'synced'
           OR (drive_file_id IS NOT NULL
               AND drive_uploaded_sha256 IS NOT NULL
               AND last_synced_at IS NOT NULL))
) STRICT;

CREATE INDEX files_item_id ON files (item_id);

-- Aparte de `files` para no reescribir el texto en cada cambio de sync_status.
CREATE TABLE file_texts (
    file_id INTEGER PRIMARY KEY REFERENCES files (id) ON DELETE CASCADE,
    content TEXT NOT NULL
) STRICT;

-- Organización --------------------------------------------------------------

CREATE TABLE collections (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (trim(name) <> '')
) STRICT;

CREATE TABLE collection_items (
    collection_id INTEGER NOT NULL REFERENCES collections (id) ON DELETE CASCADE,
    item_id       INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    PRIMARY KEY (collection_id, item_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX collection_items_item_id ON collection_items (item_id);

CREATE TABLE tags (
    id   INTEGER PRIMARY KEY,
    name TEXT NOT NULL COLLATE NOCASE UNIQUE CHECK (trim(name) <> '')
) STRICT;

CREATE TABLE item_tags (
    item_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    tag_id  INTEGER NOT NULL REFERENCES tags (id) ON DELETE CASCADE,
    PRIMARY KEY (item_id, tag_id)
) STRICT, WITHOUT ROWID;

CREATE INDEX item_tags_tag_id ON item_tags (tag_id);

-- Búsqueda ------------------------------------------------------------------

-- Un documento por item (rowid = items.id). `authors` incluye a los asesores
-- y `body` reúne el texto extraído de todos los archivos del item.
CREATE VIRTUAL TABLE items_fts USING fts5 (
    title, authors, abstract, body,
    tokenize = 'unicode61 remove_diacritics 2'
);

-- Items con el documento desactualizado. Los triggers de más abajo los anotan y
-- `DELETE FROM search_queue`, que `Store` ejecuta antes de cada commit, los
-- reindexa. Así, cambiar diez autores rehace el documento una vez y no veinte.
CREATE TABLE search_queue (item_id INTEGER PRIMARY KEY) STRICT;

CREATE TRIGGER search_queue_flush AFTER DELETE ON search_queue
BEGIN
    DELETE FROM items_fts WHERE rowid = OLD.item_id;
    INSERT INTO items_fts (rowid, title, authors, abstract, body)
    SELECT i.id,
           i.title,
           (SELECT group_concat(name, '; ')
              FROM (SELECT coalesce(literal_name,
                                    given_name || ' ' || family_name,
                                    family_name) AS name
                      FROM authors
                     WHERE item_id = i.id
                     ORDER BY role DESC, position)),
           i.abstract,
           (SELECT group_concat(content, char(10))
              FROM (SELECT t.content
                      FROM files f
                      JOIN file_texts t ON t.file_id = f.id
                     WHERE f.item_id = i.id
                     ORDER BY f.id))
      FROM items i
     WHERE i.id = OLD.item_id;
END;

CREATE TRIGGER items_search_insert AFTER INSERT ON items
BEGIN INSERT OR IGNORE INTO search_queue VALUES (NEW.id); END;
CREATE TRIGGER items_search_update AFTER UPDATE OF title, abstract ON items
BEGIN INSERT OR IGNORE INTO search_queue VALUES (NEW.id); END;
CREATE TRIGGER items_search_delete AFTER DELETE ON items
BEGIN INSERT OR IGNORE INTO search_queue VALUES (OLD.id); END;

CREATE TRIGGER authors_search_insert AFTER INSERT ON authors
BEGIN INSERT OR IGNORE INTO search_queue VALUES (NEW.item_id); END;
CREATE TRIGGER authors_search_update AFTER UPDATE ON authors
BEGIN INSERT OR IGNORE INTO search_queue VALUES (OLD.item_id), (NEW.item_id); END;
CREATE TRIGGER authors_search_delete AFTER DELETE ON authors
BEGIN INSERT OR IGNORE INTO search_queue VALUES (OLD.item_id); END;

CREATE TRIGGER files_search_update AFTER UPDATE OF item_id ON files
BEGIN INSERT OR IGNORE INTO search_queue VALUES (OLD.item_id), (NEW.item_id); END;
CREATE TRIGGER files_search_delete AFTER DELETE ON files
BEGIN INSERT OR IGNORE INTO search_queue VALUES (OLD.item_id); END;

CREATE TRIGGER file_texts_search_insert AFTER INSERT ON file_texts
BEGIN INSERT OR IGNORE INTO search_queue SELECT item_id FROM files WHERE id = NEW.file_id; END;
CREATE TRIGGER file_texts_search_update AFTER UPDATE OF content ON file_texts
BEGIN INSERT OR IGNORE INTO search_queue SELECT item_id FROM files WHERE id = NEW.file_id; END;
CREATE TRIGGER file_texts_search_delete AFTER DELETE ON file_texts
BEGIN INSERT OR IGNORE INTO search_queue SELECT item_id FROM files WHERE id = OLD.file_id; END;
