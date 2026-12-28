/**
 * Kento en Google Docs: pone cada cita donde está el cursor y escribe la bibliografía.
 *
 * Este código lo copia Kento, y se pega entero en Extensiones → Apps Script. Solo pide permiso
 * para este documento, y en él solo cambia lo que escribió él mismo.
 *
 * @OnlyCurrentDoc
 */

// Cada cita enlaza con su obra, para quien lea el documento. Al final del enlace, tras «#kento=»,
// va qué obra es y un sello de lo que dice la cita: así se la reconoce aunque el párrafo cambie
// de sitio, y se nota si alguien la corrigió a mano. El título de cada referencia de la
// bibliografía lleva un enlace parecido, con «#kento-ref=».

/** El formato de las obras que copia Kento. */
const FORMAT = 1;

function onOpen() {
  DocumentApp.getUi().createMenu('Kento').addItem('Abrir el panel', 'openPanel').addToUi();
}

function openPanel() {
  DocumentApp.getUi().showSidebar(HtmlService.createHtmlOutput(PANEL).setTitle('Kento'));
}

// Lo que pide el panel --------------------------------------------------------------------------

/** Las obras que se pueden citar, y en qué edición de APA. */
function readPanel() {
  const { edition, works } = readLibrary_();
  const listed = works.filter(({ gone }) => !gone);
  return {
    edition,
    works: listed.map(({ codes, title, kind, draft, year, names, first }) => (
      { code: codes[0], title, kind, draft, year, names: names[0], first, authors: names[names.length - 1] })),
  };
}

/** Guarda en el documento las obras copiadas en Kento. */
function saveWorks(text) {
  let copied = null;
  try {
    copied = JSON.parse(text);
  } catch (error) {
    // No es lo que copia Kento: se dice abajo.
  }
  if (!copied || !Array.isArray(copied.works)) {
    return { problem: 'Eso no son tus obras. En Kento, abre «Google Docs» y pulsa «Copiar mis obras».' };
  }
  if (copied.kento !== FORMAT) {
    return { problem: 'Kento y este panel son de versiones distintas. En Kento, abre «Google Docs» y copia otra vez el código del panel.' };
  }
  const { edition, works: before } = readLibrary_();
  const works = copied.works.filter(({ codes }) => codes.length);
  const known = new Set(works.flatMap(({ codes }) => codes));
  const gone = before.filter(({ codes }) => !codes.some((code) => known.has(code)));
  if (gone.length) {
    // Las que ya no están en Kento pero siguen citadas aquí se guardan, aunque no se ofrezcan.
    const cited = new Set(readDocument_().citations.flatMap(({ cites }) => cites.map(({ code }) => code)));
    const needed = gone.filter(({ codes }) => codes.some((code) => cited.has(code)));
    works.push(...needed.map((work) => ({ ...work, gone: true })));
  }
  if (!saveLibrary_(edition, works)) {
    return { problem: 'Son demasiadas obras para guardarlas en un documento. En Kento, copia solo las confirmadas.' };
  }
  return readPanel();
}

