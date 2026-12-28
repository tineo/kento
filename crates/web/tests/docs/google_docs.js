// Un Google Docs de mentira, para probar el panel sin una cuenta de Google.
//
// Tiene solo lo que usa el panel, con las firmas de la documentación de Apps Script, y es más
// estricto que el de verdad: ante cualquier duda, falla. Imita además lo que suele dar problemas:
//
// - lo que se escribe hereda el formato y el enlace de la letra de al lado;
// - un enlace se pone azul y subrayado;
// - un párrafo nuevo hereda el estilo del anterior;
// - el último párrafo de una sección no se puede quitar;
// - una propiedad del documento no pasa de 9 KB, ni todas juntas de 500 KB.

const enumeration = (...names) => Object.freeze(Object.fromEntries(names.map((name) => [name, Object.freeze({ toString: () => name })])));

const ElementType = enumeration(
  'BODY_SECTION', 'FOOTNOTE', 'FOOTNOTE_SECTION', 'INLINE_IMAGE', 'LIST_ITEM', 'PARAGRAPH', 'TABLE',
  'TABLE_CELL', 'TABLE_OF_CONTENTS', 'TABLE_ROW', 'TEXT',
);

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
    if (child.copied && child.letters.some(({ object }) => object)) throw new Error('No se puede insertar una copia con imágenes o notas');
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
  insertParagraph(index, added) {
    check('insertParagraph', arguments, ['integer', 'string'], ['integer', 'paragraph']);
    return this.insert(index, typeof added === 'string' ? this.fresh(added, this.children[index - 1]) : added);
  }
  appendParagraph(added) {
    check('appendParagraph', arguments, ['string'], ['paragraph']);
    return this.adopt(typeof added === 'string' ? this.fresh(added, this.children[this.children.length - 1]) : added, this.children.length);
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
  fresh(text, before) {
    const paragraph = new Paragraph(text);
    if (before instanceof Paragraph) {
      const { letter, object, ...look } = before.letters[0] || NO_LOOK;
      paragraph.style = { ...before.style };
      paragraph.letters.forEach((letter) => Object.assign(letter, look));
    }
    return paragraph;
  }
}

const NO_LOOK = {
  link: null, color: null, underline: null, bold: null, italic: null, font: null, size: null,
};

