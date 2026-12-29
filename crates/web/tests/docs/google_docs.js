// Un Google Docs de mentira, para probar el panel sin una cuenta de Google.
//
// Tiene solo lo que usa el panel, con las firmas de la documentación de Apps Script, y es más
// estricto que el de verdad: ante cualquier duda, falla. Imita además lo que suele dar problemas,
// que se comprobó en uno de verdad:
//
// - lo que se escribe hereda el formato y el enlace de la letra de delante, si la hay;
// - un comentario es de sus letras: lo que se escribe entre ellas es suyo, y con `setText` se suelta;
// - la copia de un párrafo lleva sus comentarios y sus notas, pero lo sugerido queda como aceptado;
// - un emoji ocupa dos letras y, si se escribe en medio o se borra una, la otra queda en un «?»;
// - lo que se teclea detrás de un enlace, no; salvo en el modo Sugerencias;
// - entre una letra y la nota al pie que la sigue, el texto de un párrafo escribe detrás de la nota;
// - al borrar un trozo de texto se van también las notas y las imágenes que tenga dentro;
// - un salto de página va al final del párrafo de delante, y `setText` y `clear` se lo llevan;
// - un enlace se pone azul y subrayado, y al quitarlo se pierden el color y la raya;
// - un color puesto no se puede quitar: con `null` no vuelve el del estilo, y se ve de cualquiera;
// - `setText` y `setHeading` quitan el formato de las letras;
// - un párrafo nuevo trae su alineación y su interlineado, pero hereda la letra del anterior;
// - el último párrafo de una sección no se puede quitar.
//
// Y los límites que da la documentación: una propiedad del documento no pasa de 9 KB, ni todas
// juntas de 500 KB.

const enumeration = (...names) => Object.freeze(Object.fromEntries(names.map((name) => [name, Object.freeze({ toString: () => name })])));

const ElementType = enumeration(
  'BODY_SECTION', 'FOOTNOTE', 'FOOTNOTE_SECTION', 'INLINE_IMAGE', 'LIST_ITEM', 'PAGE_BREAK', 'PARAGRAPH', 'TABLE',
  'TABLE_CELL', 'TABLE_OF_CONTENTS', 'TABLE_ROW', 'TEXT',
);

/** Lo que puede haber en un párrafo además de letras: una nota al pie y un salto de página. */
const NOTE = '¹';
const BREAK = '⇟';

/** Comprueba que una llamada lleva justo lo que admite alguna de las formas documentadas. */
function check(name, args, ...forms) {
  const fits = {
    integer: Number.isInteger,
    number: (value) => typeof value === 'number' && !Number.isNaN(value),
    string: (value) => typeof value === 'string',
    'string?': (value) => value === null || typeof value === 'string',
    boolean: (value) => typeof value === 'boolean',
    element: (value) => value instanceof Element,
    paragraph: (value) => value instanceof Paragraph && !(value instanceof ListItem),
    item: (value) => value instanceof ListItem,
    position: (value) => value instanceof Position,
    enum: (value) => value !== null && typeof value === 'object' && Object.isFrozen(value),
  };
  const valid = forms.some((form) => form.length === args.length && form.every((type, i) => fits[type](args[i])));
  if (!valid) throw new Error(`${name}(${[...args].map((arg) => typeof arg === 'string' ? JSON.stringify(arg) : String(arg)).join(', ')}): no hay ninguna forma así`);
}

class Element {
  constructor(type) {
    this.type = type;
    this.parent = null;
  }
  getType() { check('getType', arguments, []); return this.type; }
  getParent() { check('getParent', arguments, []); return this.parent; }
  getNextSibling() { check('getNextSibling', arguments, []); return this.sibling(1); }
  getPreviousSibling() { check('getPreviousSibling', arguments, []); return this.sibling(-1); }
  sibling(step) {
    if (!this.parent) return null;
    return this.parent.children[this.parent.children.indexOf(this) + step] || null;
  }
}

class Container extends Element {
  constructor(type, children) {
    super(type);
    this.children = [];
    children.forEach((child) => this.adopt(child, this.children.length));
  }
  adopt(child, index) {
    if (child.parent) throw new Error('El elemento ya está en otro sitio');
    child.parent = this;
    this.children.splice(index, 0, child);
    return child;
  }
  getNumChildren() { check('getNumChildren', arguments, []); return this.children.length; }
  getChild(index) {
    check('getChild', arguments, ['integer']);
    if (!this.children[index]) throw new Error(`No hay ningún hijo ${index}`);
    return this.children[index];
  }
  getChildIndex(child) {
    check('getChildIndex', arguments, ['element']);
    const index = this.children.indexOf(child);
    if (index < 0) throw new Error('Ese elemento no está aquí');
    return index;
  }
}

