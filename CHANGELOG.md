# Cambios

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

En Mac con Apple Silicon (M1 o posterior) y Linux:

```sh
curl -fsSL https://raw.githubusercontent.com/tineo/kento/main/install.sh | sh
```

Necesita Poppler: `brew install poppler` en Mac o `sudo apt install poppler-utils` en Ubuntu y
Debian. En el [README](https://github.com/tineo/kento#usar) están los primeros pasos.

Si en un Mac descargas el paquete con el navegador en vez de con esa orden, macOS no dejará
abrirlo, porque no lleva una firma de Apple. Con la orden no pasa.
