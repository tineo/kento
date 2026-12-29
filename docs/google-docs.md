# Citar en Google Docs

Kento tiene un panel que se abre dentro de tu documento. Pones el cursor, eliges la obra y la cita
entra ahí, en APA 7 o APA 6. La bibliografía se hace con lo que hayas citado.

![El panel de Kento, a la derecha de un documento de ejemplo con dos citas y su bibliografía](panel.webp)

- [Poner el panel en un documento](#poner-el-panel-en-un-documento)
- [Poner al día el panel](#poner-al-día-el-panel)
- [Llevar tus obras al panel](#llevar-tus-obras-al-panel)
- [Citar](#citar)
- [La bibliografía](#la-bibliografía)
- [Corregir algo](#corregir-algo)
- [Lo que conviene saber](#lo-que-conviene-saber)
- [Si algo no va](#si-algo-no-va)

## Poner el panel en un documento

Se hace una vez por documento, desde el ordenador. Tiene que ser un documento de Google: si es un
archivo de Word, [conviértelo antes](#si-algo-no-va).

1. En Kento, abre **Google Docs** y pulsa **Copiar el código**.
2. En tu documento, abre **Extensiones → Apps Script**. Se abre una pestaña con un pequeño editor.
   Si quieres, cámbiale arriba el nombre, de *Proyecto sin título* a *Kento*: es el que verás
   cuando Google te pida permiso.
3. Borra lo que haya (pone `function myFunction`), pega el código y guárdalo con ⌘S o Ctrl+S.
4. Vuelve al documento y **recarga la página**. La pestaña del editor puede cerrarse sola. A los
   pocos segundos aparece el menú **Kento**, junto a *Ayuda*.
5. Elige **Kento → Abrir el panel**. La primera vez, Google te pide permiso:
   - Elige tu cuenta.
   - Si avisa de que no ha verificado la aplicación, es porque el código está en tu propio
     documento y no en su tienda. Pulsa **Configuración avanzada** y luego **Ir a…**.
   - Acepta. El permiso es para ver y cambiar **solo ese documento**, y para enseñar el panel. Si
     salen casillas, márcalas todas: con una sin marcar, no funciona.
   - Vuelve a elegir **Kento → Abrir el panel**.

Si haces una copia del documento, el panel va incluido: solo tendrás que dar permiso y traer tus
obras. Por eso puede venirte bien guardar un documento vacío con el panel puesto, y copiarlo cada
vez que empieces uno.

## Poner al día el panel

Cada documento guarda su propia copia del código, así que no cambia al actualizar Kento. Cuando en
los [cambios de una versión](../CHANGELOG.md) haya algo del panel que te interese:

1. En Kento, abre **Google Docs** y pulsa **Copiar el código**.
2. En tu documento, abre **Extensiones → Apps Script**, haz clic en el código y selecciónalo todo con
   ⌘A o Ctrl+A. Pega el nuevo encima y guárdalo.
3. Vuelve al documento y recarga la página.

Tus obras, tus citas y la bibliografía se quedan como estaban.

## Llevar tus obras al panel

Con Kento abierto en tu equipo, y el documento en Chrome o en Firefox:

1. En el panel, pulsa **Traer de Kento**. Se abre una ventana pequeña de Kento.
2. Elige en ella si van todas tus obras o solo las confirmadas. La ventana se cierra sola.

Quedan guardadas en el documento. Cuando añadas o corrijas alguna, pulsa **Traer obras**, abajo en el
panel, y repítelo.

Las que aún no confirmaste salen como *sin confirmar*. Conviene revisarlas antes de citarlas.

Si Kento está en otro equipo, o usas Safari, copia las obras y pégalas:

1. En Kento, abre **Google Docs** y pulsa **Copiar mis obras**.
2. Haz clic en el panel, en cualquier parte, y pégalas con ⌘V o Ctrl+V.

## Citar

1. Haz clic en el documento, donde quieras la cita.
2. Busca la obra en el panel, por título, autor o año.
3. Si hace falta, escribe la página: `45`, `45-47` o algo como `párr. 3`.
4. Elige cómo:
   - **(Quispe Tineo, 2021)**, al final de la frase;
   - **Quispe Tineo (2021)**, dentro de la frase.

El cursor queda detrás de la cita, y puedes seguir escribiendo sin tocar el ratón.

También se puede elegir con el teclado: escribe lo que buscas, Intro, la página si hace falta, e
Intro.

Para citar varias obras en el mismo paréntesis, ponlas una detrás de otra: salen juntas, como
«(Paz, 2019; Quispe Tineo, 2021)».

## La bibliografía

Pulsa **Actualizar bibliografía** cuando quieras verla y, siempre, al terminar. El panel recorre el
documento y:

- escribe las referencias de lo que está citado, en orden, y quita las que ya no lo están;
- repasa las citas: distingue con letras las del mismo autor y año (2020a, 2020b), alarga un «et al.»
  que valdría para dos obras y, en APA 6, nombra a todos los autores la primera vez.

**Dónde va.** Debajo del título que ya tengas para ella, como *Referencias*, *Bibliografía* o *VI.
Referencias bibliográficas*. Si no hay ninguno, al final del documento. Si la cortas y la pegas en
otro sitio, allí se queda. Un salto de página que pongas detrás, para los anexos, sigue detrás.

**Cómo se ve.** Como el texto de tu documento, con sangría francesa. Puedes cambiarle la letra o el
interlineado: las referencias nuevas salen igual que las que ya hay.

**De una edición a otra.** Al pulsar **APA 6** o **APA 7** se cambia todo el documento.

## Corregir algo

**Un dato de una obra**, como un apellido o el año: corrígelo en Kento, lleva otra vez tus obras al
panel y pulsa **Actualizar bibliografía**. Cambia en todas partes, y solo lo que haga falta: los
comentarios que te hayan hecho en una cita o en una referencia se quedan.

**El título en mayúsculas.** Kento lo escribe como lo tengas en la biblioteca. APA lo pide como en
una frase normal, así que conviene corregirlo allí.

**Una cita o una referencia concretas**, por ejemplo para escribir «(véase Paz, 2020)»: cámbiala en
el documento. Kento lo nota y ya no la toca, aunque la obra sigue contando como citada. Para que
vuelva a llevarla Kento, bórrala y cita de nuevo.

**Quitar una cita:** bórrala y pulsa **Actualizar bibliografía**.

## Lo que conviene saber

- Cada cita enlaza con su obra: su DOI, su repositorio o, si no tiene, una búsqueda en Google
  Académico. No se nota al leer. Kento reconoce sus citas por ese enlace, así que no lo quites.
- En un documento caben unas 1700 obras. Si tienes más, lleva solo las confirmadas.
- **Traer de Kento** pregunta antes de llevar nada. Si su ventana se abre sin que la hayas pedido,
  ciérrala.
- Van cifradas con una llave que está en tu biblioteca y en el código que pegaste en el documento, así
  que solo las entiende tu panel. Quien pueda abrir el documento, aunque sea solo para leerlo,
  [puede ver ese código](https://developers.google.com/apps-script/guides/bound): por eso la ventana
  pregunta.
- El panel funciona en el navegador del ordenador, no en la aplicación del móvil. Las citas ya puestas
  se ven en todas partes.
- Encuentra las citas del texto, las tablas y las notas al pie, pero no las de los encabezados ni
  los pies de página.
- En el modo **Sugerencias**, lo que escribe el panel entra directamente, no como sugerencia.
- Quien pueda editar el documento también puede usar el panel, con las obras que hayas traído. Tus
  PDF no salen de tu equipo: al panel solo van los datos para citar.
- Si algo no queda como querías, en **Archivo → Historial de versiones** puedes volver atrás.
- Para **Word**, en una obra pulsa **Citar** en Kento, y copia la cita o la referencia con su formato.

## Si algo no va

**No está Extensiones → Apps Script.** Será un archivo de Word, de los que acaban en `.docx`. Se
puede editar en Google Docs, pero
[ahí Google no admite Apps Script](https://support.google.com/drive/answer/9276408?hl=es). Elige
**Archivo → Guardar como archivo de Documentos de Google**, y sigue en el documento nuevo.

**No aparece el menú Kento.** Recarga la página y espera unos segundos. Si sigue sin salir, abre
**Extensiones → Apps Script** en ese mismo documento y comprueba que el código está pegado entero
y guardado.

**«Traer de Kento» no abre nada.** El navegador habrá bloqueado la ventana. Permite las ventanas
emergentes en esa página, o copia las obras y pégalas.

**La ventana de Kento no carga.** Kento está cerrado, u otro programa usa el puerto 5686. Ejecuta
`kento ui` y vuelve a pulsar **Traer de Kento**. Tiene que ser la versión 0.5.0 o posterior.

**Usas Safari.** Con él no lo hemos probado, y antes de macOS 26
[puede no encontrar la ventana](https://bugs.webkit.org/show_bug.cgi?id=160504). Abre el documento en
Chrome o en Firefox, o copia las obras y pégalas.

**«Kento tiene abierta otra biblioteca».** Cada panel trae las obras de la biblioteca de la que se
copió su código. Si tienes dos Kento abiertos, contesta el primero: ciérralos con Ctrl-C y abre solo
el de ese documento. Si el panel viene de una copia que te pasó otra persona, o empezaste una
biblioteca nueva, [pon el código de la tuya](#poner-al-día-el-panel).

**«Google no lo hizo».** Suele pasar con varias cuentas de Google abiertas en el mismo navegador: el
panel se confunde de cuenta. Abre el documento en una ventana privada y entra solo con la suya.

**Dejaste un permiso sin marcar.** Entra en
[las conexiones de tu cuenta](https://myaccount.google.com/connections), quita la de este proyecto
(se llama como el proyecto de Apps Script, por ejemplo *Proyecto sin título*) y abre otra vez el
panel.

**Google no deja dar permiso.** En una cuenta de la universidad puede que el administrador no permita
Apps Script. Prueba con una cuenta personal.

**«Eso no son tus obras».** Lo que se pegó no es lo que copia Kento. Pulsa otra vez **Copiar mis
obras** y pega sin copiar nada en medio.

**La bibliografía salió donde no era.** Córtala entera, pégala en su sitio y sigue: se queda allí.

**Tarda.** En un documento muy largo, actualizar puede llevar varios segundos: entre cinco y diez con
150 citas en 970 párrafos. Citar es más rápido, uno o dos segundos, porque solo toca ese párrafo.