/** Lo que contiene párrafos: el cuerpo, una celda o una nota al pie. */
class Section extends Container {
  /** Todos, en el orden en que se leen: también los de las tablas y las líneas del índice. */
  getParagraphs() {
    check('getParagraphs', arguments, []);
    const inside = (element) => (element instanceof Paragraph ? [element] : element.children.flatMap(inside));
    return inside(this);
  }
  /** Lo que diga el estilo «Texto normal», «Título 1»… */
  getHeadingAttributes(heading) {
    check('getHeadingAttributes', arguments, ['enum']);
    return { FOREGROUND_COLOR: Docs.styles[heading] || null };
  }
  insertParagraph(index, added) {
    check('insertParagraph', arguments, ['integer', 'paragraph']);
    return this.insert(index, added);
  }
  appendParagraph(added) {
    check('appendParagraph', arguments, ['string'], ['paragraph']);
    return this.adopt(typeof added === 'string' ? this.fresh(added) : added, this.children.length);
  }
  fresh(text) {
    const paragraph = p(text, NEW);
    const { letters = [], mark = NO_LOOK } = this.children[this.children.length - 1] || {};
    const { letter, comment, suggested, ...look } = letters.filter(({ object }) => !object).pop() || mark;
    paragraph.letters.forEach((letter) => Object.assign(letter, look, { link: null }));
    return paragraph;
  }
  insertListItem(index, added) {
    check('insertListItem', arguments, ['integer', 'item']);
    return this.insert(index, added);
  }
  appendListItem(added) {
    check('appendListItem', arguments, ['item']);
    return this.adopt(added, this.children.length);
  }
  insert(index, added) {
    // La documentación no dice si vale el número siguiente al último: aquí no.
    if (index < 0 || index >= this.children.length) throw new Error(`No se puede insertar en ${index} de ${this.children.length}`);
    return this.adopt(added, index);
  }
}

/** Lo que no tiene formato propio se ve como diga el estilo del párrafo. */
const NO_LOOK = {
  link: null, color: null, underline: null, bold: null, italic: null, font: null, size: null, script: null,
};
const NO_STYLE = { heading: 'NORMAL', alignment: null, start: null, first: null, end: null, spacing: null };
/** Lo que trae un párrafo que se añade solo con su texto. */
const NEW = { alignment: 'LEFT', start: 0, first: 0, end: 0, spacing: 1.15 };

