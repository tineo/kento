# Cómo usar Kento

Antes de empezar, [instala Kento y Poppler](../README.md#instalar).

- [Abrir la biblioteca](#abrir-la-biblioteca)
- [Añadir PDF](#añadir-pdf)
- [Revisar y confirmar](#revisar-y-confirmar)
- [Buscar](#buscar)
- [Citar y exportar](#citar-y-exportar)
- [Resolver posibles copias](#resolver-posibles-copias)
- [Borrar una obra](#borrar-una-obra)
- [Respaldar en Google Drive](#respaldar-en-google-drive)
- [Usarlo desde la terminal](#usarlo-desde-la-terminal)
- [Dónde queda todo](#dónde-queda-todo)
- [Si algo no va](#si-algo-no-va)

## Abrir la biblioteca

```sh
kento ui
```

La biblioteca se abre en el navegador. Deja esa terminal abierta mientras la uses y, para
terminar, pulsa Ctrl-C en ella.

Para abrirla en un navegador que no sea el de siempre, indícalo:

```sh
kento ui --browser chrome
```

Puede ser `chrome`, `firefox` o cualquier otro, por el nombre de su programa, como `chromium`, o de
su aplicación, si usas un Mac, como `Safari`. Para que sea siempre ese, pon la variable
`KENTO_BROWSER`: añade `export KENTO_BROWSER=chrome` al final de `~/.bashrc` (en un Mac, de
`~/.zshrc`) y abre otra terminal.

Si el navegador no se abre solo, copia la dirección que sale en la terminal. Vale una sola vez:
si la necesitas de nuevo, vuelve a ejecutar `kento ui`.

## Añadir PDF

Pulsa **Añadir PDF** o arrástralos a la ventana, todos los que quieras a la vez. Con cada uno,
Kento:

1. guarda una copia en su carpeta, sin tocar el original;
2. busca dentro el DOI, el identificador de arXiv, el ISBN, el resumen y los demás datos;
3. si hay DOI o arXiv, pregunta por él a Crossref, OpenAlex y arXiv.

Un archivo que ya tenías no se añade dos veces, aunque ahora se llame de otra forma.

Las tesis no suelen estar en esos servicios. Sus datos salen de la portada y las primeras
páginas (universidad, facultad, grado, asesor), así que conviene revisarlos con más cuidado.

## Revisar y confirmar

![Una obra: la lista a la izquierda, sus datos con la fuente de cada uno en el centro, y el PDF a la derecha](interfaz.webp)

Todo llega **por confirmar**, con un punto naranja en la lista. Abre una obra y compara sus
datos con el PDF, que está al lado:

- **De dónde salió cada dato.** Lo dice el cuadro de color: Crossref, OpenAlex, arXiv, PDF o a
  mano. Si las fuentes no coinciden, la otra versión sale debajo, con **Usar este**.
- **Corregir** cambia un dato a mano y **Añadir** rellena uno vacío. *Falta para citarla* señala
  los que hacen falta en una bibliografía.
- **Separar los nombres.** «Ana Paz Soto» no dice dónde empieza el apellido, y al citar
  importa. Kento propone las formas posibles, o puedes escribirlo tú: `Paz Soto, Ana`.
- **Volver a preguntar** consulta otra vez los servicios, por si alguno no contestó. Lo que
  cambiaste a mano se respeta.

Cuando esté todo bien, pulsa **Confirmar**. Los botones *Por confirmar* y *Confirmadas*, sobre
la lista, sirven para ver qué queda por revisar.

## Buscar

Escribe en el cuadro de arriba a la izquierda. Busca en los títulos, los autores, los resúmenes
y el texto de los PDF, sin que importen las tildes ni las mayúsculas. Si escribes varias
palabras, encuentra las obras que las tienen todas.

La tecla `/` lleva al buscador, y las flechas recorren la lista.

## Citar y exportar

**Citar**, en una obra, enseña cómo se la cita en **APA 7**, **APA 6** y **LaTeX**. Copia lo que
necesites y pégalo donde escribes: en Word o en Google Docs, la referencia llega con sus cursivas y
su sangría.

**Si escribes en Google Docs**, hay algo mejor: un [panel dentro del documento](google-docs.md) que
pone la cita donde está el cursor y escribe la bibliografía solo.

**Exportar**, debajo de la lista, guarda en un archivo las referencias de todas las obras que se
ven: para elegir cuáles, busca o filtra antes.

- **BibTeX** (`kento.bib`) es para LaTeX. También lo importan Zotero y Mendeley.
- **CSL-JSON** (`kento.json`) es para Pandoc.

Si a alguna obra le falta un dato para citarla, o tiene nombres sin separar del apellido, Kento
lo avisa al exportar.

Con LaTeX y las normas APA, por ejemplo:

```latex
\documentclass{article}
\usepackage[spanish]{babel}
\usepackage{csquotes}
\usepackage[style=apa]{biblatex}
\addbibresource{kento.bib}

\begin{document}
El sistema redujo la rotura de existencias \parencite{quispe2021implementacion}.
\printbibliography
\end{document}
```

La clave de cada obra, como `quispe2021implementacion`, sale del apellido, el año y el título.
Si corriges uno de esos datos, la clave cambia; por eso conviene confirmar las obras antes de
citarlas.

## Resolver posibles copias

A veces tienes un preprint y su versión publicada, o dos versiones de la misma tesis. Kento no
las junta por su cuenta: las reúne en **Posibles copias** para que decidas tú.

![Dos versiones de un artículo, comparadas dato a dato](copias.webp)

- **Unir en la primera** o **en la segunda** deja una sola obra, con los PDF de las dos. Conserva
  los datos de la que elijas y solo rellena los que le falten con los de la otra. No se puede
  deshacer.
- **Son obras distintas** hace que no se vuelva a avisar de esa pareja.

## Borrar una obra

**Borrar esta obra**, al final de sus datos, la quita de la biblioteca con su PDF. El archivo que
añadiste no se toca y, si estaba en Google Drive, allí se queda. No se puede deshacer.

## Respaldar en Google Drive

La primera vez necesitas un archivo de credenciales, que se crea gratis en Google Cloud:
[cómo conseguirlo](google-drive.md). Luego, en **Google Drive**:

1. pulsa **Elegir credenciales.json** y da permiso en la página de Google que se abre;
2. pulsa **Respaldar ahora**.

Solo sube lo que falte, así que repítelo cuando añadas o corrijas algo: no lo hace solo.

Para recuperar la biblioteca en otro equipo, instala Kento allí y ejecuta:

```sh
kento login credenciales.json
kento restore
```

## Usarlo desde la terminal

Todo lo anterior se puede hacer sin el navegador. El número de cada obra sale en `kento list`.

| Orden | Para qué |
| --- | --- |
| `kento add *.pdf` | Añadir PDF. Con `--offline`, sin preguntar a ningún servicio |
| `kento list` | Ver todas las obras |
| `kento search calidad agua` | Buscar |
| `kento open 3` | Abrir su PDF |
| `kento show 3` | Ver de dónde salió cada dato y qué falta |
| `kento edit 3 fecha 2021` | Corregir un dato |
| `kento edit 3 autores "Paz Soto, Ana; Rey, Luis"` | Corregir los autores, separados por `;` |
| `kento use 3 titulo pdf` | Usar lo que dice otra fuente |
| `kento confirm 3` | Dar por buenos sus datos (`reopen` lo deshace) |
| `kento refresh 3` | Volver a preguntar a los servicios |
| `kento export > referencias.bib` | Exportar todas las referencias en BibTeX |
| `kento export --confirmed > referencias.bib` | Solo las confirmadas |
| `kento export 3 5 --csl > referencias.json` | Solo esas, en CSL-JSON |
| `kento duplicates` | Ver las posibles copias |
| `kento merge 3 5` | Unir dos obras: se queda la primera |
| `kento distinct 3 5` | Anotar que son distintas |
| `kento remove 3` | Borrar una obra y su PDF |
| `kento backup` | Respaldar en Google Drive |

`kento help` las muestra todas.

## Dónde queda todo

En la carpeta `Kento` de tu usuario: los PDF en `files` y lo demás en `kento.db`. Para tener la
biblioteca en otro sitio, o más de una, indica la carpeta:

```sh
kento --library ~/Documentos/tesis ui
```

Para que sea siempre esa, pon la variable `KENTO_LIBRARY`.

Para hacer una copia sin Google Drive, cierra Kento y copia la carpeta entera.

## Si algo no va

**«Falta pdftotext».** Es parte de Poppler: `sudo apt install poppler-utils` en Ubuntu y Debian,
o `brew install poppler` en Mac.

**macOS no deja abrir Kento.** Pasa si bajas el paquete con el navegador, porque no lleva la firma
de una cuenta de Apple. Con [la orden de instalación](../README.md#instalar) no hay problema.

**«El PDF no tiene texto: puede que esté escaneado».** Kento lee texto, no imágenes. Puedes
escribir los datos a mano, o pasarle antes un reconocimiento de texto, por ejemplo con
[OCRmyPDF](https://ocrmypdf.readthedocs.io), añadir el archivo resultante y borrar la obra que
quedó sin datos:

```sh
sudo apt install ocrmypdf tesseract-ocr-spa     # Ubuntu y Debian
brew install ocrmypdf tesseract-lang            # Mac
ocrmypdf -l spa tesis.pdf tesis-con-texto.pdf
```

**«El PDF está protegido con contraseña».** Quítasela y vuelve a añadirlo, o escribe los datos a
mano.

**«arXiv está saturado» o «no contestó».** La obra se añadió con lo que dice el PDF. Más tarde,
ábrela y pulsa **Volver a preguntar**.

**«OpenAlex pide una clave de API».** Es gratis: se saca en
[su página](https://openalex.org/settings/api) y se pone en la variable `OPENALEX_API_KEY`. Si
vas a añadir muchos PDF, pon también tu correo en `KENTO_EMAIL`: Crossref atiende mejor a quien
se identifica.

**«Kento está cerrado».** Se cerró la terminal donde estaba. Vuelve a ejecutar `kento ui`.

**«La sesión de Google caducó».** En *Google Drive*, pulsa **Iniciar sesión otra vez**. Si te
pasa cada semana, [publica la aplicación](google-drive.md#crear-las-credenciales) en Google
Cloud.
