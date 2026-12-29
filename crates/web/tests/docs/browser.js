// Un navegador de mentira con dos ventanas, la del panel y la que abre de Kento, para probar lo que
// se dicen. Las páginas y las obras se las pide a un Kento de verdad.
//
// Como en uno de verdad, un mensaje solo llega a la web para la que se mandó, y no se puede pulsar
// lo que está oculto o desactivado. El reloj se adelanta a mano. Que Google deja al panel abrir la
// ventana, y que esta puede escribirle, se comprobó en un documento de verdad.

/** La web de una dirección: lo que va antes del camino. */
const webOf = (address) => /^https?:\/\/[^/]+/.exec(address)[0];

/** Las que no llevan nada dentro. */
const EMPTY = ['base', 'input', 'link', 'meta'];

/** Una etiqueta de una página. */
class Tag {
  constructor() {
    Object.assign(this, { hidden: false, disabled: false, value: '', children: [], handlers: {} });
    this.classList = { toggle() {} };
  }

  /** Todas las que hay dentro. */
  get inside() {
    return this.children.filter((child) => child instanceof Tag).flatMap((child) => [child, ...child.inside]);
  }

  /** Lo que se lee, sin lo que está oculto. */
  get shown() {
    return this.hidden ? '' : this.children.map((child) => child.shown ?? child).filter(Boolean).join(' ');
  }

  set textContent(text) { this.replaceChildren(text); }

  /** Los controles que agrupa, por su nombre. */
  get elements() { return Object.fromEntries(this.inside.filter((tag) => tag.name).map((tag) => [tag.name, tag])); }

  append(...children) {
    for (const child of children) if (child instanceof Tag) child.parent = this;
    this.children.push(...children);
  }

  replaceChildren(...children) {
    this.children = [];
    this.append(...children);
  }

  addEventListener(type, handler) { this.handlers[type] = [...(this.handlers[type] ?? []), handler]; }

  fire(type, event = {}) {
    const handlers = [...(this.handlers[type] ?? []), this[`on${type}`]];
    for (const handler of handlers) handler?.({ target: this, preventDefault() {}, ...event });
  }

  setAttribute(name, value) { this[name] = value; }
  createElement() { return new Tag(); }
  focus() {}
  select() {}

  getElementById(id) { return this.inside.find((tag) => tag.id === id) ?? null; }

  /** Solo sabe buscar por atributos, como `[name=edition]`. */
  querySelectorAll(selector) {
    const wanted = [...selector.matchAll(/\[(\w+)=(\w+)\]/g)];
    if (!wanted.length) throw new Error(`Aquí no se puede buscar «${selector}»`);
    return this.inside.filter((tag) => wanted.every(([, name, value]) => tag[name] === value));
  }

  querySelector(selector) { return this.querySelectorAll(selector)[0] ?? null; }
}