class Paragraph extends Container {
  /** Con «|» donde está el cursor, «¹» donde haya una nota al pie y «⇟» si acaba en un salto de página. */
  constructor(text, type = ElementType.PARAGRAPH) {
    super(type, []);
    this.style = { ...NO_STYLE };
    this.letters = unit(text).map((letter) => ([NOTE, BREAK].includes(letter) ? { object: letter } : { letter, ...NO_LOOK }));
    /** Cómo se ve lo que se escriba mientras está vacío. */
    this.mark = NO_LOOK;
  }
  /** Sus hijos de verdad: las notas, las imágenes y los trozos de texto que separan. */
  pieces() {
    const pieces = [];
    this.letters.forEach(({ object }, i) => {
      const last = pieces[pieces.length - 1];
      if (last && !last.object && !object) last.to = i + 1;
      else pieces.push({ object, from: i, to: i + 1 });
    });
    return pieces;
  }
  getNumChildren() { check('getNumChildren', arguments, []); return this.pieces().length; }
  getChild(index) {
    check('getChild', arguments, ['integer']);
    const piece = this.pieces()[index];
    if (!piece) throw new Error(`No hay ningún hijo ${index}`);
    if (piece.object === BREAK) return new PageBreak(this, this.letters[piece.from]);
    return Object.assign(new Element(piece.object ? ElementType.FOOTNOTE : ElementType.TEXT), { parent: this });
  }
  appendPageBreak() {
    check('appendPageBreak', arguments, []);
    this.letters.push({ object: BREAK });
    return this.getChild(this.pieces().length - 1);
  }
  /** Escribe delante de uno de sus hijos. */
  insertText(children, text) {
    check('insertText', arguments, ['integer', 'string']);
    new Text(this).write(this.position(children).index, text);
    return this.getChild(children);
  }
  /** El sitio que tiene delante tantos hijos. */
  position(children) {
    const pieces = this.pieces();
    if (children < 0 || children > pieces.length) throw new Error(`No hay ${children} hijos`);
    return new Position(this, children ? pieces[children - 1].to : 0);
  }
  editAsText() { check('editAsText', arguments, []); return new Text(this); }
  setText(text) {
    check('setText', arguments, ['string']);
    this.letters = unit(text).map((letter) => ({ letter, ...NO_LOOK }));
  }
  clear() { check('clear', arguments, []); this.letters = []; return this; }
  copy() {
    check('copy', arguments, []);
    const copy = new this.constructor('');
    copy.style = { ...this.style };
    copy.letters = this.letters.map(({ suggested, ...letter }) => ({ ...letter }));
    return copy;
  }
  removeFromParent() {
    check('removeFromParent', arguments, []);
    if (!this.parent) throw new Error('El párrafo ya no está en el documento');
    if (!this.sibling(1)) throw new Error("Can't remove the last paragraph in a document section.");
    this.parent.children.splice(this.parent.children.indexOf(this), 1);
    this.parent = null;
    return this;
  }
  styled(name, args, type, key) { check(name, args, [type]); this.style[key] = type === 'enum' ? String(args[0]) : args[0]; return this; }
  getHeading() { check('getHeading', arguments, []); return DocumentApp.ParagraphHeading[this.style.heading]; }
  setHeading() {
    // Al cambiar de estilo se pierde el formato que llevara encima.
    this.style = { ...NO_STYLE };
    this.letters = this.letters.map(({ letter, object, link }) => (object ? { object } : { ...NO_LOOK, letter, link }));
    return this.styled('setHeading', arguments, 'enum', 'heading');
  }
  setAlignment() { return this.styled('setAlignment', arguments, 'enum', 'alignment'); }
  setIndentStart() { return this.styled('setIndentStart', arguments, 'number', 'start'); }
  setIndentFirstLine() { return this.styled('setIndentFirstLine', arguments, 'number', 'first'); }
  setIndentEnd() { return this.styled('setIndentEnd', arguments, 'number', 'end'); }
  setLineSpacing() { return this.styled('setLineSpacing', arguments, 'number', 'spacing'); }
}

class PageBreak extends Element {
  constructor(paragraph, letter) {
    super(ElementType.PAGE_BREAK);
    Object.assign(this, { parent: paragraph, letter });
  }
  removeFromParent() {
    check('removeFromParent', arguments, []);
    this.parent.letters.splice(this.parent.letters.indexOf(this.letter), 1);
    return this;
  }
}

class ListItem extends Paragraph {
  constructor(text) { super(text, ElementType.LIST_ITEM); }
}

/** Google cuenta como JavaScript: un emoji son dos. */
const unit = (text) => text.split('');

