// Side views of extensions: which ones exist, their rows, tools and menus.
'use strict';
const path = require('node:path');
const t = require('./types.js');

/** A view shows at most this many rows. */
const MOST = 3000;

// ── Conditions ──

/** Evaluates a `when` clause such as `view == a && !(b =~ /c/)`. */
function when(clause, value) {
  if (!clause) return true;
  const tokens = [];
  const sign = /\s*(?:(\|\||&&|===?|!==?|=~|<=|>=|<|>|!|\(|\))|'([^']*)'|(\/(?:[^/\\]|\\.)+\/[a-z]*)|([^\s()!=<>&|']+))/y;
  while (sign.lastIndex < clause.trimEnd().length) {
    const at = sign.lastIndex;
    const m = sign.exec(clause);
    if (!m) throw new Error(`unclear condition near ${clause.slice(at)}`);
    tokens.push(m[1] ? { sign: m[1] } : m[2] !== undefined ? { text: m[2] } : m[3] ? { pattern: m[3] } : { word: m[4] });
  }
  let i = 0;
  const next = (s) => tokens[i]?.sign === s && ++i;
  // The right side is a value, not the name of one.
  const literal = () => {
    const token = tokens[i++] ?? {};
    return token.text ?? token.pattern ?? token.word ?? '';
  };
  const plain = (v) => (v === undefined || v === null ? '' : String(v));
  const single = () => {
    if (next('!')) return !single();
    if (next('(')) {
      const inner = any();
      next(')');
      return inner;
    }
    const token = tokens[i++] ?? {};
    const name = token.word ?? token.text ?? token.pattern;
    if (name === undefined) throw new Error(`unclear condition ${clause}`);
    const left = name === 'true' ? true : name === 'false' ? false : value(name);
    const op = tokens[i];
    if (op?.word === 'in' || (op?.word === 'not' && tokens[i + 1]?.word === 'in')) {
      i += op.word === 'in' ? 1 : 2;
      const all = value(literal());
      const has = Array.isArray(all) ? all.includes(left) : !!all && typeof all === 'object' && Object.hasOwn(all, plain(left));
      return has === (op.word === 'in');
    }
    if (!op?.sign || ['&&', '||', ')'].includes(op.sign)) return !!left;
    i++;
    const right = literal();
    switch (op.sign) {
      case '==': case '===': return right === 'true' ? left === true || left === 'true' : right === 'false' ? !left || left === 'false' : plain(left) === right;
      case '!=': case '!==': return right === 'true' ? !(left === true || left === 'true') : right === 'false' ? !!left && left !== 'false' : plain(left) !== right;
      case '=~': {
        const [, source, flags] = /^\/(.*)\/([a-z]*)$/.exec(right) ?? [null, right, ''];
        return new RegExp(source, flags.replace(/[gy]/g, '')).test(plain(left));
      }
      case '<': return Number(left) < Number(right);
      case '>': return Number(left) > Number(right);
      case '<=': return Number(left) <= Number(right);
      case '>=': return Number(left) >= Number(right);
      default: throw new Error(`unclear condition ${clause}`);
    }
  };
  const both = () => {
    let good = single();
    while (next('&&')) good = single() && good;
    return good;
  };
  const any = () => {
    let good = both();
    while (next('||')) good = both() || good;
    return good;
  };
  return any();
}

