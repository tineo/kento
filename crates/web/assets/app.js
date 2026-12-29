// Las pantallas de Kento. Sin bibliotecas ni nada que compilar.
//
// Los títulos y los resúmenes vienen de internet y de los PDF, así que nunca se tratan como
// HTML: todo se crea con `h`, que los pone como texto.

const $ = (id) => document.getElementById(id);

/** Crea un elemento. Los hijos que falten (`null`, `false`) se saltan. */
function h(tag, props, ...children) {
  const node = document.createElement(tag);
  for (const [name, value] of Object.entries(props ?? {})) {
    if (value === undefined || value === null || value === false) continue;
    if (name.startsWith("on")) node.addEventListener(name.slice(2), value);
    else if (name in node) node[name] = value;
    else node.setAttribute(name, value === true ? "" : value);
  }
  node.append(...children.flat().filter((child) => child !== null && child !== undefined && child !== false));
  return node;
}

const plural = (count, one, many) => `${count.toLocaleString("es")} ${count === 1 ? one : many}`;

// Hablar con el servidor -----------------------------------------------------------------

async function api(path, options) {
  let response;
  try {
    response = await fetch(`api/${path}`, options);
  } catch {
    throw new Error("Kento está cerrado. Vuelve a ejecutar «kento ui» en la terminal.");
  }
  if (response.status === 403) throw new Error("Kento se volvió a abrir. Usa la pestaña nueva.");
  if (response.status === 202 || response.status === 204) return null;
  const answer = await response.json().catch(() => ({ error: "Kento no contestó como se esperaba" }));
  if (!response.ok) throw new Error(sentence(answer.error));
  return answer;
}

const post = (path, body) => api(path, { method: "POST", body });
const send = (method, path, value) =>
  api(path, { method, headers: { "Content-Type": "application/json" }, body: JSON.stringify(value) });
const put = (path, value) => send("PUT", path, value);

/** Con mayúscula inicial, salvo lo que ya lleva las suyas, como «arXiv». */
const sentence = (text = "") => (/^\p{Ll}+\p{Lu}/u.test(text) ? text : text.charAt(0).toUpperCase() + text.slice(1));

// Avisos y preguntas ---------------------------------------------------------------------

function notify(text, stays = false) {
  const notice = h("div", null, h("span", null, text), h("button", { type: "button", onclick: () => notice.remove() }, "Cerrar"));
  $("notices").append(notice);
  if (!stays) setTimeout(() => notice.remove(), 5000);
}

/** Hace algo y, si falla, lo cuenta. */
async function attempt(action) {
  try {
    return await action();
  } catch (error) {
    notify(error.message, true);
    return undefined;
  }
}

/** Abre un cuadro con varias respuestas, y devuelve la elegida o un texto vacío. */
function choose(title, content, answers, none = "Cancelar") {
  const dialog = $("ask");
  dialog.replaceChildren(
    h("h2", { id: "ask-title" }, title),
    content,
    h("form", { method: "dialog" }, h("div", null,
      h("button", { value: "" }, none),
      answers.map(([value, label]) => h("button", { value, className: "primary" }, label)))),
  );
  dialog.returnValue = "";
  dialog.showModal();
  return new Promise((resolve) => {
    dialog.addEventListener("close", () => resolve(dialog.returnValue), { once: true });
  });
}

/** Pregunta antes de algo que no se puede deshacer. */
const ask = (title, text, yes) => choose(title, h("p", null, text), [["yes", yes]]);

// Lo que se sabe en cada momento ---------------------------------------------------------

const state = {
  /** Lo que no cambia: la versión, la carpeta y los tipos de obra. */
  info: null,
  works: [],
  filter: "all",
  /** La obra abierta, o nada. */
  open: null,
  /** El dato que se está corrigiendo. */
  editing: null,
  /** El estilo con que se citó la última vez. */
  style: "apa7",
  drive: null,
};

const FILTERS = [
  ["all", "Todas", () => true],
  ["draft", "Por confirmar", (work) => !work.confirmed],
  ["confirmed", "Confirmadas", (work) => work.confirmed],
];

/** El título o, si no tiene, el nombre de su PDF. */
const titleOf = (work) => work.title ?? (work.file_name ? `${work.file_name} (sin título)` : "Sin título");

/** De quién es y de cuándo. */
function byline(work) {
  const [first, second] = work.authors;
  let who = "Sin autor";
  if (work.author_count === 1) who = first;
  else if (work.author_count === 2) who = `${first} y ${second}`;
  else if (work.author_count > 2) who = `${first} y ${work.author_count - 1} más`;
  return [who, work.year].filter(Boolean).join(" · ");
}

// La lista -------------------------------------------------------------------------------

async function loadWorks() {
  const query = $("search").value.trim();
  const works = await attempt(() => api(`works?q=${encodeURIComponent(query)}`));
  // Mientras llegaba pudo escribirse otra búsqueda: manda la última.
  if (works && query === $("search").value.trim()) {
    state.works = works;
    renderList();
  }
}

/** Las obras que deja ver el filtro. */
const shownWorks = () => state.works.filter(FILTERS.find(([name]) => name === state.filter)[2]);

