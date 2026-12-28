# Kento

Tu biblioteca de artículos y tesis, en tu propio equipo. Añades un PDF y Kento averigua su
título, sus autores, el DOI o el resumen, sin inteligencia artificial: lee el PDF y pregunta
a Crossref, OpenAlex y arXiv. A esos servicios les llega solo el identificador de la obra,
nunca el archivo.

**Es una versión de prueba.** Todavía no exporta a BibTeX ni permite corregir los datos a
mano.

## Instalar

En Linux (x86_64 y ARM):

```sh
curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
```

En Mac todavía no hay un paquete, pero se compila en un par de minutos con
[Rust](https://rustup.rs):

```sh
cargo install --locked --git https://github.com/tineo/kento kento
```

Para leer los PDF hace falta Poppler:

```sh
sudo apt install poppler-utils     # Ubuntu y Debian
brew install poppler               # Mac
```

Las mismas órdenes sirven para actualizar. Para desinstalar, borra `~/.local/bin/kento` o usa
`cargo uninstall kento`.

## Usar

```sh
kento add articulo.pdf tesis.pdf   # añade PDF y busca su metadata; también *.pdf
kento list
kento search redes neuronales      # también busca dentro de los PDF
kento show 3                       # de dónde salió cada dato y qué falta
kento use 3 fecha pdf              # prefiere lo que dice el PDF
kento confirm 3                    # la metadata está bien
kento duplicates                   # obras que podrían ser la misma
kento help                         # todo lo demás
```

Todo queda en `~/Kento`: una copia de cada PDF y la base de datos. Los originales no se
tocan.

Si algún servicio no contesta al añadir un PDF, `kento refresh 3` vuelve a preguntar.

## Respaldar en Google Drive

```sh
kento login credenciales.json      # solo la primera vez
kento backup                       # sube lo que falte
kento restore                      # rehace la biblioteca en otro equipo
```

[Cómo conseguir `credenciales.json`](docs/google-drive.md), y qué hace exactamente con tu
Drive.
