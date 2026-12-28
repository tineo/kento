-- Parejas que alguien revisó y dio por obras distintas aunque se parezcan, para no
-- volver a avisar de ellas.
CREATE TABLE distinct_items (
    item_a INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    item_b INTEGER NOT NULL REFERENCES items (id) ON DELETE CASCADE,
    PRIMARY KEY (item_a, item_b),
    CHECK (item_a < item_b)             -- cada pareja se guarda una sola vez
) STRICT, WITHOUT ROWID;

CREATE INDEX distinct_items_item_b ON distinct_items (item_b);
