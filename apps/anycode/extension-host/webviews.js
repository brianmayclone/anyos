// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//
// Pages of extensions. A page is shown by anyOS Studio, in a tab or in the side
// bar. Here is what the extension sees of it.
//
// Every page has an address of its own, https://page<n>.invalid/. No such
// host can exist, so nothing asked of it ever goes to a network: anyOS Studio
// answers from the folders that the extension allowed.

const path = require('path');
const t = require('./types.js');

/** JSON has no bytes. The other end is in `src/ui/web_page.js`. */
function pack(value) {
  if (value === null || typeof value !== 'object') return value;
  if (typeof value.toJSON === 'function' && !Buffer.isBuffer(value)) return pack(value.toJSON());
  if (value instanceof ArrayBuffer) return { $bytes: Buffer.from(value).toString('base64'), $kind: 'ArrayBuffer' };
  if (ArrayBuffer.isView(value)) {
    const kind = Buffer.isBuffer(value) ? 'Uint8Array' : value.constructor.name;
    return { $bytes: Buffer.from(value.buffer, value.byteOffset, value.byteLength).toString('base64'), $kind: kind };
  }
  if (Array.isArray(value)) return value.map((v) => pack(v));
  return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, pack(v)]));
}

function unpack(value) {
  if (value === null || typeof value !== 'object') return value;
  if (Array.isArray(value)) return value.map(unpack);
  if (typeof value.$bytes === 'string') {
    // A copy, because the memory of a small buffer is shared.
    const bytes = new Uint8Array(Buffer.from(value.$bytes, 'base64')).buffer;
    if (value.$kind === 'ArrayBuffer') return bytes;
    const View = { Int8Array, Uint8Array, Uint8ClampedArray, Int16Array, Uint16Array, Int32Array, Uint32Array, Float32Array, Float64Array, DataView }[value.$kind];
    return View ? new View(bytes) : new Uint8Array(bytes);
  }
  return Object.fromEntries(Object.entries(value).map(([k, v]) => [k, unpack(v)]));
}

class Page {
  constructor(pages, extension, kind, name, options = {}) {
    this.pages = pages;
    this.extension = extension;
    this.kind = kind;
    this.name = name;
    this.id = `page${++pages.count}`;
    this.settings = options;
    this.text = '';
    this.said = '';
    this.visible = false;
    this.active = false;
    this.gone = false;
    this.received = new t.EventEmitter();
    this.disposed = new t.EventEmitter();
    this.changed = new t.EventEmitter();
    this.webview = this.surface();
    pages.all.set(this.id, this);
  }

  tell(what, more) {
    this.pages.host.connection.notify(`anycode/page${what}`, { id: this.id, ...more });
  }

  /** Folders whose files the page may read. */
  get roots() {
    const { localResourceRoots } = this.settings;
    const folders = localResourceRoots
      ? localResourceRoots.filter((u) => u.scheme === 'file').map((u) => u.fsPath)
      : [this.extension.folder, ...this.pages.host.folders.map((f) => f.uri.fsPath)];
    return folders.map((f) => path.resolve(f));
  }

  load() {
    this.said = this.text;
    this.tell('Load', { html: this.text, scripts: !!this.settings.enableScripts, roots: this.roots });
  }

  surface() {
    const page = this;
    return {
      get html() {
        return page.text;
      },
      set html(value) {
        if (page.gone) throw new Error('Webview is disposed');
        const text = String(value);
        // The same text again does not start the page anew.
        if (page.said && text === page.said) return;
        page.text = text;
        page.load();
      },
      get options() {
        return page.settings;
      },
      set options(value) {
        const before = JSON.stringify([!!page.settings.enableScripts, page.roots]);
        page.settings = { ...page.settings, enableScripts: undefined, localResourceRoots: undefined, ...value };
        if (page.text && JSON.stringify([!!page.settings.enableScripts, page.roots]) !== before) page.load();
      },
      cspSource: `https://${page.id}.invalid`,
      asWebviewUri: (uri) => (uri.scheme === 'file' ? new t.Uri('https', `${page.id}.invalid`, uri.path, uri.query, uri.fragment) : uri),
      onDidReceiveMessage: page.received.event,
      async postMessage(message) {
        if (page.gone) return false;
        page.tell('Post', { message: pack(message) ?? null });
        return page.visible;
      },
    };
  }

  look(visible, active) {
    if (this.gone || (this.visible === visible && this.active === active)) return;
    this.visible = visible;
    this.active = active;
    this.changed.fire();
  }

  /** `told`: anyOS Studio has closed it already. */
  close(told) {
    if (this.gone) return;
    this.gone = true;
    this.visible = this.active = false;
    this.pages.all.delete(this.id);
    if (!told) this.tell('Close');
    this.disposed.fire();
  }
}