/** The names of our own pictures for those that extensions use. */
const PICTURES = {
  add: 'plus', archive: 'archive', beaker: 'flask', bell: 'bell', book: 'book', bookmark: 'bookmark', bug: 'bug', calendar: 'calendar',
  check: 'check', checklist: 'list-check', 'chevron-down': 'chevron-down', 'chevron-right': 'chevron-right', 'chevron-up': 'chevron-up',
  'circle-filled': 'point', 'circle-outline': 'circle', 'circle-slash': 'ban', clippy: 'clipboard', close: 'x', cloud: 'cloud',
  'cloud-download': 'cloud-download', code: 'code', 'collapse-all': 'fold', comment: 'message', copy: 'copy', database: 'database',
  debug: 'bug', 'debug-restart': 'refresh', 'debug-start': 'player-play', 'debug-stop': 'player-stop', diff: 'file-diff', discard: 'arrow-back-up',
  edit: 'pencil', ellipsis: 'dots', error: 'circle-x', 'expand-all': 'arrows-vertical', extensions: 'puzzle', eye: 'eye', 'eye-closed': 'eye-off',
  file: 'file', 'file-code': 'file-code', 'file-directory': 'folder', 'file-text': 'file-text', files: 'files', filter: 'filter', flame: 'flame', folder: 'folder',
  'folder-opened': 'folder-open', gear: 'settings', 'git-branch': 'git-branch', 'git-commit': 'git-commit', 'git-merge': 'git-merge',
  'git-pull-request': 'git-pull-request', globe: 'world', 'go-to-file': 'file-arrow-right', graph: 'chart-bar', history: 'history', home: 'home', info: 'info-circle', issues: 'alert-circle',
  json: 'braces', key: 'key', library: 'books', lightbulb: 'bulb', link: 'link', 'link-external': 'external-link', 'list-flat': 'list', 'list-tree': 'list-tree', 'list-unordered': 'list',
  loading: 'loader', location: 'map-pin', lock: 'lock', mail: 'mail', milestone: 'flag', package: 'package', pass: 'circle-check', person: 'user', pin: 'pin', play: 'player-play',
  plug: 'plug', preview: 'eye', project: 'layout-kanban', question: 'help', refresh: 'refresh', regex: 'regex', remove: 'minus', repo: 'book-2', 'repo-forked': 'git-fork', rocket: 'rocket', run: 'player-play',
  save: 'device-floppy', search: 'search', server: 'server', settings: 'settings', 'settings-gear': 'settings', shield: 'shield', star: 'star', 'star-empty': 'star', 'star-full': 'star',
  'symbol-class': 'box', 'symbol-constant': 'letter-c', 'symbol-field': 'tag', 'symbol-file': 'file', 'symbol-folder': 'folder', 'symbol-function': 'function', 'symbol-interface': 'plug-connected',
  'symbol-method': 'function', 'symbol-misc': 'tag', 'symbol-module': 'package', 'symbol-namespace': 'braces', 'symbol-property': 'tool', 'symbol-structure': 'box', 'symbol-variable': 'variable',
  sync: 'refresh', table: 'table', tag: 'tag', terminal: 'terminal-2', testing: 'flask', tools: 'tools', trash: 'trash', unlock: 'lock-open', verified: 'rosette-discount-check', vm: 'device-desktop',
  warning: 'alert-triangle', watch: 'eye', wrench: 'tool', 'x': 'x',
};

/** A picture for anyOS Studio: `name` is one of ours, `path` a file. */
function picture(icon, folder, dark) {
  if (!icon) return undefined;
  if (typeof icon === 'string' || icon instanceof t.Uri) {
    const id = /^\$\(([\w-]+)(~spin)?\)$/.exec(icon)?.[1];
    if (id) return PICTURES[id] && { name: PICTURES[id] };
    const file = typeof icon === 'string' ? icon : icon.scheme === 'file' ? icon.fsPath : '';
    return file ? { path: path.resolve(folder, file) } : undefined;
  }
  if (icon.id) {
    const kind = /(error|warning|passed|green|red|yellow|orange|blue)/i.exec(icon.color?.id ?? '')?.[1]?.toLowerCase();
    return PICTURES[icon.id] && { name: PICTURES[icon.id], kind };
  }
  return picture(dark ? icon.dark : icon.light, folder, dark);
}

const words = (text) => String(text ?? '').replace(/\$\([\w-]+(~spin)?\)\s*/g, '').replace(/\s+/g, ' ').trim();

// ── One view ──

class View {
  constructor(views, id, about) {
    this.views = views;
    this.id = id;
    /** What the manifest says: name, group, extension, when. */
    this.about = about;
    this.shown = false;
    this.opened = new Map();
    this.nodes = new Map();
    this.numbers = new Map();
    this.roots = undefined;
    this.selection = [];
    this.title = undefined;
    this.description = undefined;
    this.message = undefined;
    this.provider = undefined;
    this.work = Promise.resolve();
    this.stale = new Set();
    this.events = Object.fromEntries(['expand', 'collapse', 'selection', 'visible', 'checked', 'active'].map((n) => [n, new t.EventEmitter()]));
  }