class Paragraph extends Container {
  /** Con «|» donde está el cursor y «#» donde haya una imagen. */
  constructor(text, type = ElementType.PARAGRAPH) {
    super(type, []);
    this.style = { heading: 'NORMAL', alignment: null, start: null, first: null, end: null, spacing: null };
    this.letters = [...text].map((letter) => ({ letter, ...NO_LOOK }));
  }
  /** Los trozos de texto que separan las imágenes, que son los hijos de verdad. */
  pieces() {
    const pieces = [];
    this.letters.forEach(({ object }, i) => {
      if (object) pieces.push(object);
      else if (typeof pieces[pieces.length - 1] === 'object' && pieces[pieces.length - 1].from !== undefined) pieces[pieces.length - 1].to = i + 1;
      else pieces.push({ from: i, to: i + 1 });
    });
    return pieces;
  }
  editAsText() { check('editAsText', arguments, []); return new Text(this); }
  setText(text) {
    check('setText', arguments, ['string']);
    const { letter, object, ...look } = this.letters[0] || NO_LOOK;
    this.letters = [...unit(text)].map((unit) => ({ letter: unit, ...NO_LOOK, ...look }));
  }
  appendText(text) {
    check('appendText', arguments, ['string']);
    return new Text(this).write(this.letters.length, text);
  }
  clear() { check('clear', arguments, []); this.letters = []; return this; }
  copy() {
    check('copy', arguments, []);
    const copy = new this.constructor('');
    copy.style = { ...this.style };
    copy.copied = true;
    copy.letters = this.letters.map((letter) => ({ ...letter }));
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
    for (const key of ['alignment', 'start', 'first', 'end', 'spacing']) this.style[key] = null;
    return this.styled('setHeading', arguments, 'enum', 'heading');
  }
  setAlignment() { return this.styled('setAlignment', arguments, 'enum', 'alignment'); }
  setIndentStart() { return this.styled('setIndentStart', arguments, 'number', 'start'); }
  setIndentFirstLine() { return this.styled('setIndentFirstLine', arguments, 'number', 'first'); }
  setIndentEnd() { return this.styled('setIndentEnd', arguments, 'number', 'end'); }
  setLineSpacing() { return this.styled('setLineSpacing', arguments, 'number', 'spacing'); }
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
  read(name, args, key) { check(name, args, ['integer']); return this.at(args[0])[key]; }
  getLinkUrl() { return this.read('getLinkUrl', arguments, 'link'); }
  getForegroundColor() { return this.read('getForegroundColor', arguments, 'color'); }
  getFontFamily() { return this.read('getFontFamily', arguments, 'font'); }
  getFontSize() { return this.read('getFontSize', arguments, 'size'); }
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
    const look = link ? { link, color: '#1155cc', underline: true } : { link: null };
    return this.set('setLinkUrl', arguments, 'string?', look);
  }
  setForegroundColor(start, end, color) { return this.set('setForegroundColor', arguments, 'string', { color }); }
  setUnderline(start, end, underline) { return this.set('setUnderline', arguments, 'boolean', { underline }); }
  setBold(start, end, bold) { return this.set('setBold', arguments, 'boolean', { bold }); }
  setItalic(start, end, italic) { return this.set('setItalic', arguments, 'boolean', { italic }); }
  setFontFamily(start, end, font) { return this.set('setFontFamily', arguments, 'string', { font }); }
  setFontSize(start, end, size) { return this.set('setFontSize', arguments, 'number', { size }); }
  insertText(offset, text) {
    check('insertText', arguments, ['integer', 'string']);
    return this.write(this.parent.letters.indexOf(this.at(offset)), text);
  }
  write(position, text) {
    const { letters } = this.parent;
    const { letter, object, ...look } = letters.slice(0, position).filter(({ object }) => !object).pop() || letters[position] || NO_LOOK;
    letters.splice(position, 0, ...unit(text).map((unit) => ({ letter: unit, ...NO_LOOK, ...look })));
    return this;
  }
  deleteText(start, end) {
    check('deleteText', arguments, ['integer', 'integer']);
    const gone = new Set(this.letters.slice(start, end + 1));
    if (start > end || gone.size !== end - start + 1) throw new Error(`deleteText: de ${start} a ${end}`);
    if (gone.size === this.letters.length) throw new Error('Dejaría el párrafo sin texto');
    this.parent.letters = this.parent.letters.filter((letter) => !gone.has(letter));
    return this;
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
const p = (text, style) => Object.assign(new Paragraph(text), { style: { ...new Paragraph('').style, ...style } });

/** Los documentos de prueba se abren por aquí. */
const Docs = {
  tabs: [],
  cursor: null,
  properties: {},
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
      paragraph.letters = paragraph.letters.filter((letter) => !letters.includes(letter));
      this.put(paragraph, at);
      return;
    }
  },
  clickAfter(text) {
    const paragraph = this.paragraphs().find((paragraph) => paragraph.editAsText().getText().includes(text));
    this.put(paragraph, paragraph.editAsText().getText().indexOf(text) + text.length);
  },
  /** Borra un texto, como quien lo selecciona y pulsa suprimir. */
  erase(text) {
    const paragraph = this.paragraphs().find((paragraph) => paragraph.editAsText().getText().includes(text));
    const gone = paragraph.editAsText().letters.splice(paragraph.editAsText().getText().indexOf(text), text.length);
    paragraph.letters = paragraph.letters.filter((letter) => !gone.includes(letter));
  },
  /** Escribe detrás de un texto, con el mismo aspecto y el mismo enlace. */
  type(after, text) {
    this.clickAfter(after);
    const paragraph = this.cursor.getElement().parent;
    new Text(paragraph).write(this.cursor.getSurroundingTextOffset(), text);
  },
  /** Desde aquí, escribir es un error. */
  freeze() {
    const stop = () => { throw new Error('No había nada que escribir'); };
    for (const name of ['write', 'set', 'deleteText']) Text.prototype[name] = stop;
    for (const name of ['setText', 'clear', 'removeFromParent', 'styled']) Paragraph.prototype[name] = stop;
    Container.prototype.adopt = stop;
  },
  put(paragraph, offset) {
    this.cursor = {
      getElement: () => (paragraph.letters.length ? new Text(paragraph) : paragraph),
      getSurroundingTextOffset: () => offset,
    };
  },
  paragraphs() {
    const inside = (element) => (element instanceof Paragraph ? [element] : (element.children || []).flatMap(inside));
    const visit = (tab) => [...inside(tab.body), ...tab.footnotes.flatMap(({ contents }) => inside(contents)), ...tab.children.flatMap(visit)];
    return this.tabs.flatMap(visit);
  },
};

const DocumentApp = {
  ElementType,
  ParagraphHeading: enumeration('NORMAL', 'HEADING1'),
  HorizontalAlignment: enumeration('LEFT'),
  getActiveDocument: () => ({
    getCursor: () => Docs.cursor,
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