function renderList() {
  $("filters").replaceChildren(
    ...FILTERS.map(([name, label, accepts]) =>
      h("button", { type: "button", "aria-pressed": String(state.filter === name), onclick: () => { state.filter = name; renderList(); } },
        `${label} ${state.works.filter(accepts).length.toLocaleString("es")}`)),
  );
  const shown = shownWorks();
  const nothing = $("search").value.trim() ? "Nada con esas palabras." : "Aquí no hay ninguna obra.";
  const focused = document.activeElement?.closest("#works a")?.getAttribute("href");
  $("works").replaceChildren(...(shown.length ? shown.map(renderRow) : [h("li", { className: "nothing" }, nothing)]));
  $("list-foot").hidden = shown.length === 0;
  $("list-foot").replaceChildren(
    h("button", { type: "button", className: "quiet", onclick: exportShown }, `Exportar ${plural(shown.length, "referencia", "referencias")}`));
  markOpen();
  if (focused) $("works").querySelector(`a[href="${focused}"]`)?.focus();
}

/** Señala en la lista la obra abierta, sin rehacerla. */
function markOpen() {
  $("works").querySelector("[aria-current]")?.removeAttribute("aria-current");
  $("works").querySelector(`a[href="#/obra/${state.open?.id}"]`)?.setAttribute("aria-current", "true");
}

function renderRow(work) {
  const mark = work.confirmed
    ? h("span", { className: "mark confirmed" }, "✓", h("span", { className: "visually-hidden" }, " confirmada"))
    : h("span", { className: "mark draft" }, "●", h("span", { className: "visually-hidden" }, " por confirmar"));
  const snippet = work.snippet?.map(({ text, matched }) => (matched ? h("mark", null, text) : text));
  return h("li", null,
    h("a", { href: `#/obra/${work.id}` },
      h("span", { className: "title" }, titleOf(work)), mark,
      h("span", { className: "byline" }, `${byline(work)} · ${work.kind}`),
      snippet && h("span", { className: "snippet" }, snippet)));
}

// Una obra -------------------------------------------------------------------------------

async function openWork(id) {
  const work = await attempt(() => api(`works/${id}`));
  if (!work) {
    location.hash = "#/";
    return;
  }
  show(work);
  $("detail").scrollTop = 0;
  $("works").querySelector("[aria-current]")?.scrollIntoView({ block: "nearest" });
}

/** Enseña una obra recién leída o recién cambiada. */
function show(work) {
  const samePdf = state.open && pdfOf(state.open)?.id === pdfOf(work)?.id;
  state.open = work;
  const listed = state.works.find(({ id }) => id === work.id);
  if (listed && JSON.stringify(summaryOf(listed)) !== JSON.stringify(summaryOf(work))) {
    Object.assign(listed, summaryOf(work));
    renderList();
  } else {
    markOpen();
  }
  renderDetail();
  if (!samePdf) renderPdf();
}

const summaryOf = ({ kind, confirmed, title, file_name, year, authors, author_count }) => ({ kind, confirmed, title, file_name, year, authors, author_count });
const pdfOf = (work) => work.files.find((file) => file.here);

function renderPdf() {
  const file = state.open && pdfOf(state.open);
  $("library").classList.toggle("with-pdf", Boolean(file));
  $("pdf").hidden = !file;
  $("pdf").replaceChildren(...(file ? [h("iframe", { src: `files/${file.id}#navpanes=0&view=FitH`, title: `PDF: ${file.name}` })] : []));
}

function renderDetail() {
  const work = state.open;
  $("library").classList.toggle("reading", Boolean(work));
  document.title = work ? `${titleOf(work)} · Kento` : "Kento";
  if (!work) {
    $("detail").replaceChildren(renderWelcome());
    return;
  }
  // A la vista, lo que tiene algo o hace falta para citarla; lo demás, plegado.
  const matters = (field) => field.value !== null || field.alternatives.length > 0 || field.missing || field.name === state.editing;
  const pdf = pdfOf(work);
  $("detail").replaceChildren(
    h("article", { className: "work" },
      h("a", { className: "button back", href: "#/" }, "← Biblioteca"),
      h("p", { className: "eyebrow" }, `${sentence(work.kind)} · `,
        work.confirmed ? h("span", { className: "confirmed" }, "✓ Confirmada") : h("span", { className: "draft" }, "● Por confirmar")),
      h("h1", null, titleOf(work)),
      h("p", { className: "who" }, byline(work)),
      h("div", { className: "actions" },
        work.confirmed
          ? h("button", { type: "button", onclick: () => change("reopen", "Vuelve a estar por confirmar") }, "Dejar sin confirmar")
          : h("button", { type: "button", className: "primary", onclick: () => change("confirm", "Obra confirmada") }, "Confirmar"),
        h("button", { type: "button", onclick: () => cite(work) }, "Citar"),
        h("button", { type: "button", onclick: (event) => refresh(event.currentTarget) }, "Volver a preguntar"),
        pdf && h("a", { className: "button open-pdf", href: `files/${pdf.id}`, target: "_blank" }, "Abrir el PDF")),
      renderMatches(work),
      work.fields.filter(matters).map(renderField),
      renderMore(work.fields.filter((field) => !matters(field))),
      renderFiles(work),
      h("button", { type: "button", className: "quiet danger", onclick: () => removeWork(work) }, "Borrar esta obra")));
}