/** Pone una cita donde está el cursor: entre paréntesis, o como parte de la frase. */
function insertCitation(code, page, narrative) {
  const { edition, works } = readLibrary_();
  const work = works.find(({ codes }) => codes.includes(code));
  if (!work) return { problem: 'Esa obra ya no está en la lista. Cierra el panel y vuelve a abrirlo.' };
  const cursor = DocumentApp.getActiveDocument().getCursor();
  const paragraph = cursor && paragraphOf_(cursor.getElement());
  if (!paragraph) {
    return { problem: 'Haz clic en el documento donde quieras la cita, sin seleccionar nada, y vuelve a pulsar.' };
  }
  const text = paragraph.editAsText();
  const content = text.getText();
  let offset = cursor.getSurroundingTextOffset();

  // Junto a otra cita entre paréntesis, comparten paréntesis. Dentro de una que no se puede
  // compartir no se escribe: va detrás.
  const isBlank = (from, to) => !content.slice(from, to).trim();
  const near = citations_(marks_(text, content), content)
    .find(({ start, end }) => isBlank(end, offset) && isBlank(offset, start));
  const joins = near && !narrative && !near.narrative && !near.edited && content[near.end - 1] === ')';
  if (joins) offset = near.end - 1;
  else if (near && near.start < offset && offset < near.end) offset = near.end;

  const cite = { work, page: page.trim(), narrative };
  const names = (edition === 'apa6' && work.first) || work.names[0];
  const said = say_(cite, names, work.year);
  const citation = narrative ? said : joins ? `; ${said}` : `(${said})`;
  const before = content.slice(0, offset);
  const after = content.slice(offset);
  const spaced = joins || !before || /[\s([{«“‘¿¡–—/-]$|(^|\s)["']$/.test(before);

  const beside = Math.max(offset - 1, 0);
  const look = content ? look_(text, beside) : PLAIN;
  write_(paragraph, offset, [
    { text: spaced ? '' : ' ' },
    { text: citation, link: linkTo_(cite, citation) },
    { text: /^[\p{L}\p{N}]/u.test(after) ? ' ' : '' },
  ], { ...look, bold: false, italic: false, color: content && text.getLinkUrl(beside) ? PLAIN.color : look.color });
  return { citation: narrative ? citation : `(${said})` };
}

/** Pone al día todas las citas y la bibliografía. */
function updateDocument(edition) {
  PropertiesService.getDocumentProperties().setProperty('edition', edition);
  const { works } = readLibrary_();
  const byCode = new Map();
  works.forEach((work) => work.codes.forEach((code) => byCode.set(code, work)));
  const { citations, references, heading } = readDocument_();
  const cites = citations.flatMap((citation) => citation.cites);
  [...cites, ...references].forEach((mark) => { mark.work = byCode.get(mark.code); });
  const labels = label_([...new Set(cites.map(({ work }) => work).filter(Boolean))].sort(byOrder_));
  const unknown = new Set(cites.filter(({ work }) => !work).map(({ code }) => code));

  // Se decide en el orden en que se lee, y se escribe de atrás adelante: así lo que se escribe
  // no mueve de sitio lo que falta.
  const mentioned = new Set();
  const written = citations.map((citation) => compose_(citation, labels, edition, mentioned));
  for (let i = citations.length - 1; i >= 0; i--) {
    if (written[i]) rewrite_(citations[i], written[i]);
  }
  writeBibliography_([...labels.values()].map((label) => entry_(label, edition)), references, {
    heading,
    model: citations.find((citation) => citation.cites.length),
    keeps: ({ edited, code }) => edited || unknown.has(code),
  });
  return {
    edition,
    cited: labels.size,
    notes: [
      count_(citations.filter(({ edited }) => edited).length,
        'cita corregida a mano: la dejé como está', 'citas corregidas a mano: las dejé como están'),
      count_(references.filter(({ edited }) => edited).length,
        'referencia corregida a mano: la dejé como está', 'referencias corregidas a mano: las dejé como están'),
      count_(unknown.size,
        'obra citada no está en tu lista: tráela otra vez de Kento', 'obras citadas no están en tu lista: tráelas otra vez de Kento'),
    ].filter(Boolean),
  };
}

const count_ = (count, one, many) => (count ? `${count} ${count === 1 ? one : many}.` : '');

// Las obras, guardadas en el documento ----------------------------------------------------------

/** Google admite 9 KB en cada propiedad del documento, y 500 KB en total. */
const PART = 9000;
const ROOM = 480000;

function readLibrary_() {
  const saved = PropertiesService.getDocumentProperties().getProperties();
  let packed = '';
  for (let i = 0; saved[`works${i}`]; i++) packed += saved[`works${i}`];
  let works = [];
  if (packed) {
    const blob = Utilities.newBlob(Utilities.base64Decode(packed), 'application/x-gzip');
    works = JSON.parse(Utilities.ungzip(blob).getDataAsString());
  }
  return { edition: saved.edition || 'apa7', works };
}

/** Las guarda comprimidas y en partes. Si no caben, no toca lo que había. */
function saveLibrary_(edition, works) {
  const blob = Utilities.gzip(Utilities.newBlob(JSON.stringify(works)));
  const packed = Utilities.base64Encode(blob.getBytes());
  if (packed.length > ROOM) return false;
  const saved = { edition };
  for (let i = 0; i * PART < packed.length; i++) saved[`works${i}`] = packed.slice(i * PART, (i + 1) * PART);
  PropertiesService.getDocumentProperties().setProperties(saved, true);
  return true;
}

const byOrder_ = (a, b) => (a.order < b.order ? -1 : Number(a.order > b.order));

// Lo que hay escrito en el documento ------------------------------------------------------------

/** Un título que ya diga dónde va la bibliografía, aunque lleve número: «VI. REFERENCIAS». */
const HEADING = /^((cap[ií]tulo\s+)?[\divxlc.]+[.):]?\s+)?(lista de )?(referencias|bibliograf[ií]a)(\s+(bibliogr[aá]ficas?|citadas?|consultadas?))?\s*[.:]?$/i;

/** Las citas, las referencias de la bibliografía y el título bajo el que van. */
function readDocument_() {
  const found = { citations: [], references: [], heading: null };
  for (const paragraph of paragraphs_()) {
    const text = paragraph.editAsText();
    const content = text.getText();
    if (!content) continue;
    const marks = marks_(text, content);
    const title = marks.find(({ kind }) => kind === 'kento-ref');
    if (title) {
      found.references.push({ paragraph, content, code: title.code, url: title.url, edited: seal_(content) !== title.seal });
    } else {
      citations_(marks, content).forEach((citation) => found.citations.push({ paragraph, ...citation }));
    }
    // Antes de la primera cita solo puede ser una línea del índice.
    const isHeading = found.citations.length && HEADING.test(content.trim());
    if (isHeading && paragraph.getParent().getType() === DocumentApp.ElementType.BODY_SECTION) found.heading = paragraph;
  }
  return found;
}

/** Los párrafos en el orden en que se leen, también los de las tablas. Las notas al pie, al final. */
function paragraphs_() {
  const { TABLE, TABLE_ROW, TABLE_CELL } = DocumentApp.ElementType;
  const paragraphs = [];
  const walk = (container) => {
    const children = container.getNumChildren();
    for (let i = 0; i < children; i++) {
      const child = container.getChild(i);
      if (isParagraph_(child)) paragraphs.push(child);
      else if ([TABLE, TABLE_ROW, TABLE_CELL].includes(child.getType())) walk(child);
    }
  };
  const visit = (tab) => {
    const content = tab.asDocumentTab();
    walk(content.getBody());
    content.getFootnotes().map((note) => note.getFootnoteContents()).filter(Boolean).forEach(walk);
    tab.getChildTabs().forEach(visit);
  };
  DocumentApp.getActiveDocument().getTabs().forEach(visit);
  return paragraphs;
}

const isParagraph_ = (element) =>
  [DocumentApp.ElementType.PARAGRAPH, DocumentApp.ElementType.LIST_ITEM].includes(element.getType());

function paragraphOf_(element) {
  let current = element;
  while (current && !isParagraph_(current)) current = current.getParent();
  return current;
}

const MARK = /[#&](kento(?:-ref)?)=([0-9a-f]+)&v=(\w+)(?:&p=([^&]*))?(&n)?$/;

/** Los trozos de un párrafo que enlazan con una obra de Kento. */
function marks_(text, content) {
  const marks = [];
  text.getTextAttributeIndices().forEach((start, i, starts) => {
    const url = text.getLinkUrl(start);
    const mark = url && MARK.exec(url);
    if (!mark) return;
    const end = i + 1 < starts.length ? starts[i + 1] : content.length;
    const last = marks[marks.length - 1];
    // Un mismo enlace con dos formatos, como una palabra en negrita, sigue siendo uno.
    if (last && last.end === start && last.url === url) {
      last.end = end;
      return;
    }
    const [, kind, code, seal, page, narrative] = mark;
    marks.push({ kind, code, seal, url, start, end, page: decode_(page), narrative: Boolean(narrative) });
  });
  return marks;
}

function decode_(text = '') {
  try {
    return decodeURIComponent(text);
  } catch (error) {
    // Alguien tocó el enlace.
    return text;
  }
}

/** Junta las obras que se citan en el mismo paréntesis. */
function citations_(marks, content) {
  const citations = [];
  for (const mark of marks.filter(({ kind }) => kind === 'kento')) {
    const said = content.slice(mark.start, mark.end);
    // De una cita borrada pueden quedar los paréntesis.
    const empty = !core_(said);
    const edited = !empty && seal_(said) !== mark.seal;
    let citation = citations[citations.length - 1];
    const shares = citation && citation.end === mark.start && !citation.narrative && !mark.narrative
      // Dos paréntesis seguidos se unen, salvo que alguien corrigiera uno.
      && !(said.startsWith('(') && (citation.edited || edited));
    if (!shares) {
      citation = { start: mark.start, cites: [], links: [], edited: false, narrative: mark.narrative };
      citations.push(citation);
    }
    citation.end = mark.end;
    citation.links.push(mark.url);
    citation.edited = citation.edited || edited;
    if (!empty) citation.cites.push(mark);
  }
  return citations.map((citation) => ({ ...citation, content: content.slice(citation.start, citation.end) }));
}

// Cómo se cita ----------------------------------------------------------------------------------

/** Cómo se nombra cada obra para que no se confunda con otra del documento. Vienen en orden. */
function label_(works) {
  const labels = works.map((work) => ({ work, initials: '', level: 0 }));
  const names = ({ initials, level, work }) => initials + work.names[level];

  // Dos personas que se apellidan igual llevan delante las iniciales.
  for (const same of groupBy_(labels.filter(({ work }) => work.initials), ({ work }) => work.people[0])) {
    const differ = (a, b) => !a.startsWith(b) && !b.startsWith(a);
    if (same.some((a) => same.some((b) => differ(a.work.initials, b.work.initials)))) {
      same.forEach((label) => { label.initials = `${label.work.initials} `; });
    }
  }
  // «Et al.» se alarga hasta nombrar a quien la distingue de las otras del mismo año.
  const people = ({ initials, work }) => [initials + work.people[0], ...work.people.slice(1)];
  for (const same of groupBy_(labels.filter(({ work }) => work.names.length > 1), ({ work }) => work.year)) {
    for (const label of same) {
      const shared = Math.max(...same.map((other) => shared_(people(label), people(other))));
      label.level = Math.min(shared, label.work.names.length - 1);
    }
  }
  // Y si son de los mismos autores, las distingue una letra: 2020a, 2020b.
  for (const same of groupBy_(labels, (label) => `${names(label)}, ${label.work.year}`)) {
    if (same.length > 1) same.forEach((label, i) => { label.letter = String.fromCharCode(97 + i); });
  }
  return new Map(labels.map((label) => {
    const { work, letter = '', initials } = label;
    return [work, {
      work,
      names: names(label),
      first: initials + (work.first || work.names[label.level]),
      year: work.year + (letter && !/\d$/.test(work.year) ? '-' : '') + letter,
    }];
  }));
}

/** Cuántos nombres seguidos comparten dos obras desde el primero. Ninguno, si son los mismos. */
function shared_(a, b) {
  const first = a.findIndex((name, i) => name !== b[i]);
  return first < 0 && a.length === b.length ? 0 : first < 0 ? a.length : first;
}

function groupBy_(items, key) {
  const groups = new Map();
  for (const item of items) groups.set(key(item), [...(groups.get(key(item)) || []), item]);
  return [...groups.values()];
}

/** Lo que dice una cita, sin los paréntesis que la rodean. */
function say_({ page, narrative }, names, year) {
  const when = page ? `${year}, ${pages_(page)}` : year;
  return narrative ? `${names} (${when})` : `${names}, ${when}`;
}

/** «p. 45» o «pp. 45-47». Si no es un número, como «cap. 2», va tal cual. */
function pages_(page) {
  if (/^([\d.]+|[ivxlcdm]+)$/i.test(page)) return `p. ${page}`;
  return /^[\d.\s,y–-]+$/.test(page) ? `pp. ${page}` : page;
}

/** Los trozos de una cita ya puesta, uno por obra. Nada, si no hay que tocarla. */
function compose_({ cites, narrative, edited }, labels, edition, mentioned) {
  if (!cites.length || edited || cites.some(({ work }) => !work)) {
    cites.forEach(({ work }) => mentioned.add(work));
    return null;
  }
  const sorted = cites.slice().sort((a, b) => byOrder_(a.work, b.work));
  const unique = sorted.filter(({ work, page }, i) => !i || sorted[i - 1].work !== work || sorted[i - 1].page !== page);
  return unique.map((cite, i) => {
    const label = labels.get(cite.work);
    // En la sexta edición, la primera vez se nombra a todos.
    const names = edition === 'apa6' && !mentioned.has(cite.work) ? label.first : label.names;
    mentioned.add(cite.work);
    let text = say_(cite, names, label.year);
    if (!narrative) {
      // De los mismos autores, basta con el año: «(Paz, 2019, 2021)».
      const before = unique[i - 1];
      const again = before && !before.page && !cite.page && labels.get(before.work).names === label.names;
      text = (before ? (again ? `, ${label.year}` : `; ${text}`) : `(${text}`) + (i === unique.length - 1 ? ')' : '');
    }
    return { text, link: linkTo_(cite, text) };
  });
}

/** El enlace de una cita. Sin una dirección propia, busca la obra. */
function linkTo_({ work, page, narrative }, said) {
  return `${address_(work)}kento=${work.codes[0]}&v=${seal_(said)}${page ? `&p=${encodeURIComponent(page)}` : ''}${narrative ? '&n' : ''}`;
}

function address_({ link, title }) {
  const address = link || `https://scholar.google.com/scholar?q=${encodeURIComponent(title)}`;
  return address + (address.includes('#') ? '&' : '#');
}

/** Lo que dice una cita, sin los signos que la unen a las de al lado. */
const core_ = (said) => said.replace(/^[\s(;,]+|[\s;,)]+$/g, '');

/** Un resumen del texto. Si no cuadra con lo escrito, alguien lo corrigió a mano. */
function seal_(said) {
  let seal = 0x811c9dc5;
  for (const letter of core_(said)) seal = Math.imul(seal ^ letter.codePointAt(0), 0x01000193) >>> 0;
  return seal.toString(36);
}

// Escribir --------------------------------------------------------------------------------------

const PLAIN = { color: '#000000', bold: false, italic: false };

/** Cómo se ve el texto en ese punto. */
function look_(text, offset) {
  return {
    font: text.getFontFamily(offset),
    size: text.getFontSize(offset),
    color: text.getForegroundColor(offset) || PLAIN.color,
    bold: Boolean(text.isBold(offset)),
    italic: Boolean(text.isItalic(offset)),
  };
}

/** Escribe unos trozos en un párrafo, cada uno con su enlace. */
function write_(paragraph, offset, pieces, look) {
  const written = pieces.map(({ text }) => text).join('');
  const text = paragraph.editAsText();
  if (offset < text.getText().length) text.insertText(offset, written);
  else paragraph.appendText(written);
  format_(paragraph, offset, pieces, look);
}

function format_(paragraph, offset, pieces, look) {
  const text = paragraph.editAsText();
  const placed = [];
  let start = offset;
  for (const piece of pieces.filter((piece) => piece.text)) {
    const end = start + piece.text.length - 1;
    placed.push({ ...piece, start, end });
    // Lo que se escribe junto a un enlace puede quedarse con él.
    if (piece.link || text.getLinkUrl(start)) text.setLinkUrl(start, end, piece.link || null);
    start = end + 1;
  }
  // Un enlace se pone azul y subrayado; aquí tiene que verse como el resto del texto.
  const end = start - 1;
  text.setForegroundColor(offset, end, look.color);
  text.setUnderline(offset, end, false);
  text.setBold(offset, end, look.bold);
  text.setItalic(offset, end, look.italic);
  if (look.font) text.setFontFamily(offset, end, look.font);
  if (look.size) text.setFontSize(offset, end, look.size);
  placed.filter(({ italic }) => italic).forEach((piece) => text.setItalic(piece.start, piece.end, true));
}

/** Cambia una cita ya puesta, si dice otra cosa. */
function rewrite_({ paragraph, start, end, content, links }, pieces) {
  const same = content === pieces.map(({ text }) => text).join('')
    && links.join(' ') === pieces.map(({ link }) => link).join(' ');
  if (same) return;
  const text = paragraph.editAsText();
  // Lo nuevo se escribe antes de quitar lo viejo: así el párrafo nunca se queda vacío.
  write_(paragraph, end, pieces, look_(text, start));
  paragraph.editAsText().deleteText(start, end - 1);
}

/**
 * Deja la bibliografía con esas referencias, en ese orden, y cambia solo los párrafos que hagan
 * falta. `old` son las que hay escritas, y `keeps` dice cuáles no se pueden quitar.
 */
function writeBibliography_(entries, old, { heading, model, keeps }) {
  const own = entries.map((entry) => old.findIndex(({ work }) => work === entry.work));
  let last = null;
  let reached = -1;
  entries.forEach((entry, i) => {
    const mine = old[own[i]];
    let paragraph = mine && mine.paragraph;
    let twin = paragraph;
    if (own[i] > reached) {
      reached = own[i];
    } else {
      // Es nueva, o cambió de sitio. Se copia de otra, para que quede con su mismo aspecto.
      twin = twin || last || (old.length ? old[0].paragraph : null);
      paragraph = twin ? place_(twin.copy(), last, old.length ? old[0].paragraph : null) : first_(heading, model);
    }
    if (!mine || (!mine.edited && (mine.content !== entry.text || mine.url !== entry.mark))) {
      fill_(paragraph, entry, twin ? look_(twin.editAsText(), 0) : look_(model.paragraph.editAsText(), model.start));
    }
    if (mine && mine.paragraph !== paragraph) remove_(mine.paragraph);
    last = paragraph;
  });
  // Las que sobran se quitan al final: hasta entonces dicen dónde va la bibliografía.
  old.filter((reference, i) => !own.includes(i) && !keeps(reference)).forEach(({ paragraph }) => remove_(paragraph));
}

/** Una referencia, por trozos. El enlace del título dice de qué obra es. */
function entry_({ work, year }, edition) {
  const written = work[edition].map(([piece, look]) => ({ text: look === 'y' ? year : piece, look }));
  const text = written.map((piece) => piece.text).join('');
  const mark = `${address_(work)}kento-ref=${work.codes[0]}&v=${seal_(text)}`;
  const pieces = written.map((piece) => ({
    text: piece.text,
    italic: piece.look.includes('i'),
    link: piece.look.includes('t') ? mark : piece.look === 'u' ? work.link : null,
  }));
  return { work, text, mark, pieces };
}

function fill_(paragraph, { text, pieces }, look) {
  paragraph.setText(text);
  format_(paragraph, 0, pieces, { ...look, bold: false, italic: false });
}

/** Pone un párrafo detrás de otro o, si no hay otro, delante del siguiente. */
function place_(paragraph, previous, next = null) {
  const container = (previous || next).getParent();
  const index = previous ? container.getChildIndex(previous) + 1 : container.getChildIndex(next);
  const isItem = paragraph.getType() === DocumentApp.ElementType.LIST_ITEM;
  if (index < container.getNumChildren()) {
    return isItem ? container.insertListItem(index, paragraph) : container.insertParagraph(index, paragraph);
  }
  return isItem ? container.appendListItem(paragraph) : container.appendParagraph(paragraph);
}

/** El primer párrafo de la bibliografía: bajo su título, o al final del documento con uno nuevo. */
function first_(heading, model) {
  const { ElementType, HorizontalAlignment, ParagraphHeading } = DocumentApp;
  let title = heading;
  if (!title) {
    title = DocumentApp.getActiveDocument().getBody().appendParagraph('Referencias');
    title.setHeading(ParagraphHeading.HEADING1);
  }
  // Nace del párrafo de la primera cita, que se ve como el texto del documento. Uno nuevo se
  // vería como el título que tiene delante.
  const copy = (model.paragraph.getType() === ElementType.PARAGRAPH ? model.paragraph : title).copy();
  copy.clear();
  const paragraph = place_(copy, title);
  if (paragraph.getHeading() !== ParagraphHeading.NORMAL) paragraph.setHeading(ParagraphHeading.NORMAL);
  paragraph.setAlignment(HorizontalAlignment.LEFT);
  // Sangría francesa de 1,27 cm.
  paragraph.setIndentFirstLine(0);
  paragraph.setIndentStart(36);
  paragraph.setIndentEnd(0);
  return paragraph;
}

function remove_(paragraph) {
  // El último párrafo de un documento no se puede quitar: se deja vacío.
  if (paragraph.getNextSibling()) paragraph.removeFromParent();
  else paragraph.clear();
}

// Lo que se ve en el panel ----------------------------------------------------------------------