/** El texto de un párrafo, sin contar las imágenes. */
class Text extends Element {
  constructor(paragraph) {
    super(ElementType.TEXT);
    this.parent = paragraph;
  }
  get letters() { return this.parent.letters.filter(({ object }) => !object); }
  at(offset) {
    const letter = this.letters[offset];
    if (!letter) throw new Error(`No hay ninguna letra en ${offset}`);
    return letter;
  }
  getText() { check('getText', arguments, []); return this.letters.map(({ letter }) => letter).join(''); }
  getTextAttributeIndices() {
    check('getTextAttributeIndices', arguments, []);
    const look = ({ letter, ...look }) => JSON.stringify(look);
    return this.letters.map((letter, i, all) => (i && look(all[i - 1]) === look(letter) ? -1 : i)).filter((i) => i >= 0);
  }
  /** El sitio que hay delante de una letra: si antes tiene una nota, detrás de la nota. */
  position(offset) {
    const { letters } = this.parent;
    return new Position(this.parent, offset === this.letters.length ? letters.length : letters.indexOf(this.at(offset)));
  }
  read(name, args, key) {
    // Sin decir la letra, vale para todo el texto: aquí, solo si está vacío.
    if (!this.letters.length) { check(name, args, []); return this.parent.mark[key]; }
    check(name, args, ['integer']);
    return this.at(args[0])[key];
  }
  getLinkUrl() { return this.read('getLinkUrl', arguments, 'link'); }
  getForegroundColor() { return this.read('getForegroundColor', arguments, 'color'); }
  getFontFamily() { return this.read('getFontFamily', arguments, 'font'); }
  getFontSize() { return this.read('getFontSize', arguments, 'size'); }
  isUnderline() { return this.read('isUnderline', arguments, 'underline'); }
  isBold() { return this.read('isBold', arguments, 'bold'); }
  isItalic() { return this.read('isItalic', arguments, 'italic'); }
  set(name, args, type, look) {
    check(name, args, ['integer', 'integer', type]);
    const [start, end] = args;
    if (start > end) throw new Error(`${name}: de ${start} a ${end}`);
    for (let i = start; i <= end; i++) Object.assign(this.at(i), look);
    return this;
  }
  setLinkUrl(start, end, link) {
    const look = link ? { link, color: '#1155cc', underline: true } : { link: null, color: null, underline: null };
    return this.set('setLinkUrl', arguments, 'string?', look);
  }
  setForegroundColor(start, end, color) { return this.set('setForegroundColor', arguments, 'string', { color }); }
  setUnderline(start, end, underline) { return this.set('setUnderline', arguments, 'boolean', { underline }); }
  setBold(start, end, bold) { return this.set('setBold', arguments, 'boolean', { bold }); }
  setItalic(start, end, italic) { return this.set('setItalic', arguments, 'boolean', { italic }); }
  setFontFamily(start, end, font) { return this.set('setFontFamily', arguments, 'string', { font }); }
  setFontSize(start, end, size) { return this.set('setFontSize', arguments, 'number', { size }); }
  setTextAlignment(start, end, script) { return this.set('setTextAlignment', arguments, 'enum', { script: String(script) }); }
  insertText(offset, text) {
    check('insertText', arguments, ['integer', 'string']);
    this.at(offset);
    return this.write(this.position(offset).index, text);
  }
  write(index, text) {
    const { letters, mark } = this.parent;
    const before = letters.slice(0, index).filter(({ object }) => !object).pop();
    const { letter, ...look } = before || (this.letters.length ? NO_LOOK : mark);
    letters.splice(index, 0, ...unit(text).map((letter) => ({ letter, ...look })));
    return this.broken();
  }
  /** Las mitades de un emoji que se quedaron solas. */
  broken() {
    const { letters } = this;
    const is = (half, i) => letters[i] && half.test(letters[i].letter);
    const alone = letters.filter((letter, i) => (is(/[\uD800-\uDBFF]/, i) && !is(/[\uDC00-\uDFFF]/, i + 1))
      || (is(/[\uDC00-\uDFFF]/, i) && !is(/[\uD800-\uDBFF]/, i - 1)));
    alone.forEach((letter) => { letter.letter = '?'; });
    return this;
  }
  deleteText(start, end) {
    check('deleteText', arguments, ['integer', 'integer']);
    if (start > end) throw new Error(`deleteText: de ${start} a ${end}`);
    const { letters } = this.parent;
    const [from, to] = [start, end].map((offset) => letters.indexOf(this.at(offset)));
    letters.splice(from, to - from + 1);
    return this.broken();
  }
}

/** Un sitio de un párrafo, que puede estar a un lado o al otro de una nota al pie. */
class Position {
  constructor(paragraph, index) { Object.assign(this, { paragraph, index }); }
  /** Dentro de un trozo de texto, ese trozo. En el borde, el párrafo. */
  piece() { return this.paragraph.pieces().find(({ from, to }) => from < this.index && this.index < to); }
  getElement() {
    check('getElement', arguments, []);
    return this.piece() ? new Text(this.paragraph) : this.paragraph;
  }
  getOffset() {
    check('getOffset', arguments, []);
    const piece = this.piece();
    return piece ? this.index - piece.from : this.paragraph.pieces().filter(({ to }) => to <= this.index).length;
  }
  getSurroundingTextOffset() {
    check('getSurroundingTextOffset', arguments, []);
    return this.paragraph.letters.slice(0, this.index).filter(({ object }) => !object).length;
  }
  insertText(text) {
    check('insertText', arguments, ['string']);
    return new Text(this.paragraph).write(this.index, text);
  }
}

class Footnote extends Element {
  constructor(paragraphs) {
    super(ElementType.FOOTNOTE);
    this.contents = new Section(ElementType.FOOTNOTE_SECTION, paragraphs);
  }
  getFootnoteContents() { check('getFootnoteContents', arguments, []); return this.contents; }
}