  get host() {
    return this.views.host;
  }

  get folder() {
    return this.extension?.folder ?? this.about?.extension.folder ?? '/';
  }

  attach(extension, provider) {
    this.extension = extension;
    this.provider = provider;
    this.listening?.dispose?.();
    this.listening = provider.onDidChangeTreeData?.((what) => this.changed(what));
    this.roots = undefined;
    this.changed();
  }

  detach() {
    this.listening?.dispose?.();
    this.provider = this.listening = this.roots = undefined;
    this.nodes.clear();
    this.tell();
  }

  /** Reads an element again, or everything. Nothing is read while nobody looks. */
  changed(what) {
    for (const element of [what ?? null].flat()) this.stale.add(element);
    if (this.shown) this.read();
  }

  read() {
    this.work = this.work.then(async () => {
      const stale = [...this.stale];
      this.stale.clear();
      if (!this.provider) return;
      if (!this.roots || stale.includes(null)) {
        this.roots = await this.children(undefined);
      } else {
        for (const element of stale) {
          const node = [...this.nodes.values()].find((n) => n.element === element);
          if (!node) continue;
          node.item = await this.provider.getTreeItem(element);
          node.children = undefined;
          await this.fill(node);
        }
      }
      this.sweep();
      this.tell();
    }).catch((error) => {
      this.host.log(`${this.about?.name ?? this.id}: ${error?.stack ?? error}`);
      this.failed = String(error?.message ?? error);
      this.tell();
    });
    return this.work;
  }

  async children(parent) {
    this.failed = undefined;
    const elements = (await this.provider.getChildren(parent?.element)) ?? [];
    const seen = new Map();
    const made = await Promise.all(elements.slice(0, MOST).map(async (element) => ({ element, item: await this.provider.getTreeItem(element) })));
    return Promise.all(made.filter((n) => n.item).map(async (node) => {
      // An entry is the same one after reading again if its place and name are.
      let key = node.item.id ? `#${node.item.id}` : `${parent?.key ?? ''}/${this.label(node.item)}`;
      const again = seen.get(key) ?? 0;
      seen.set(key, again + 1);
      if (again) key += `:${again}`;
      node.key = key;
      node.parent = parent;
      node.number = this.numbers.get(key) ?? this.numbers.size + 1;
      this.numbers.set(key, node.number);
      this.nodes.set(node.number, node);
      await this.fill(node);
      return node;
    }));
  }

  isOpen(node) {
    const { collapsibleState: state = 0 } = node.item;
    return state !== 0 && (this.opened.get(node.key) ?? state === 2);
  }

  async fill(node) {
    if (this.isOpen(node) && !node.children) node.children = await this.children(node);
  }

  /** Forgets entries that are gone. */
  sweep() {
    this.nodes.clear();
    const walk = (list) => list?.forEach((n) => (this.nodes.set(n.number, n), walk(n.children)));
    walk(this.roots);
  }

  label(item) {
    const label = typeof item.label === 'object' ? item.label?.label : item.label;
    return label || (item.resourceUri ? path.basename(item.resourceUri.path) : '');
  }

  row(node, depth) {
    const { item } = node;
    const uri = item.resourceUri;
    const theme = item.iconPath?.id;
    const own = theme === 'file' || theme === 'folder' ? undefined : picture(item.iconPath, this.folder, this.host.dark);
    const detail = item.description === true && uri ? this.host.relative(path.dirname(uri.fsPath)) : item.description;
    const check = typeof item.checkboxState === 'object' ? item.checkboxState.state : item.checkboxState;
    return {
      node: node.number,
      depth,
      text: words(this.label(item)),
      detail: detail && detail !== true ? words(detail) : undefined,
      state: item.collapsibleState ? (this.isOpen(node) ? 2 : 1) : 0,
      icon: check !== undefined ? { name: check ? 'square-check' : 'square' } : own,
      file: !own && uri && (theme || !item.iconPath) ? { name: path.basename(uri.path), folder: theme === 'folder' || (theme !== 'file' && !!item.collapsibleState) } : undefined,
      menu: this.views.menu('view/item/context', { view: this.id, viewItem: item.contextValue ?? '' }),
    };
  }

