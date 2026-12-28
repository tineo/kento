#!/bin/sh
# Usa un `kento` ya compilado como lo haría alguien, en una carpeta aparte.
set -eu

kento=$1
folder=$(mktemp -d)
trap 'rm -rf "$folder"' EXIT
export KENTO_LIBRARY="$folder/biblioteca"

cat > "$folder/prueba.pdf" <<'PDF'
%PDF-1.4
1 0 obj << /Type /Catalog /Pages 2 0 R >> endobj
2 0 obj << /Type /Pages /Kids [3 0 R] /Count 1 >> endobj
3 0 obj << /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Contents 4 0 R
  /Resources << /Font << /F1 5 0 R >> >> >> endobj
4 0 obj << /Length 104 >> stream
BT /F1 24 Tf 60 700 Td (Deep learning) Tj /F1 11 Tf 0 -40 Td (https://doi.org/10.1038/nature14539) Tj ET
endstream endobj
5 0 obj << /Type /Font /Subtype /Type1 /BaseFont /Helvetica >> endobj
trailer << /Root 1 0 R >>
%%EOF
PDF

"$kento" --version
"$kento" add --offline "$folder/prueba.pdf"
"$kento" search nature14539 | grep "Deep learning"

# Ahora con Crossref. Si no contesta, no es culpa del paquete: se avisa y ya está.
"$kento" refresh 1
"$kento" show 1
"$kento" show 1 | grep -q LeCun || echo "::warning::Crossref no contestó"
