# Respaldo en Google Drive

Kento sube la biblioteca a tu propio Drive, sin pasar por ningún servidor intermedio. Para
eso Google pide que la aplicación se identifique con unas credenciales, que se crean una
sola vez y gratis.

## Crear las credenciales

En la [consola de Google Cloud](https://console.cloud.google.com/), con la cuenta que
quieras:

1. **Crea un proyecto**, por ejemplo «Kento».
2. **Activa la API de Drive:** busca «Google Drive API» y pulsa *Enable*.
3. **Describe la aplicación** en *Google Auth platform*: un nombre, tu correo y, en
   *Audience*, *External*. Si tu cuenta es de una organización y te ofrece *Internal*, elige
   ese y salta el paso siguiente.
4. **Publícala:** en *Audience*, pulsa *Publish app*. No es que otros la vayan a ver: es que,
   mientras está en *Testing*, Google cierra la sesión cada siete días.
5. **Crea el cliente:** en *Clients*, *Create client*, de tipo *Desktop app*. Descarga el JSON
   en ese momento, porque después ya no se puede ver el secreto completo.

Guarda ese archivo donde no lo compartas. Si lo dejas en esta carpeta, llámalo
`credenciales.json`: git está avisado para no incluirlo en ningún commit.

## Probarlo

```sh
cargo run -p kento-drive-sync --example drive -- login credenciales.json
cargo run -p kento-drive-sync --example drive -- backup mi-biblioteca
cargo run -p kento-drive-sync --example drive -- restore otra-carpeta
```

`login` muestra una dirección: ábrela en el navegador del mismo equipo y acepta. Solo hace
falta la primera vez.

## Qué hace, y qué no

- **Solo ve lo suyo.** El permiso que pide (`drive.file`) da acceso a los archivos que crea
  Kento, no al resto de tu Drive.
- **No sube nada dos veces.** Reconoce los archivos por su contenido, no por su nombre.
  Puedes moverlos o cambiarles el nombre en Drive.
- **No cambia ni borra ningún PDF en Drive.** Si anotas uno allí, sube el original aparte. Si
  lo mandas a la papelera, lo vuelve a subir. Si quitas uno de la biblioteca, su copia se
  queda en Drive.
- **Guarda también la base**, con la metadata, las colecciones y las etiquetas. Cada equipo
  tiene su copia, así que dos no se pisan; pero tampoco se combinan: respalda, no sincroniza.
- **Se puede cortar en cualquier momento.** La siguiente vez sigue donde se quedó.

La sesión se guarda en `~/.config/kento/google.json`. Es una llave de lo que Kento tiene en
Drive: no la copies a la biblioteca. Para anularla, quita el acceso en
<https://myaccount.google.com/permissions>.

Lo subido queda ligado a esas credenciales. Con las de otro proyecto, Kento no lo vería y
empezaría de cero; por eso, en otro equipo hay que usar el mismo `credenciales.json`.