  /** Everything anyOS Studio shows of this view. */
  tell(select) {
    if (!this.shown) return;
    clearTimeout(this.timer);
    this.select = select ?? this.select;
    this.timer = setTimeout(() => {
      const rows = [];
      const walk = (list, depth) => {
        for (const node of list ?? []) {
          if (rows.length >= MOST) return;
          rows.push(this.row(node, depth));
          if (this.isOpen(node)) walk(node.children, depth + 1);
        }
      };
      walk(this.roots, 0);
      const tools = this.views.menu('view/title', { view: this.id }).slice(0, 12);
      const all = {
        id: this.id,
        ready: !!this.roots || !!this.failed,
        message: words(typeof this.message === 'object' ? this.message?.value : this.message) || this.failed,
        welcome: rows.length ? [] : this.views.welcome(this.id),
        tools,
        rows,
        select: this.select,
      };
      this.select = undefined;
      const told = JSON.stringify(all);
      if (told === this.told) return;
      this.told = told;
      this.host.connection.notify('anycode/viewRows', all);
    }, 20);
  }

  show(shown) {
    if (this.shown === shown) return;
    this.shown = shown;
    this.events.visible.fire({ visible: shown });
    if (!shown) return;
    this.told = undefined;
    if (this.provider && (!this.roots || this.stale.size)) this.read();
    else this.tell();
  }

  async open(number, open) {
    const node = this.nodes.get(number);
    if (!node) return;
    this.opened.set(node.key, open);
    this.work = this.work.then(() => this.fill(node)).catch((error) => this.host.log(String(error?.stack ?? error)));
    await this.work;
    this.sweep();
    this.tell();
    this.events[open ? 'expand' : 'collapse'].fire({ element: node.element });
  }

  async choose(number, run) {
    const node = this.nodes.get(number);
    if (!node) return;
    this.selection = [node.element];
    this.events.selection.fire({ selection: this.selection });
    this.events.active.fire({ activeItem: node.element });
    if (!run) return;
    const { item } = node;
    if (item.checkboxState !== undefined) {
      const before = typeof item.checkboxState === 'object' ? item.checkboxState.state : item.checkboxState;
      const state = before ? 0 : 1;
      item.checkboxState = typeof item.checkboxState === 'object' ? { ...item.checkboxState, state } : state;
      this.tell();
      this.events.checked.fire({ items: [[node.element, state]] });
      return;
    }
    if (!item.command && this.provider.resolveTreeItem) {
      node.item = (await this.provider.resolveTreeItem(item, node.element, new t.CancellationTokenSource().token)) ?? item;
    }
    const { command } = node.item;
    if (command) await this.host.execute(command.command, ...(command.arguments ?? []));
  }

  async reveal(element, options = {}) {
    if (options.focus) this.host.connection.notify('anycode/viewFocus', { id: this.id });
    await this.work;
    if (!this.provider) return;
    if (!this.roots) await this.read();
    // From the element up to the top, then down again.
    const chain = [element];
    while (this.provider.getParent && chain.length < 100) {
      const parent = await this.provider.getParent(chain[0]);
      if (!parent) break;
      chain.unshift(parent);
    }
    let list = this.roots;
    let node;
    for (const [i, wanted] of chain.entries()) {
      const name = this.label((await this.provider.getTreeItem(wanted)) ?? {});
      node = list?.find((n) => n.element === wanted) ?? list?.find((n) => this.label(n.item) === name);
      if (!node) return;
      if (i < chain.length - 1 || options.expand) {
        if (node.item.collapsibleState) this.opened.set(node.key, true);
        await this.fill(node);
      }
      list = node.children;
    }
    this.sweep();
    this.tell(options.select === false ? undefined : node.number);
  }