class WebViews {
  constructor(host) {
    this.host = host;
    this.count = 0;
    this.all = new Map();
    /** Those who fill views in the side bar, by the name of the view. */
    this.providers = new Map();
    this.shown = new Map();
  }

  listen(on) {
    const to = (name, run) => on(`anycode/page${name}`, (params) => {
      const page = this.all.get(params.id);
      return page && run(page, params);
    });
    to('Message', (page, { message }) => page.received.fire(unpack(message)));
    to('Look', (page, { visible, active }) => {
      page.look(visible, active);
      this.host.seen();
    });
    to('Closed', (page) => {
      page.close(true);
      this.host.seen();
    });
    to('Link', (page, { address }) => this.follow(page, address));
  }

  /** Whether a page lies in front of the text in the main editor. */
  covers() {
    return [...this.all.values()].some((p) => p.kind === 'panel' && !p.beside && p.visible);
  }

  follow(page, address) {
    const link = /^command:([^?]+)(?:\?(.*))?$/s.exec(address);
    if (!link) {
      if (/^(https?|mailto):/.test(address)) this.host.connection.notify('window/showDocument', { uri: address, external: true });
      return undefined;
    }
    const allowed = page.settings.enableCommandUris;
    const name = decodeURIComponent(link[1]);
    if (allowed !== true && !(Array.isArray(allowed) && allowed.includes(name))) return undefined;
    return this.host.execute(name, ...(link[2] ? [JSON.parse(decodeURIComponent(link[2]))].flat() : []));
  }

  panel(...what) {
    return this.make(...what).api;
  }

  /** `about`: what anyOS Studio has to know besides. */
  make(extension, type, title, place, options = {}, about = {}) {
    const page = new Page(this, extension, 'panel', type, options);
    const where = typeof place === 'object' && place ? place : { viewColumn: place };
    // There is one editor beside the main one.
    const beside = where.viewColumn === -2 || where.viewColumn > 1;
    const column = beside ? 2 : 1;
    page.beside = beside;
    let label = String(title ?? '');
    let icon;
    const states = new t.EventEmitter();
    const api = {
      viewType: type,
      webview: page.webview,
      options,
      get title() {
        return label;
      },
      set title(value) {
        label = String(value);
        page.tell('Title', { title: label });
      },
      get iconPath() {
        return icon;
      },
      set iconPath(value) {
        icon = value;
      },
      get viewColumn() {
        return page.gone ? undefined : column;
      },
      get visible() {
        return page.visible;
      },
      get active() {
        return page.active;
      },
      onDidChangeViewState: states.event,
      onDidDispose: page.disposed.event,
      reveal(to, preserveFocus) {
        page.tell('Reveal', { focus: !preserveFocus });
      },
      dispose: () => page.close(),
    };
    page.changed.event(() => states.fire({ webviewPanel: api }));
    page.visible = true;
    page.active = !where.preserveFocus;
    page.tell('Open', { title: label, focus: !where.preserveFocus, beside, ...about });
    this.host.seen();
    return { page, api };
  }

  provide(extension, name, provider) {
    if (this.providers.has(name)) throw new Error(`The view ${name} has a provider already`);
    this.providers.set(name, { extension, provider });
    if (this.wanted === name) this.look(name, true).catch((error) => this.host.log(String(error?.stack ?? error)));
    return new t.Disposable(() => {
      this.providers.delete(name);
      this.shown.get(name)?.page.close();
    });
  }

  /** The user looks at a view of the side bar, or no longer. */
  async look(name, visible) {
    this.wanted = visible ? name : undefined;
    const open = this.shown.get(name);
    if (open) {
      if (visible) open.page.tell('Reveal', { view: name });
      open.page.look(visible, visible);
      return;
    }
    const found = visible && this.providers.get(name);
    if (!found) return;
    const about = this.host.views.of(name).about;
    const page = new Page(this, found.extension, 'view', name);
    page.visible = page.active = true;
    page.tell('Open', { view: name });
    let title = about?.name;
    let description;
    let badge;
    const { host } = this;
    const api = {
      viewType: name,
      webview: page.webview,
      get title() {
        return title;
      },
      set title(value) {
        title = value;
        host.views.of(name).title = value;
        host.views.changed();
      },
      get description() {
        return description;
      },
      set description(value) {
        description = value;
      },
      get badge() {
        return badge;
      },
      set badge(value) {
        badge = value;
      },
      get visible() {
        return page.visible;
      },
      onDidDispose: page.disposed.event,
      onDidChangeVisibility: page.changed.event,
      show: () => host.connection.notify('anycode/viewFocus', { id: name }),
    };
    this.shown.set(name, { page, api });
    page.disposed.event(() => this.shown.delete(name));
    try {
      await found.provider.resolveWebviewView(api, { state: undefined }, new t.CancellationTokenSource().token);
    } catch (error) {
      page.close();
      throw error;
    }
  }
}

module.exports = { WebViews, pack, unpack };
