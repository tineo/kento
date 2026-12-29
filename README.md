# Kento

Tu biblioteca de artículos y tesis, en tu propio equipo. Añades un PDF y Kento averigua su
título, sus autores, el DOI o el resumen, sin inteligencia artificial: lee el PDF y pregunta
a Crossref, OpenAlex y arXiv. A esos servicios les llega solo el identificador de la obra,
nunca el archivo.

![Una obra en Kento: la lista a la izquierda, sus datos con la fuente de cada uno en el centro, y el PDF a la derecha](docs/interfaz.webp)

**Es una versión de prueba.** Los datos que averigua hay que revisarlos.

## Instalar

En Linux (x86_64 y ARM) y en Mac con Apple Silicon (M1 o posterior):

```sh
curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
```

El paquete para Mac puede salir unas horas después que los de Linux: si todavía no está, el
instalador lo dice. Mientras tanto, o en un Mac con Intel, se compila en un par de minutos con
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
kento ui
```

La biblioteca se abre en el navegador. Arrastra ahí tus PDF, revisa sus datos con el PDF al
lado, corrige lo que haga falta y confirma la obra. Después, cítala en APA o exporta las
referencias para LaTeX, Zotero o Mendeley. Solo atiende a tu equipo, y sus pantallas no cargan
nada de internet. Para cerrarla, pulsa Ctrl-C en la terminal.

**[Guía de uso](docs/guia.md):** añadir, revisar, buscar, citar, resolver copias, respaldar y qué
hacer si algo no va.

También funciona entera desde la terminal, sin navegador:

```sh
kento add articulo.pdf tesis.pdf   # añade PDF y busca su metadata; también *.pdf
kento search redes neuronales      # también busca dentro de los PDF
kento show 3                       # de dónde salió cada dato y qué falta
kento edit 3 fecha 2021            # corrige un dato a mano
kento confirm 3                    # la metadata está bien
kento export > referencias.bib     # todas las referencias, en BibTeX
kento help                         # todo lo demás
```

Todo queda en `~/Kento`: una copia de cada PDF y la base de datos. Los originales no se tocan.

## Citar en Google Docs

Un panel dentro de tu documento pone la cita donde está el cursor, en APA 7 o APA 6, y escribe la
bibliografía con lo que hayas citado. No hacen falta credenciales: se copia un código de Kento, se pega
una vez en el documento, y desde ahí el panel trae tus obras. [Cómo se usa](docs/google-docs.md).

![El panel de Kento, a la derecha de un documento de ejemplo con dos citas y su bibliografía](docs/panel.webp)

## Respaldar en Google Drive

```sh
kento login credenciales.json      # solo la primera vez
kento backup                       # sube lo que falte
kento restore                      # rehace la biblioteca en otro equipo
```

[Cómo conseguir `credenciales.json`](docs/google-drive.md), y qué hace exactamente con tu
Drive.