  /** The object that an extension gets from createTreeView. */
  api() {
    const view = this;
    const field = (name) => ({
      get: () => view[name],
      set: (value) => {
        view[name] = value;
        if (name === 'title') view.views.changed();
        view.tell();
      },
    });
    const api = {
      onDidExpandElement: view.events.expand.event,
      onDidCollapseElement: view.events.collapse.event,
      onDidChangeSelection: view.events.selection.event,
      onDidChangeVisibility: view.events.visible.event,
      onDidChangeCheckboxState: view.events.checked.event,
      onDidChangeActiveItem: view.events.active.event,
      get selection() {
        return view.selection;
      },
      get activeItem() {
        return view.selection[0];
      },
      get visible() {
        return view.shown;
      },
      badge: undefined,
      reveal: (element, options) => view.reveal(element, options),
      dispose: () => view.detach(),
    };
    return Object.defineProperties(api, { title: field('title'), description: field('description'), message: field('message') });
  }
}

// ── All views ──

class Views {
  constructor(host) {
    this.host = host;
    this.all = new Map();
    this.context = new Map();
    this.shown = '';
    this.told = '';
    const { connection } = host;
    const on = (name, run) =>
      connection.notifications.set(name, (params) =>
        Promise.resolve(run(params, this.all.get(params.id))).catch((error) => {
          host.log(String(error?.stack ?? error));
          connection.notify('window/showMessage', { type: 1, message: String(error?.message ?? error), source: this.all.get(params.id)?.about?.extension.name });
        }));
    on('anycode/viewShow', ({ id }) => this.show(id));
    on('anycode/viewOpen', ({ node, open }, view) => view?.open(node, open));
    on('anycode/viewChoose', ({ node, run }, view) => view?.choose(node, run));
    on('anycode/viewAct', ({ node, command }, view) => {
      if (/^https?:/.test(command)) return connection.notify('window/showDocument', { uri: command, external: true });
      const link = /^command:([^?]+)(?:\?(.*))?$/.exec(command);
      if (link) return host.execute(link[1], ...(link[2] ? [JSON.parse(decodeURIComponent(link[2]))].flat() : []));
      const element = view?.nodes.get(node)?.element;
      return element === undefined ? host.execute(command) : host.execute(command, element, [element]);
    });
  }

  of(id) {
    if (!this.all.has(id)) this.all.set(id, new View(this, id));
    return this.all.get(id);
  }

  add(extension) {
    const { viewsContainers = {}, views = {} } = extension.manifest.contributes ?? {};
    const titles = new Map(Object.values(viewsContainers).flat().map((c) => [c.id, c.title]));
    for (const [container, list] of Object.entries(views)) {
      for (const v of [list].flat()) {
        this.of(v.id).about = { name: v.name, group: titles.get(container) ?? v.contextualTitle ?? extension.name, container, extension, when: v.when, page: v.type === 'webview' };
        extension.wakes?.add(`onView:${v.id}`);
      }
    }
    for (const id of titles.keys()) {
      this.host.commands.set(`workbench.view.extension.${id}`, () => {
        const first = [...this.all].find(([, v]) => v.about?.container === id && this.offered(v));
        if (first) this.host.connection.notify('anycode/viewFocus', { id: first[0] });
      });
    }
    for (const id of this.all.keys()) {
      this.host.commands.set(`${id}.focus`, () => this.host.connection.notify('anycode/viewFocus', { id }));
    }
  }

  value(name, more) {
    if (more && Object.hasOwn(more, name)) return more[name];
    if (this.context.has(name)) return this.context.get(name);
    if (name.startsWith('config.')) {
      const at = name.lastIndexOf('.');
      return at > 6 ? this.host.configuration(name.slice(7, at)).get(name.slice(at + 1)) : undefined;
    }
    const document = this.host.editor?.document;
    switch (name) {
      case 'workspaceFolderCount': return this.host.folders.length;
      case 'workbenchState': return this.host.root ? 'folder' : 'empty';
      case 'isWorkspaceTrusted': return this.host.trusted;
      case 'isLinux': case 'shellExecutionSupported': case 'processExecutionSupported': return true;
      case 'editorLangId': case 'resourceLangId': return document?.languageId;
      case 'resourceExtname': return document && path.extname(document.fileName);
      case 'resourceFilename': return document && path.basename(document.fileName);
      case 'resourceScheme': return document?.uri.scheme;
      default: return undefined;
    }
  }

  holds(clause, more) {
    try {
      return when(clause, (name) => this.value(name, more));
    } catch (error) {
      this.host.missing(error.message);
      return false;
    }
  }

  offered(view) {
    return !!view.about && this.holds(view.about.when);
  }

