-- La llave con la que se cifran las obras para los paneles de Google Docs de esta biblioteca. Va en
-- el código que se pega en el documento, así que es siempre la misma: hay una sola fila.
CREATE TABLE docs_panel (
    row INTEGER PRIMARY KEY CHECK (row = 1),
    key BLOB NOT NULL CHECK (length(key) = 32)
) STRICT;

INSERT INTO docs_panel (row, key) VALUES (1, randomblob(32));
