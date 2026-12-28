-- Lo que dijo cada fuente sobre un item, tal cual llegó. En la revisión permite
-- ver de dónde salió cada dato y elegir entre las alternativas.
CREATE TABLE proposals (
    id      INTEGER PRIMARY KEY,        -- también es el orden: la más fiable primero
    item_id INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    source  TEXT NOT NULL CONSTRAINT proposals_source
                CHECK (source IN ('crossref', 'openalex', 'arxiv', 'pdf')),
    data    TEXT NOT NULL CHECK (json_valid(data)),     -- `ItemData` en JSON

    UNIQUE (item_id, source)
) STRICT;
