-- La copia de esta base que hay en Drive: como mucho, una fila. En la propia copia va
-- vacía, y así una biblioteca restaurada empieza la suya en vez de pisar la original.
CREATE TABLE database_copy (
    row             INTEGER PRIMARY KEY CHECK (row = 1),
    drive_file_id   TEXT NOT NULL,
    uploaded_sha256 TEXT CHECK (length(uploaded_sha256) = 64    -- NULL: subida sin confirmar
                                AND uploaded_sha256 NOT GLOB '*[^0-9a-f]*')
) STRICT;
