// La ventana que abre el panel de Google Docs para llevarse las obras.
//
// La puede abrir cualquier web. Las obras van cifradas y solo las entiende un panel de esta
// biblioteca, pero su código lo ve todo el que puede abrir el documento. Por eso no salen hasta que
// lo pulsa quien está delante, y hasta entonces a quien la abrió no se le dice nada.

/**
 * Cuánto tiene que llevar delante la ventana, sin que se pulse nada, para que valga un clic. Son
 * milisegundos. Podría haberse abierto justo debajo del ratón, en mitad de un doble clic o de un juego.
 */
const PAUSE = 700;

const $ = (id) => document.getElementById(id);
const answers = $("answers");
// No tienen `id`: con «#id» en la dirección, quien abrió la ventana les llevaría el teclado.
const { all, confirmed } = answers.elements;

function explain(title, text) {
  $("title").textContent = title;
  $("text").textContent = text;
  $("question").hidden = true;
  $("explanation").hidden = false;
}

let waiting;

function pause() {
  answers.disabled = true;
  clearTimeout(waiting);
  waiting = setTimeout(() => { answers.disabled = false; }, PAUSE);
}

/** Da las obras a quien abrió la ventana. Da igual quién sea: cifradas, solo le sirven a su panel. */
function send({ sealed }) {
  if (!opener) return explain("El panel se ha cerrado", "Ábrelo otra vez en tu documento y pulsa «Traer de Kento».");
  opener.postMessage(sealed, "*");
  explain("Van de camino", "Esta ventana se cierra sola cuando llegan. Si no se cierra, abre otra vez el panel y vuelve a pulsar «Traer de Kento».");
}

function ask(works) {
  const [total, count] = [works.all.count, works.confirmed.count];
  if (total === 0) return explain("Todavía no tienes ninguna obra", "Añade primero algún PDF en Kento.");
  all.textContent = total === 1 ? "Llevar mi obra" : `Llevar mis ${total.toLocaleString("es")} obras`;
  all.onclick = () => send(works.all);
  confirmed.textContent = `Llevar solo las confirmadas (${count.toLocaleString("es")})`;
  confirmed.hidden = count === 0 || count === total;
  confirmed.onclick = () => send(works.confirmed);
  $("explanation").hidden = true;
  $("question").hidden = false;
  addEventListener("focus", pause);
  for (const press of ["pointerdown", "keydown"]) addEventListener(press, () => { if (answers.disabled) pause(); });
  pause();
}

async function start() {
  if (!opener) return explain("Esta ventana la abre el panel", "En tu documento de Google, abre el panel de Kento y pulsa «Traer de Kento».");
  const response = await fetch("/google-docs/works").catch(() => null);
  const works = await response?.json().catch(() => null);
  if (!works) return explain("Kento se ha cerrado", "Ejecuta «kento ui» en la terminal y vuelve a pulsar «Traer de Kento».");
  if (works.error) return explain("Kento no pudo leer tus obras", "Al abrir la biblioteca en Kento verás por qué.");
  ask(works);
}

start();