class Tab {
  constructor(body, footnotes = [], children = []) {
    this.body = new Section(ElementType.BODY_SECTION, body);
    this.footnotes = footnotes;
    this.children = children;
  }
  asDocumentTab() { return { getBody: () => this.body, getFootnotes: () => this.footnotes }; }
  getChildTabs() { return this.children; }
}

const cell = (...paragraphs) => new Section(ElementType.TABLE_CELL, paragraphs);
const row = (...cells) => new Container(ElementType.TABLE_ROW, cells);
const table = (...rows) => new Container(ElementType.TABLE, rows);
const contents = (...paragraphs) => new Container(ElementType.TABLE_OF_CONTENTS, paragraphs);
const p = (text, style) => Object.assign(new Paragraph(text), { style: { ...NO_STYLE, ...style } });

/** Los documentos de prueba se abren por aquí. */
const Docs = {
  tabs: [],
  cursor: null,
  properties: {},
  /** El color de cada estilo de párrafo, si no es el de siempre. */
  styles: {},
  /** Si está en el modo Sugerencias. */
  suggesting: false,
  shown: null,

  /** Abre un documento. Cada elemento es un párrafo; en uno de ellos, «|» es el cursor. */
  open(...tabs) {
    this.tabs = tabs;
    this.properties = {};
    this.click('|');
  },
  /** Pone el cursor donde esté esa marca, y la quita. */
  click(mark) {
    this.cursor = null;
    for (const paragraph of this.paragraphs()) {
      const at = paragraph.editAsText().getText().indexOf(mark);
      if (at < 0) continue;
      const letters = paragraph.editAsText().letters.slice(at, at + mark.length);
      this.cursor = new Position(paragraph, paragraph.letters.indexOf(letters[0]));
      paragraph.letters = paragraph.letters.filter((letter) => !letters.includes(letter));
      return;
    }
  },
  clickAfter(text) {
    const paragraph = this.paragraphs().find((paragraph) => paragraph.editAsText().getText().includes(text));
    const last = paragraph.editAsText().at(paragraph.editAsText().getText().indexOf(text) + text.length - 1);
    this.cursor = new Position(paragraph, paragraph.letters.indexOf(last) + 1);
  },
  /** Borra un texto, como quien lo selecciona y pulsa suprimir. */
  erase(text) {
    const paragraph = this.paragraphs().find((paragraph) => paragraph.editAsText().getText().includes(text));
    const gone = paragraph.editAsText().letters.splice(paragraph.editAsText().getText().indexOf(text), text.length);
    paragraph.letters = paragraph.letters.filter((letter) => !gone.includes(letter));
  },
  /** Escribe detrás de un texto. */
  type(after, text) {
    this.clickAfter(after);
    this.write(text);
  },
  /** Comenta un texto, en todos los párrafos donde esté. */
  comment(text) {
    for (const paragraph of this.paragraphs()) {
      const at = paragraph.editAsText().getText().indexOf(text);
      const letters = at < 0 ? [] : paragraph.editAsText().letters.slice(at, at + text.length);
      letters.forEach((letter) => { letter.comment = true; });
    }
  },
  /** Las letras de cada párrafo que alguien haya comentado (`comment`) o sugerido (`suggested`). */
  marked(key) {
    return this.paragraphs().map(({ letters }) => letters.filter((letter) => letter[key]).map(({ letter }) => letter).join(''));
  },
  /** Teclea donde está el cursor, con el mismo aspecto que lo de delante. */
  write(text) {
    const { paragraph, index } = this.cursor;
    const { link = null } = paragraph.letters[index] || {};
    this.cursor.insertText(text);
    const written = paragraph.letters.slice(index, index + text.length);
    if (this.suggesting) written.forEach((letter) => { letter.suggested = true; });
    // Solo es del enlace si está dentro de él.
    else written.filter((letter) => letter.link !== link).forEach((letter) => { letter.link = null; });
    this.cursor = new Position(paragraph, index + text.length);
  },
  /** Desde aquí, escribir es un error. */
  freeze() {
    const stop = () => { throw new Error('No había nada que escribir'); };
    for (const name of ['write', 'set', 'deleteText']) Text.prototype[name] = stop;
    for (const name of ['setText', 'clear', 'removeFromParent', 'styled', 'appendPageBreak']) Paragraph.prototype[name] = stop;
    PageBreak.prototype.removeFromParent = stop;
    Container.prototype.adopt = stop;
  },
  paragraphs() {
    const visit = ({ body, footnotes, children }) => (
      [body, ...footnotes.map(({ contents }) => contents)].flatMap((section) => section.getParagraphs()).concat(children.flatMap(visit)));
    return this.tabs.flatMap(visit);
  },
};