function renderWelcome() {
  const first = state.works.length === 0 && !$("search").value.trim();
  return h("div", { className: "welcome" },
    first
      ? h("div", { className: "first-time" },
          h("h1", null, "Empieza por tus PDF"),
          h("p", null, "Arrastra aquí artículos o tesis. Kento los copia a su carpeta y averigua el título, los autores y lo que haga falta para citarlos."),
          h("label", { className: "button primary", htmlFor: "pick" }, "Elegir PDF"))
      : h("div", null,
          h("h1", null, "Elige una obra"),
          h("p", null, "Verás de dónde salió cada dato, con el PDF al lado para comprobarlo.")));
}

async function change(action, done) {
  const work = await attempt(() => post(`works/${state.open.id}/${action}`));
  if (work) {
    show(work);
    notify(done);
  }
}

async function refresh(button) {
  const { id } = state.open;
  button.disabled = true;
  button.textContent = "Preguntando…";
  const answer = await attempt(() => post(`works/${id}/refresh`));
  if (answer) {
    notify(answer.warnings.length ? answer.warnings.map(sentence).join(". ") : "Metadata al día", answer.warnings.length > 0);
  }
  // Mientras tanto se pudo abrir otra.
  if (state.open?.id === id) await openWork(id);
}

function renderMatches(work) {
  if (!work.matches.length) return null;
  return h("section", { className: "callout" },
    h("h2", null, "Puede que ya la tengas"),
    h("ul", null, work.matches.map(({ work: other, reasons }) =>
      h("li", null, h("a", { href: `#/obra/${other.id}` }, titleOf(other)), h("span", { className: "hint" }, reasons.join(", "))))),
    h("a", { className: "button", href: "#/copias" }, "Comparar"));
}

// Los nombres que llegaron enteros: «Ashish Vaswani» no dice cuál es el apellido.
function renderUnsplit(field) {
  const people = new Set((field.value ?? "").split("; "));
  // Los servicios dan primero el nombre. En un PDF, «Tiensuu Tuomas» puede ir al revés.
  const onlyFromPdf = field.sources.length > 0 && field.sources.every((source) => source === "pdf");
  const names = state.open.unsplit_names.filter(({ name }) => people.has(name)).map(({ name, options }) => {
    const [only, ...rest] = options;
    return { name, options: onlyFromPdf && !rest.length ? [only, only.split(", ").reverse().join(", ")] : options };
  });
  const obvious = names.filter(({ options }) => options.length === 1);
  const doubtful = names.filter(({ options }) => options.length > 1);
  if (!names.length) return null;
  const split = (chosen) => {
    const value = field.value.split("; ").map((person) => chosen.get(person) ?? person).join("; ");
    return saveField(field.name, { value });
  };
  const [example] = obvious;
  return h("div", { className: "splitter" },
    example && h("p", null, `${plural(obvious.length, "nombre llegó", "nombres llegaron")} sin separar el apellido. `,
      h("button", { type: "button", className: "quiet", onclick: () => split(new Map(obvious.map(({ name, options }) => [name, options[0]]))) },
        obvious.length === 1 ? `Escribir «${example.options[0]}»` : `Separar los ${obvious.length}, como «${example.options[0]}»`)),
    doubtful.slice(0, PEOPLE_SHOWN).map(({ name, options }) =>
      h("p", null, `¿Cuál es el apellido de ${name}? `, options.slice(0, 4).map((option) =>
        h("button", { type: "button", className: "quiet", onclick: () => split(new Map([[name, option]])) }, option.split(", ")[0])))));
}

// Un dato --------------------------------------------------------------------------------

const LONG = new Set(["abstract"]);
const PEOPLE = new Set(["authors", "advisors"]);
/** Cuántas personas se enseñan de una lista. Hay artículos con miles de autores. */
const PEOPLE_SHOWN = 12;