  /** Commands for a menu, those of its first group first. */
  menu(place, more, fits = () => true) {
    const key = JSON.stringify([place, more]);
    this.menus ??= new Map();
    if (this.menus.has(key)) return this.menus.get(key);
    const found = [];
    for (const { manifest, folder } of this.host.extensions) {
      const { menus = {}, commands = [] } = manifest.contributes ?? {};
      for (const entry of menus[place] ?? []) {
        // An entry with a menu of its own is left out.
        if (!entry.command || !fits(entry) || !this.holds(entry.when, more)) continue;
        const command = [commands].flat().find((c) => c.command === entry.command);
        if (!command) continue;
        const [group, order = 0] = String(entry.group ?? '').split('@');
        const first = /^(inline|navigation)/.test(group);
        found.push({
          command: entry.command, title: words(command.shortTitle ?? command.title), group, order: Number(order) || 0, first,
          icon: picture(command.icon, folder, this.host.dark),
        });
      }
    }
    found.sort((a, b) => b.first - a.first || (a.group < b.group ? -1 : a.group > b.group ? 1 : 0) || a.order - b.order);
    const list = found
      .filter((e, i) => found.findIndex((o) => o.command === e.command) === i)
      .map(({ command, title, first, icon }) => ({ command, title, first, icon }));
    this.menus.set(key, list);
    return list;
  }

  /** Buttons above a comparison: the entries made for such a tab. */
  titleButtons(uri) {
    const made = (entry) => /\b(resourceScheme|isInDiffEditor|resource)\b/.test(entry.when ?? '');
    const more = { resourceScheme: uri.scheme, resource: uri.toString(), resourcePath: uri.path, isInDiffEditor: true };
    return this.menu('editor/title', more, made)
      .filter((e) => e.first)
      .map(({ command, title }) => ({ command, title: title.replace(/^[^:]{1,30}: /, '') }));
  }

  /** What an empty view says: texts, and links that run a command. */
  welcome(id) {
    const parts = [];
    for (const { manifest } of this.host.extensions) {
      for (const w of manifest.contributes?.viewsWelcome ?? []) {
        if (w.view !== id || !this.holds(w.when, { view: id })) continue;
        for (const line of String(w.contents).split('\n')) {
          const link = /^\s*\[([^\]]+)\]\((command:[^)\s]+|https?:[^)\s]+)\)\s*$/.exec(line);
          const text = words(line.replace(/\[([^\]]+)\]\([^)]*\)/g, '$1').replace(/[*_`]{1,2}([^*_`]+)[*_`]{1,2}/g, '$1'));
          if (link) parts.push({ title: words(link[1]), link: link[2] });
          else if (text) parts.push({ text });
        }
      }
    }
    return parts.slice(0, 8);
  }

  set(name, value) {
    if (this.context.get(name) === value) return;
    this.context.set(name, value);
    this.changed();
  }

  /** A condition may have another result now. */
  changed() {
    this.menus = undefined;
    this.host.compare.refresh();
    clearTimeout(this.timer);
    this.timer = setTimeout(() => {
      const views = [...this.all].filter(([, v]) => this.offered(v)).map(([id, v]) => ({ id, name: words(v.title ?? v.about.name), group: words(v.about.group), page: v.about.page }));
      const told = JSON.stringify(views);
      if (told !== this.told) {
        this.told = told;
        this.host.connection.notify('anycode/views', { views });
      }
      this.all.get(this.shown)?.tell();
    }, 50);
  }

  async show(id) {
    const before = this.all.get(this.shown);
    const pages = this.host.webviews;
    if (this.shown !== id) {
      before?.show(false);
      if (before?.about?.page) await pages.look(before.id, false);
    }
    this.shown = id;
    const view = this.all.get(id);
    if (!view) return;
    view.show(true);
    const { page } = view.about ?? {};
    if (page ? !pages.providers.has(id) : !view.provider) await this.host.activate(`onView:${id}`);
    view.tell();
    if (page && this.shown === id) await pages.look(id, true);
  }

  register(extension, id, provider) {
    const view = this.of(id);
    view.attach(extension, provider);
    this.changed();
    return view;
  }
}

module.exports = { Views, when };