const DocumentApp = {
  Attribute: enumeration('FOREGROUND_COLOR'),
  ElementType,
  ParagraphHeading: enumeration('NORMAL', 'HEADING1'),
  HorizontalAlignment: enumeration('LEFT'),
  TextAlignment: enumeration('NORMAL', 'SUBSCRIPT'),
  getActiveDocument: () => ({
    getCursor: () => Docs.cursor,
    setCursor(position) { check('setCursor', arguments, ['position']); Docs.cursor = position; return this; },
    newPosition(element, offset) { check('newPosition', arguments, ['element', 'integer']); return element.position(offset); },
    getTabs: () => Docs.tabs,
    // La de la pestaña abierta: aquí, siempre la primera.
    getBody: () => Docs.tabs[0].body,
  }),
  getUi: () => ({
    createMenu(name) {
      const items = [];
      return {
        addItem(label, action) { items.push([label, action]); return this; },
        addToUi() { Docs.menu = { name, items }; },
      };
    },
    showSidebar(page) { Docs.shown = page; },
  }),
};

const HtmlService = {
  createHtmlOutput: (html) => ({ html, setTitle(title) { this.title = title; return this; } }),
};

const PropertiesService = {
  getDocumentProperties: () => ({
    getProperties: () => ({ ...Docs.properties }),
    setProperty(key, value) { return this.setProperties({ [key]: value }, false); },
    setProperties(properties, deleteAllOthers) {
      for (const value of Object.values(properties)) {
        check('setProperties', [value], ['string']);
        if (value.length > 9 * 1024) throw new Error('Argument too large: value');
      }
      const next = deleteAllOthers ? { ...properties } : { ...Docs.properties, ...properties };
      const size = Object.entries(next).reduce((size, [key, value]) => size + key.length + value.length, 0);
      if (size > 500 * 1024) throw new Error('You have exceeded the property storage quota.');
      Docs.properties = next;
      return this;
    },
  }),
};

// `gzip` y `gunzip` las pone la prueba: comprimen de verdad, y hablan en base64.
const blob = (content, type) => ({ content, type, getBytes: () => ({ content }), getDataAsString: () => content });
const Utilities = {
  newBlob: (data, type = null) => blob(typeof data === 'string' ? data : data.content, type),
  gzip: ({ content }) => blob(gzip(content), 'application/x-gzip'),
  ungzip({ content, type }) {
    if (type !== 'application/x-gzip') throw new Error('Invalid argument');
    return blob(gunzip(content), null);
  },
  base64Encode: ({ content }) => content,
  base64Decode: (content) => ({ content }),
};

// Para mirar cómo queda ------------------------------------------------------------------------

const TINTS = [['italic', '*'], ['bold', '**']];

/** Un párrafo como texto, con las cursivas entre asteriscos y el estilo delante si lo tiene. */
function shown(paragraph) {
  let text = '';
  let look = {};
  const turn = (next) => {
    for (const [key, sign] of TINTS) if (Boolean(look[key]) !== Boolean(next[key])) text += sign;
    look = next;
  };
  for (const letter of paragraph.letters) {
    if (letter.object) { turn({}); text += letter.object; continue; }
    turn(letter);
    text += letter.letter;
  }
  turn({});
  return (paragraph.style.heading === 'NORMAL' ? '' : '# ') + (paragraph instanceof ListItem ? '- ' : '') + text;
}

/** Lo que haya con aspecto de enlace. En un documento con citas no se tiene que notar. */
const blue = () => Docs.paragraphs().flatMap(({ letters }) => letters).filter(({ underline, color }) => underline || color === '#1155cc').map(({ letter }) => letter).join('');

/** A dónde lleva cada enlace, sin lo que añade Kento: `[texto, dirección]`. */
function links(paragraph) {
  const links = [];
  for (const { letter, link } of paragraph.letters) {
    const last = links[links.length - 1];
    if (!link) links.push(null);
    else if (last && last[1] === link) last[0] += letter;
    else links.push([letter, link]);
  }
  return links.filter(Boolean).map(([text, link]) => [text, link.replace(/[#&]kento.*$/, '')]);
}