const LINKS = {
  doi: (value) => `https://doi.org/${value}`,
  arxiv_id: (value) => `https://arxiv.org/abs/${value}`,
  handle: (value) => `https://hdl.handle.net/${value}`,
  repository_url: (value) => (/^https?:\/\//.test(value) ? value : null),
};

/** El valor de un dato como se lee. */
function readable(field, value) {
  if (field.name === "item_type") return state.info.kinds.find((kind) => kind.name === value)?.label ?? value;
  if (PEOPLE.has(field.name)) {
    const people = value.split("; ");
    const rest = people.length - PEOPLE_SHOWN;
    return people.slice(0, PEOPLE_SHOWN).join("; ") + (rest > 0 ? `… y ${rest.toLocaleString("es")} más` : "");
  }
  const link = LINKS[field.name]?.(value);
  return link ? h("a", { href: link, target: "_blank", rel: "noreferrer" }, value) : value;
}

const SOURCES = { crossref: "Crossref", openalex: "OpenAlex", arxiv: "arXiv", pdf: "PDF", "by-hand": "a mano" };

function renderSources(sources) {
  const inks = sources.length ? sources : ["by-hand"];
  return h("span", { className: "sources" }, inks.map((ink) => h("i", { className: ink })), h("span", null, inks.map((ink) => SOURCES[ink]).join(", ")));
}

function renderField(field) {
  const long = LONG.has(field.name);
  if (state.editing === field.name) {
    return h("div", { className: "field" }, h("h2", null, sentence(field.label)), renderForm(field));
  }
  return h("div", { className: long ? "field long" : "field" },
    h("h2", null, sentence(field.label)),
    h("div", { className: "content" },
      field.value === null
        ? h("span", { className: field.missing ? "empty" : "empty optional" }, field.missing ? "Falta para citarla" : "Vacío")
        : [h("span", { className: "value" }, readable(field, field.value)), renderSources(field.sources)],
      field.alternatives.length > 0 && h("ul", { className: "others" }, field.alternatives.map((other) =>
        h("li", null,
          h("span", { className: long && "long" }, readable(field, other.value)), renderSources(other.sources), " ",
          h("button", { type: "button", className: "quiet", onclick: () => saveField(field.name, { source: other.sources[0] }) }, "Usar este")))),
      PEOPLE.has(field.name) && renderUnsplit(field)),
    h("button", { type: "button", className: "quiet", id: `edit-${field.name}`, "aria-label": `Corregir ${field.label}`, onclick: () => edit(field.name) },
      field.value === null ? "Añadir" : "Corregir"));
}

function renderMore(fields) {
  if (!fields.length) return null;
  return h("details", { className: "more" }, h("summary", null, `Añadir otros datos (${fields.length})`), fields.map(renderField));
}

function edit(name) {
  state.editing = name;
  renderDetail();
  $("editor")?.focus();
}

function stopEditing(name) {
  state.editing = null;
  renderDetail();
  $(`edit-${name}`)?.focus();
}

function renderForm(field) {
  const { name } = field;
  const value = field.value ?? "";
  let input;
  let hint = null;
  if (name === "item_type") {
    input = h("select", { id: "editor" }, state.info.kinds.map((kind) => h("option", { value: kind.name, selected: kind.name === value }, sentence(kind.label))));
  } else if (PEOPLE.has(name)) {
    input = h("textarea", { id: "editor", value: value.replaceAll("; ", "\n") });
    hint = "Una persona por línea, con el apellido delante: «Quispe Mamani, José». Una institución va tal cual.";
  } else if (LONG.has(name) || name === "title") {
    input = h("textarea", { id: "editor", value, rows: name === "title" ? 3 : 12 });
  } else {
    input = h("input", { id: "editor", value, autocomplete: "off" });
    if (name === "date") hint = "Como 2021, 2021-05 o 30/05/2021.";
  }
  input.setAttribute("aria-label", sentence(field.label));
  const wrong = h("p", { className: "wrong", role: "alert" });
  const save = async (event) => {
    event.preventDefault();
    try {
      show(await put(`works/${state.open.id}/fields/${name}`, { value: input.value }));
      stopEditing(name);
    } catch (error) {
      wrong.textContent = error.message;
      input.focus();
    }
  };
  const keys = (event) => {
    if (event.key === "Escape") stopEditing(name);
    else if (event.key === "Enter" && (event.ctrlKey || event.metaKey)) save(event);
  };
  return h("form", { onsubmit: save, onkeydown: keys }, input, hint && h("p", { className: "hint" }, hint), wrong,
    h("div", null, h("button", { className: "primary" }, "Guardar"), h("button", { type: "button", onclick: () => stopEditing(name) }, "Cancelar")));
}

async function saveField(name, value) {
  const work = await attempt(() => put(`works/${state.open.id}/fields/${name}`, value));
  if (work) show(work);
  return Boolean(work);
}

function renderFiles(work) {
  return h("section", { className: "files" }, h("h2", null, "PDF"),
    h("ul", null, work.files.map((file) => {
      const backup = file.problem ? `sin respaldar: ${file.problem}` : file.backed_up ? "respaldado en Drive" : "sin respaldar";
      return h("li", null,
        file.here ? h("a", { href: `files/${file.id}`, target: "_blank" }, file.name) : file.name,
        h("span", { className: "hint" }, `${(file.size / 1e6).toLocaleString("es", { maximumFractionDigits: 1 })} MB · ${file.here ? backup : "no está en este equipo"}`));
    })));
}

async function removeWork(work) {
  const pdfs = work.files.map(({ name }) => name).join(", ");
  const text = `«${titleOf(work)}» desaparece de la biblioteca, con sus datos${pdfs && ` y su PDF (${pdfs})`}. El archivo que añadiste no se toca y, si estaba en Google Drive, allí se queda. No se puede deshacer.`;
  if (!(await ask("¿Borrar esta obra?", text, "Borrar"))) return;
  const done = await attempt(async () => { await api(`works/${work.id}`, { method: "DELETE" }); return true; });
  if (done) {
    notify("Obra borrada");
    location.hash = "#/";
    loadCopies();
  }
}

// Citar ----------------------------------------------------------------------------------

const references = (works, format) => attempt(() => send("POST", "export", { works, format }));

/**
 * Copia un texto y, si lo lleva, el mismo con su formato. Hay que llamarla en el propio clic, sin
 * esperar antes a nada: después, Safari ya no deja.
 */
async function copy(text, html) {
  const fill = (event) => {
    event.preventDefault();
    event.clipboardData.setData("text/plain", text);
    if (html) event.clipboardData.setData("text/html", html);
  };
  // Safari solo copia si hay algo seleccionado, y dentro del cuadro que esté abierto.
  const decoy = h("span", { className: "visually-hidden" }, "·");
  (document.querySelector("dialog[open]") ?? document.body).append(decoy);
  getSelection().selectAllChildren(decoy);
  document.addEventListener("copy", fill);
  const done = document.execCommand("copy");
  document.removeEventListener("copy", fill);
  decoy.remove();
  if (!done) await navigator.clipboard.writeText(text);
}

/** Un botón que copia, y lo dice en su sitio. */
function copyButton(label, content, primary = false) {
  return h("button", { type: "button", className: primary && "primary", onclick: async ({ currentTarget: button }) => {
    try {
      await copy(...content());
      button.textContent = "Copiado";
    } catch {
      button.textContent = "No se pudo copiar";
    }
    setTimeout(() => { button.textContent = label; }, 2000);
  } }, label);
}

const STYLES = [["apa7", "APA 7"], ["apa6", "APA 6"], ["latex", "LaTeX"]];

/** «p. 45» o «pp. 45-47». Si no es un número, como «cap. 2», va tal cual. */
function pages(text) {
  if (!text) return "";
  if (/^([\d.]+|[ivxlcdm]+)$/i.test(text)) return `, p. ${text}`;
  return /^[\d.\s,y–-]+$/.test(text) ? `, pp. ${text}` : `, ${text}`;
}

/** Enseña cómo se cita una obra, para copiarlo. */
async function cite(work) {
  const answers = await Promise.all([references([work.id], "apa"), references([work.id], "bibtex")]);
  if (!answers.every(Boolean)) return;
  const [apa, bibtex] = answers;
  const [cited] = JSON.parse(apa.text).works;
  const page = h("input", { placeholder: "opcional", autocomplete: "off", oninput: () => render() });
  const shown = h("div", null);
  const row = (content, hint, copied, primary) => h("div", { className: "way" },
    h("p", null, content, h("span", { className: "hint" }, hint)), copyButton("Copiar", copied, primary));

  const render = () => {
    if (state.style === "latex") {
      shown.replaceChildren(h("pre", { tabIndex: 0 }, bibtex.text.trim()), copyButton("Copiar", () => [bibtex.text], true));
      return;
    }
    // La sexta edición nombra a todos la primera vez.
    const names = (state.style === "apa6" && cited.first) || cited.names[0];
    const when = cited.year + pages(page.value.trim());
    const pieces = cited[state.style].map(([text, look]) => (look.includes("i") ? h("i", null, text) : text));
    const reference = h("span", { className: "reference" }, pieces);
    shown.replaceChildren(
      row(`(${names}, ${when})`, "Al final de la frase", () => [`(${names}, ${when})`], true),
      row(`${names} (${when})`, "Dentro de la frase", () => [`${names} (${when})`]),
      row(reference, "En la bibliografía", () => {
        const paragraph = h("p", null, pieces.map((piece) => piece.cloneNode?.(true) ?? piece));
        paragraph.style.marginLeft = "36pt";
        paragraph.style.textIndent = "-36pt";
        return [reference.textContent, paragraph.outerHTML];
      }));
  };
  const pageField = h("label", { className: "page-field" }, "Página", page);
  const pick = (style) => {
    state.style = style;
    pageField.hidden = style === "latex";
    render();
  };
  const styles = h("fieldset", { className: "segments" }, h("legend", { className: "visually-hidden" }, "Estilo"),
    STYLES.map(([value, label]) => h("label", null,
      h("input", { type: "radio", name: "style", value, checked: value === state.style, onchange: () => pick(value) }), label)));
  pick(state.style);
  await choose("Citar", h("div", { className: "citing" },
    h("div", { className: "ways" }, styles, pageField),
    apa.incomplete.length > 0 && h("p", { className: "wrong" }, "Le falta algún dato para citarla bien."),
    shown,
    h("p", { className: "hint" }, "¿Escribes en Google Docs? ", h("a", { href: "#/google-docs", onclick: () => $("ask").close() }, "Cita sin salir del documento"))),
  [], "Cerrar");
}

const FORMATS = {
  bibtex: { file: "kento.bib", type: "application/x-bibtex" },
  csl: { file: "kento.json", type: "application/json" },
};

/** Guarda en un archivo las referencias de las obras que se ven en la lista. */
async function exportShown() {
  const works = shownWorks().map(({ id }) => id);
  const format = await choose(`Exportar ${plural(works.length, "referencia", "referencias")}`,
    h("p", null, "BibTeX es para LaTeX, y también lo leen Zotero y Mendeley. CSL-JSON es para Pandoc."),
    [["bibtex", "BibTeX"], ["csl", "CSL-JSON"]]);
  const answer = format && (await references(works, format));
  if (!answer) return;
  const { file, type } = FORMATS[format];
  const link = h("a", { href: URL.createObjectURL(new Blob([answer.text], { type })), download: file });
  link.click();
  setTimeout(() => URL.revokeObjectURL(link.href), 60_000);
  const [lacking, unsplit] = [answer.incomplete.length, answer.unsplit.length];
  notify([
    `Referencias guardadas en ${file}.`,
    lacking && `A ${plural(lacking, "obra le falta", "obras les falta")} algún dato para citarla${lacking === 1 ? "" : "s"}.`,
    unsplit && `En ${plural(unsplit, "obra", "obras")} hay nombres sin separar del apellido.`,
  ].filter(Boolean).join(" "), lacking + unsplit > 0);
}

// Posibles copias ------------------------------------------------------------------------

async function loadCopies() {
  const pairs = (await attempt(() => api("duplicates"))) ?? [];
  $("copies-count").textContent = pairs.length;
  $("copies-count").hidden = pairs.length === 0;
  return pairs;
}

async function openCopies() {
  const pairs = await loadCopies();
  const cards = pairs.map(() => h("article", { className: "card pair" }));
  $("copies").replaceChildren(
    h("h1", null, "Posibles copias"),
    h("p", { className: "lead" }, pairs.length
      ? "Suelen ser un preprint y su versión publicada, o dos versiones del mismo artículo. Tú decides qué hacer con cada pareja."
      : "No hay obras que parezcan la misma."),
    ...cards);
  // De una en una: con muchas parejas, las primeras no esperan a las demás.
  for (const [i, pair] of pairs.entries()) {
    const both = await attempt(() => Promise.all([api(`works/${pair.first.id}`), api(`works/${pair.second.id}`)]));
    if (both) renderPair(cards[i], pair.reasons, both);
  }
}

function renderPair(card, reasons, [first, second]) {
  const rows = first.fields
    .map((field, i) => [field, second.fields[i]])
    .filter(([a, b]) => a.value !== null || b.value !== null);
  const differ = rows.filter(([a, b]) => a.value !== b.value && a.name !== "title");
  const same = rows.length - differ.length - (first.title === second.title ? 0 : 1);
  const cell = (field) => h("td", null, field.value === null
    ? h("span", { className: "none" }, "Vacío")
    : h("div", { className: LONG.has(field.name) && "long" }, readable(field, field.value)));
  const heading = (work) => h("th", { scope: "col" }, h("a", { href: `#/obra/${work.id}` }, titleOf(work)),
    h("p", { className: "hint" }, `${work.confirmed ? "Confirmada" : "Por confirmar"} · ${work.files.map((file) => file.name).join(", ") || "sin PDF"}`));
  const keep = (kept, other, label) => h("button", { type: "button", onclick: () => merge(kept, other) }, label);
  card.replaceChildren(
    h("header", null, sentence(reasons.join(", "))),
    h("table", { className: "compare" },
      h("colgroup", null, h("col"), h("col"), h("col")),
      h("thead", null, h("tr", null, h("td"), heading(first), heading(second))),
      h("tbody", null, differ.map(([a, b]) => h("tr", null, h("th", { scope: "row" }, sentence(a.label)), cell(a), cell(b))))),
    h("footer", null,
      h("p", { className: "hint" }, plural(same, "dato igual", "datos iguales")),
      keep(first, second, "Unir en la primera"),
      keep(second, first, "Unir en la segunda"),
      h("button", { type: "button", onclick: () => setApart(first, second) }, "Son obras distintas")));
}

async function merge(kept, other) {
  const text = `Queda «${titleOf(kept)}», con sus datos y los PDF de las dos. La otra desaparece, y solo rellena lo que falte. No se puede deshacer.`;
  if (!(await ask("¿Unir estas dos obras?", text, "Unir"))) return;
  if (await attempt(() => post(`works/${kept.id}/merge/${other.id}`))) {
    notify("Obras unidas");
    await Promise.all([openCopies(), loadWorks()]);
  }
}

async function setApart(first, second) {
  const done = await attempt(async () => { await post(`works/${first.id}/distinct/${second.id}`); return true; });
  if (done) {
    notify("No se volverá a avisar de esa pareja");
    await openCopies();
  }
}

// Google Docs ----------------------------------------------------------------------------

/** Cómo poner el panel en un documento, y las obras que se llevan a él. */
async function openDocs() {
  const panel = await attempt(() => api("google-docs"));
  if (!panel) return;
  const all = JSON.parse(panel.works);
  const confirmed = { ...all, works: all.works.filter(({ draft }) => !draft) };
  const [total, ready] = [all.works.length, confirmed.works.length];
  const step = (title, hint, ...content) => h("section", { className: "card step" },
    h("header", null, h("h2", null, title), h("span", { className: "hint" }, hint)), content);
  $("docs").replaceChildren(
    h("h1", null, "Google Docs"),
    h("p", { className: "lead" }, "Cita en APA sin salir de tu documento. Pones el cursor, eliges la obra en el panel de Kento, y la bibliografía se hace con lo que vas citando."),
    step("Pon el panel en tu documento", "Una vez por documento",
      h("ol", null,
        h("li", null, copyButton("Copiar el código", () => [panel.code], true)),
        h("li", null, "En tu documento, abre ", h("b", null, "Extensiones → Apps Script"), ". Borra lo que salga, pega el código y guarda con ⌘S o Ctrl+S. En un archivo de Word no se puede: guárdalo antes como documento de Google."),
        h("li", null, "Vuelve al documento y recarga la página. Junto a «Ayuda» aparece el menú ", h("b", null, "Kento"), ": elige ", h("b", null, "Abrir el panel"), ". La primera vez, Google te pide permiso, y es solo para ese documento.")),
      h("p", { className: "hint" }, "Si ya tenía el panel, haz lo mismo para ponerlo al día. Tus obras y tus citas se quedan.")),
    step("Lleva tus obras al panel", "Cada vez que añadas o corrijas alguna",
      total > 0 && h("p", null, "En el panel, pulsa ", h("b", null, "Traer de Kento"), " y acepta en la ventana que se abre. Si no puede ser, cópialas:"),
      total === 0
        ? h("p", null, "Todavía no tienes ninguna. Añade primero algún PDF.")
        : h("ol", null,
            h("li", null, copyButton(total === 1 ? "Copiar mi obra" : `Copiar mis ${total.toLocaleString("es")} obras`, () => [panel.works], true),
              ready > 0 && ready < total && copyButton(`Copiar solo las confirmadas (${ready.toLocaleString("es")})`, () => [JSON.stringify(confirmed)])),
            h("li", null, "Haz clic en el panel y pégalas con ⌘V o Ctrl+V."))),
    h("p", { className: "hint" }, "¿Algo no sale? ",
      h("a", { href: "https://github.com/tineo/kento/blob/main/docs/google-docs.md", target: "_blank", rel: "noreferrer" }, "Paso a paso y problemas frecuentes")));
}

// Google Drive ---------------------------------------------------------------------------

let driveTimer;

async function loadDrive() {
  clearTimeout(driveTimer);
  const drive = await attempt(() => api("drive"));
  if (!drive || !location.hash.startsWith("#/drive")) return;
  // Mientras algo avanza se vuelve a preguntar, sin rehacer la pantalla si no cambió nada.
  if (JSON.stringify(drive) !== JSON.stringify(state.drive)) {
    state.drive = drive;
    renderDrive();
  }
  if (["waiting", "working"].includes(drive.activity.state)) driveTimer = setTimeout(loadDrive, 700);
}

function renderDrive() {
  const { signed_in: signedIn, files, pending, not_here: notHere, activity } = state.drive;
  const busy = activity.state === "waiting" || activity.state === "working";
  const figure = (value, label) => h("div", null, h("dt", null, label), h("dd", null, value.toLocaleString("es")));
  $("drive").replaceChildren(
    h("h1", null, "Google Drive"),
    h("p", { className: "lead" }, "Una copia de tu biblioteca en tu propio Drive. Kento solo ve lo que él mismo sube, y nunca cambia ni borra un PDF allí."),
    h("section", { className: "card panel" },
      signedIn
        ? [
            h("dl", { className: "figures" }, figure(files, "PDF en la biblioteca"), figure(pending, "sin respaldar"), notHere > 0 && figure(notHere, "no están en este equipo")),
            renderActivity(activity),
            h("div", { className: "actions" },
              h("button", { type: "button", className: "primary", disabled: busy, onclick: () => tellDrive("backup") }, "Respaldar ahora"),
              notHere > 0 && h("button", { type: "button", disabled: busy, onclick: () => tellDrive("download") }, "Bajar los que faltan"),
              h("button", { type: "button", className: "quiet", disabled: busy, onclick: () => signIn() }, "Iniciar sesión otra vez")),
          ]
        : [
            h("p", null, "Para empezar hace falta el archivo de credenciales que se crea, gratis, en Google Cloud. ",
              h("a", { href: "https://github.com/tineo/kento/blob/main/docs/google-drive.md", target: "_blank", rel: "noreferrer" }, "Cómo conseguirlo")),
            renderActivity(activity),
            h("label", { className: "button primary", htmlFor: "credentials" }, "Elegir credenciales.json"),
            h("input", { type: "file", id: "credentials", className: "hidden-input", accept: "application/json,.json", onchange: ({ currentTarget }) => currentTarget.files.length && signIn(currentTarget.files[0]) }),
          ]));
}

function renderActivity(activity) {
  switch (activity.state) {
    case "waiting":
      return h("p", null, "Falta que des permiso en la página de Google. ",
        h("a", { href: activity.url, target: "_blank", rel: "noreferrer" }, "Abrirla"), " ",
        h("button", { type: "button", className: "quiet", onclick: () => tellDrive("login", "DELETE") }, "Cancelar"));
    case "working":
      return activity.total
        ? [h("p", { className: "hint" }, `${activity.number} de ${activity.total}: ${activity.name}`), h("progress", { max: 100, value: activity.percent, "aria-label": activity.name })]
        : h("p", { className: "hint" }, "Mirando qué falta…");
    case "done":
      return h("p", null, `✓ ${activity.message}.`);
    case "failed":
      return h("p", { className: "wrong", role: "alert" }, `${sentence(activity.message)}.`);
    default:
      return null;
  }
}

async function tellDrive(action, method = "POST") {
  await attempt(() => api(`drive/${action}`, { method }));
  await loadDrive();
}

/** Abre la página de Google donde se da permiso. Sin archivo, con las credenciales de la última vez. */
async function signIn(file) {
  // La pestaña se abre ya: más tarde, el navegador la bloquearía por no venir de un clic. Si
  // aun así la bloquea, queda el enlace.
  const tab = window.open("about:blank");
  if (tab) tab.opener = null;
  const answer = await attempt(async () => post("drive/login", file && (await file.text())));
  if (answer && tab) tab.location = answer.url;
  else tab?.close();
  await loadDrive();
}

// Añadir PDF -----------------------------------------------------------------------------

const waiting = [];
let adding = false;

function addFiles(files) {
  const pdfs = [...files].filter((file) => file.type === "application/pdf" || /\.pdf$/i.test(file.name));
  if (!pdfs.length) {
    if (files.length) notify("Eso no son PDF");
    return;
  }
  const queue = $("queue");
  if (queue.hidden) {
    queue.replaceChildren(
      h("header", null, h("h2", null, "Añadiendo PDF"), h("button", { type: "button", className: "quiet", onclick: () => { queue.hidden = true; } }, "Ocultar")),
      h("ul", null));
    queue.hidden = false;
  }
  for (const file of pdfs) {
    const status = h("p", null, "En espera");
    queue.lastElementChild.append(h("li", null, file.name, status));
    waiting.push({ file, status });
  }
  if (!adding) addWaiting();
}

/** De uno en uno: los servicios de metadata piden ir despacio. */
async function addWaiting() {
  adding = true;
  let last = null;
  while (waiting.length) {
    const { file, status } = waiting.shift();
    status.textContent = "Leyendo el PDF y buscando su metadata…";
    try {
      const added = await post(`works?name=${encodeURIComponent(file.name)}`, file);
      last = added.id;
      const link = h("a", { href: `#/obra/${added.id}` }, added.duplicate ? "Ya la tenías" : "Añadida");
      const later = added.incomplete ? " Más tarde, ábrela y pulsa «Volver a preguntar»." : "";
      status.replaceChildren(link, added.warnings.length ? ` · ${added.warnings.map(sentence).join(". ")}.${later}` : "");
    } catch (error) {
      status.className = "wrong";
      status.textContent = error.message;
    }
    await loadWorks();
  }
  adding = false;
  await loadCopies();
  // Con la pantalla vacía, lo natural es ver lo que se acaba de añadir.
  if (last && !state.open && $("library").hidden === false) location.hash = `#/obra/${last}`;
  else if (!state.open) renderDetail();
}

// Moverse --------------------------------------------------------------------------------

/** Las pantallas que no son la biblioteca: su dirección, su sitio y su nombre. */
const PAGES = {
  copias: ["copies", "Posibles copias"],
  "google-docs": ["docs", "Google Docs"],
  drive: ["drive", "Google Drive"],
};

async function route() {
  const [, view, id] = location.hash.split("/");
  const [page, name] = PAGES[view] ?? ["library"];
  for (const place of ["library", "copies", "docs", "drive"]) $(place).hidden = place !== page;
  for (const link of document.querySelectorAll(".bar nav a")) {
    const [own] = PAGES[link.getAttribute("href").slice(2)] ?? ["library"];
    if (own === page) link.setAttribute("aria-current", "page");
    else link.removeAttribute("aria-current");
  }
  if (name) document.title = `${name} · Kento`;
  state.editing = null;
  if (page === "copies") {
    await openCopies();
  } else if (page === "docs") {
    await openDocs();
  } else if (page === "drive") {
    state.drive = null;
    await loadDrive();
  } else if (view === "obra") {
    await openWork(Number(id));
  } else {
    state.open = null;
    markOpen();
    // Puede haber cambiado algo desde otra pantalla.
    await loadWorks();
    renderDetail();
    renderPdf();
  }
}

let typing;
$("search").addEventListener("input", () => {
  clearTimeout(typing);
  typing = setTimeout(loadWorks, 150);
});

$("pick").addEventListener("change", (event) => {
  addFiles(event.currentTarget.files);
  event.currentTarget.value = "";
});

document.addEventListener("keydown", (event) => {
  if (event.key === "/" && !event.target.matches("input, textarea, select") && !$("library").hidden) {
    event.preventDefault();
    $("search").focus();
  }
});

// Con las flechas se recorre la lista sin soltar el teclado.
$("works").addEventListener("keydown", (event) => {
  const step = { ArrowDown: "nextElementSibling", ArrowUp: "previousElementSibling" }[event.key];
  const next = step && event.target.closest("li")?.[step]?.querySelector("a");
  if (next) {
    event.preventDefault();
    next.focus();
    next.click();
  }
});

const hasFiles = (event) => event.dataTransfer?.types.includes("Files");
document.addEventListener("dragover", (event) => {
  if (!hasFiles(event)) return;
  event.preventDefault();
  $("drop").hidden = false;
});
$("drop").addEventListener("dragleave", () => { $("drop").hidden = true; });
document.addEventListener("drop", (event) => {
  if (!hasFiles(event)) return;
  event.preventDefault();
  $("drop").hidden = true;
  addFiles(event.dataTransfer.files);
});

window.addEventListener("hashchange", route);

state.info = await attempt(() => api("info"));
await loadWorks();
await route();
loadCopies();
