# Cambios

## 0.5.0

Tus obras llegan al panel de Google Docs sin copiar y pegar.

- **Traer de Kento.** El botón está en el panel. Abre una ventana pequeña de Kento, aceptas en ella, y
  las obras ya están en tu documento. Basta con que Kento esté abierto en el mismo equipo. Está
  probado en Chrome y en Firefox. Con Safari, o si Kento está en otro equipo, se copian y se pegan
  como hasta ahora.
- **Te pregunta antes, y solo las entiende tu panel.** Las obras van cifradas con una llave
  que está en tu biblioteca y en el código que pegas en el documento. Van los datos para citar: los
  PDF no salen de tu equipo.
- **Cada panel, con su biblioteca.** Si Kento tiene abierta otra, el panel te avisa.

Si ya tienes el panel en un documento,
[cámbialo por el nuevo](https://github.com/tineo/kento/blob/main/docs/google-docs.md#poner-al-día-el-panel)
para que salga el botón. Tus obras y tus citas se quedan como están.

Además:

- Kento ya no deja cookies en el navegador. Las usaba para reconocerte, y el navegador se las da
  también a cualquier otro programa de tu equipo que abras en él. Si cierras la pestaña, vuelve a la
  dirección que sale en la terminal: ahora vale mientras Kento esté abierto.
- La biblioteca es solo para ti. Los PDF ya lo eran, pero la base con tus obras la podían leer los
  demás usuarios del equipo si tu carpeta personal no estaba cerrada.
- Si llevas la biblioteca de un equipo a otro con Google Drive, actualiza Kento en los dos: las
  versiones anteriores no abren una biblioteca que ya se abrió con esta.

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

## 0.4.1

El panel de Google Docs, corregido después de probarlo en un documento de verdad, y el título de los
PDF en Ubuntu 22.04.

- **Lo que otros te marcan sigue ahí.** Al corregir una obra, su referencia se escribía entera de
  nuevo y se perdían los comentarios que tuviera. Ahora solo cambian las letras que hacen falta.
- **Las notas al pie y las imágenes se quedan en su sitio.** Una cita pegada a una de ellas podía
  acabar al otro lado, y las que hubiera dentro de una cita o de una referencia se borraban si esta
  cambiaba.
- **Los anexos siguen en su página.** Con un salto de página detrás de la bibliografía, las
  referencias nuevas salían al otro lado, y el salto se borraba al cambiar la última.
- **Se cita y se sigue escribiendo.** El cursor queda detrás de la cita, no delante, y no hay que
  volver a hacer clic en el documento.
- **Pulsar dos veces no repite la cita.** La obra salía dos veces en el paréntesis, y así se quedaba.
- **La cita se ve como tu texto** también cuando no es negro, y detrás de un subíndice como el de
  «CO₂».
- **En el modo Sugerencias**, lo que se escribe detrás de una cita ya no cuenta como corregirla.
- **Traer obras es un paso menos:** se pegan en cualquier parte del panel, sin pulsar nada antes.
- Actualizar un documento largo tarda en torno a un 20 % menos.

Si ya tienes el panel en un documento,
[cámbialo por el nuevo](https://github.com/tineo/kento/blob/main/docs/google-docs.md#poner-al-día-el-panel).
Tus obras y tus citas se quedan como están.

Además:

- **Los PDF ya no quedan sin título en Ubuntu 22.04.** Pasaba con cualquier Poppler anterior al 22.05
  cuando la obra no tenía DOI, como casi todas las tesis. Si ya tienes alguna así, ábrela y pulsa
  **Volver a preguntar**; lo que hayas escrito a mano se respeta.
- **Kento se abre en el navegador que elijas**, aunque no sea el de siempre:
  `kento ui --browser chrome`, o `firefox`, o cualquier otro. Se puede
  [dejar fijo](https://github.com/tineo/kento/blob/main/docs/guia.md#abrir-la-biblioteca), y también
  vale para `kento login`.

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