/** Lee el HTML de una página. Entiende el nuestro, y poco más. */
function read(html) {
  const page = new Tag();
  page.body = page;
  let place = page;
  const visible = html.replace(/<!doctype html>|<(style|script|title)\b[^]*?<\/\1>/g, '');
  for (const [, closes, kind, attributes, text] of visible.matchAll(/<(\/?)(\w+)([^>]*)>|([^<]+)/g)) {
    if (text !== undefined) {
      if (text.trim()) place.append(text.trim());
    } else if (closes) {
      place = place.parent;
    } else {
      const tag = new Tag();
      tag.kind = kind;
      for (const [, name, value] of attributes.matchAll(/([\w-]+)(?:="([^"]*)")?/g)) tag[name] = value ?? true;
      if (kind === 'body') page.body = tag;
      place.append(tag);
      if (!EMPTY.includes(kind)) place = tag;
    }
  }
  return page;
}

/** Ejecuta el código de una página, que solo ve lo que hay en `things`. */
function execute(code, things) {
  new Function('things', `with (things) { (function () { 'use strict';${code}\n})(); }`)(things);
}

class Browser {
  /** Abre en un documento el panel que hay en `code`. Con `blocked`, no deja abrir ventanas. */
  constructor(code, { blocked = false } = {}) {
    Object.assign(this, { blocked, origin: 'https://n-a1b2-0lu-script.googleusercontent.com' });
    this.now = 0;
    this.timers = [];
    this.clock = {
      setTimeout: (action, delay, ...args) => {
        const timer = { at: this.now + delay, action: () => action(...args) };
        this.timers.push(timer);
        return timer;
      },
      clearTimeout: (timer) => { this.timers = this.timers.filter((one) => one !== timer); },
    };
    /** Lo que cada web ha dejado en el navegador, que contesta por ella aunque ya no haya nadie. */
    this.workers = {};
    /** Todo lo que las dos ventanas se han dicho. */
    this.messages = [];
    /** Lo que ha llegado al documento. */
    this.saved = [];
    /** Lo que Google tiene por contestar, si va lento. */
    this.pending = [];
    this.slow = false;
    const html = new Function(`${code}; return PANEL;`)();
    this.panel = read(html);
    execute(/<script>([^]*)<\/script>/.exec(html)[1], {
      ...this.clock,
      document: this.panel,
      window: { open: (address) => this.open(address), addEventListener: (type, handler) => this.panel.addEventListener(type, handler) },
      google: { script: { run: this.google() } },
      TextEncoder: class { encode(text) { return text; } },
      TextDecoder: class { decode(text) { return text; } },
      crypto: {
        randomUUID: () => String(this.now),
        subtle: {
          importKey: async (format, key, kind, exportable, uses) => {
            if (format !== 'raw' || kind !== 'AES-GCM' || !uses.includes('decrypt')) throw new Error('NotSupportedError');
            return key;
          },
          decrypt: async ({ name, iv, additionalData }, key, data) => {
            const text = name === 'AES-GCM' ? decrypt([...key], [...iv], additionalData, [...data]) : undefined;
            if (text === undefined) throw new Error('OperationError');
            return text;
          },
        },
      },
    });
  }

  wait(time) {
    const end = this.now + time;
    const due = () => this.timers.filter(({ at }) => at <= end).sort((a, b) => a.at - b.at)[0];
    for (let timer = due(); timer; timer = due()) {
      this.clock.clearTimeout(timer);
      this.now = timer.at;
      timer.action();
    }
    this.now = end;
  }

  /** Lo que hace el documento cuando el panel se lo pide. */
  google() {
    const answers = {
      readPanel: () => ({ edition: 'apa7', works: [] }),
      saveWorks: (text) => {
        this.saved.push(JSON.parse(text).works.map(({ title }) => title));
        const works = JSON.parse(text).works.map(({ title }) => ({ code: title, title, names: 'Paz', authors: 'Paz', year: '2020' }));
        return { edition: 'apa7', works };
      },
      updateDocument: () => ({ edition: 'apa7', cited: 0, notes: [] }),
    };
    const run = (done) => Object.fromEntries(Object.entries(answers).map(([name, answer]) => [name, (...args) => {
      this.pending.push(() => done(answer(...args)));
      if (!this.slow) this.answer();
    }]));
    return { withSuccessHandler: (done) => ({ withFailureHandler: () => run(done) }) };
  }

  /** Google contesta a todo lo que tenía pendiente. */
  answer() {
    this.slow = false;
    for (const answer of this.pending.splice(0)) answer();
  }

  /**
   * Lo que contesta quien atiende en esa dirección: el estado y el contenido. Sin nadie, cero. `from`
   * es de dónde viene la petición, como lo dicen los navegadores.
   */
  http(address, from) { return JSON.parse(kento(address, from)); }

  load(address, from) {
    const worker = this.workers[webOf(address)];
    return worker ? worker() : this.http(address, from);
  }

  /** Un mensaje llega un instante después, y solo si la página está en la web para la que es. */
  async send(page, web, data, target, event) {
    await null;
    this.messages.push(data);
    if (target === '*' || target === web) page.fire('message', { data, ...event });
  }

  /** Abre una ventana. Quien la abrió, si fue alguien, recibe con qué manejarla. */
  open(address, opener = this.panel, web = this.origin) {
    if (this.blocked) return null;
    /** La web de la ventana que se abrió la última vez. */
    this.site = webOf(address);
    const origin = this.site;
    const [status, html] = this.load(address, 'cross-site');
    const page = read(status ? html : '');
    const back = opener && { postMessage: (data, target) => this.send(opener, web, data, target, { origin, source: handle }) };
    const handle = { closed: false, close: () => { handle.closed = true; } };
    Object.assign(this, { handle, kento: page });
    /** Lo que ve la ventana. Si se cierra la que la abrió, `opener` pasa a ser `null`. */
    this.inside = {
      ...this.clock,
      document: page,
      addEventListener: (type, handler) => page.addEventListener(type, handler),
      opener: back,
      fetch: async (path) => {
        const [answered, text] = this.load(origin + path, 'same-origin');
        if (!answered) throw new TypeError('Failed to fetch');
        return { json: async () => JSON.parse(text) };
      },
    };
    const script = /<script type="module" src="([^"]+)">/.exec(html)?.[1];
    if (script) execute(this.load(origin + script, 'same-origin')[1], this.inside);
    return handle;
  }

  /** Pulsa un botón, si se puede. La página se entera de las dos maneras. */
  press(page, name) {
    page.fire('pointerdown');
    const button = page.getElementById(name) ?? page.querySelector(`[name=${name}]`);
    for (let tag = button; tag; tag = tag.parent) if (tag.hidden || tag.disabled) return false;
    if (!button) return false;
    button.fire('click');
    return true;
  }
}
