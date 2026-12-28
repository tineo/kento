# Cambios

## 0.4.0

Cita en Google Docs, en APA 7 y APA 6.

- **Un panel dentro de tu documento.** Pones el cursor, eliges la obra y la cita entra ahí. La
  bibliografía se escribe con lo citado, en orden y con su formato, bajo el título que ya tengas
  para ella. No necesita credenciales: en Kento, abre **Google Docs** y sigue los pasos.
  [Cómo se usa](https://github.com/tineo/kento/blob/main/docs/google-docs.md).
- **Respeta lo que escribes.** Solo cambia sus propias citas y referencias, y ninguna que hayas
  corregido a mano. Lo que corrijas en Kento llega al documento al actualizar.
- **Citar** enseña ahora la cita y la referencia en APA 7 y APA 6, además de LaTeX. Al pegarlas en
  Word o Google Docs llegan con sus cursivas y su sangría.
- **La universidad ya no sale como autor.** Muchas revistas peruanas la mandan así a Crossref: en
  una muestra, 4 de cada 10 artículos. Para corregir los que ya tengas, ábrelos y pulsa **Volver a
  preguntar**.

El panel se ha probado con un Google Docs simulado, no con uno de verdad. Pruébalo antes en una
copia de tu documento.

### Instalar o actualizar

En Linux (x86_64 y ARM) y en Mac con Apple Silicon (M1 o posterior):

```sh
curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
```

En un Mac con Intel se compila en un par de minutos con [Rust](https://rustup.rs):

```sh
cargo install --locked --git https://github.com/tineo/kento kento
```

Necesita Poppler: `sudo apt install poppler-utils` en Ubuntu y Debian, o `brew install poppler`
en Mac.

## 0.3.1

Lee mejor las tesis, con lo aprendido de las primeras de verdad.

- Un título corto ya no se pierde cuando lleva un subtítulo debajo.
- Si el archivo guarda el nombre del autor al revés que la portada, sabe cuál es el apellido. Si
  solo lo dice el PDF, pregunta cuál es en vez de darlo por hecho.
- Reconoce el nombre completo de las universidades en inglés, y el grado cuando la portada solo
  nombra el programa.

Para corregir las obras que ya tienes, ábrelas y pulsa **Volver a preguntar**. Lo que hayas
cambiado a mano se respeta.

### Instalar o actualizar

En Linux (x86_64 y ARM) y en Mac con Apple Silicon (M1 o posterior):

```sh
curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
```

En un Mac con Intel se compila en un par de minutos con [Rust](https://rustup.rs):

```sh
cargo install --locked --git https://github.com/tineo/kento kento
```

Necesita Poppler: `sudo apt install poppler-utils` en Ubuntu y Debian, o `brew install poppler`
en Mac.

## 0.3.0

Exporta tus referencias a BibTeX y CSL-JSON.

- **Exportar**, bajo la lista, guarda las de las obras que se ven: todas, las confirmadas o las
  de una búsqueda. En la terminal, `kento export > referencias.bib`.
- **Citar** copia la referencia de una obra.
- Las tesis salen con su nombre, «Tesis de pregrado», «de maestría» o «doctoral», y su
  universidad.
- Avisa de las obras a las que les falta algún dato para citarlas.
- Borra una obra con su PDF, también con `kento remove 3`.

Sirve para LaTeX, Pandoc, Zotero y Mendeley. Cómo se usa, paso a paso:
[guía de uso](https://github.com/tineo/kento/blob/main/docs/guia.md).

### Instalar o actualizar

En Linux (x86_64 y ARM) y en Mac con Apple Silicon (M1 o posterior):

```sh
curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
```

En un Mac con Intel se compila en un par de minutos con [Rust](https://rustup.rs):

```sh
cargo install --locked --git https://github.com/tineo/kento kento
```

Necesita Poppler: `sudo apt install poppler-utils` en Ubuntu y Debian, o `brew install poppler`
en Mac.

## 0.2.0

Interfaz gráfica: `kento ui` abre la biblioteca en el navegador.

- Enseña cada obra con su PDF al lado, de dónde salió cada dato y qué falta para citarla.
- Corrige cualquier dato a mano, también desde la terminal: `kento edit 3 fecha 2021`.
- Separa con un clic los nombres que llegan sin separar el apellido.
- Añade PDF arrastrándolos, compara las posibles copias y respalda en Google Drive.
- Si no encuentra el título, como en un PDF escaneado, muestra el nombre del archivo.

Solo atiende a tu equipo, y sus pantallas no cargan nada de internet. Cómo se usa, paso a paso:
[guía de uso](https://github.com/tineo/kento/blob/main/docs/guia.md).

### Instalar o actualizar

En Linux (x86_64 y ARM):

```sh
curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
```

En Mac falta el paquete, pero se compila en un par de minutos con [Rust](https://rustup.rs):

```sh
cargo install --locked --git https://github.com/tineo/kento kento
```

Necesita Poppler: `sudo apt install poppler-utils` en Ubuntu y Debian, o `brew install poppler`
en Mac.

## 0.1.0

Primera versión para probar.

- Añade PDF y busca su metadata en el propio archivo, Crossref, OpenAlex y arXiv.
- Reconoce las tesis: universidad, facultad, grado y asesor.
- Busca en títulos, autores, resúmenes y el texto de los PDF.
- Muestra de dónde salió cada dato, qué falta para citar la obra y qué copias parece haber.
- Respalda la biblioteca en tu Google Drive y la restaura en otro equipo.

Todavía no exporta a BibTeX ni CSL-JSON, ni permite corregir los datos a mano o borrar una
obra.

### Instalar

En Linux (x86_64 y ARM):

```sh
curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
```

En Mac falta el paquete, pero se compila en un par de minutos con [Rust](https://rustup.rs):

```sh
cargo install --locked --git https://github.com/tineo/kento kento
```

Necesita Poppler: `sudo apt install poppler-utils` en Ubuntu y Debian, o `brew install poppler`
en Mac. En el [README](https://github.com/tineo/kento#usar) están los primeros pasos.
