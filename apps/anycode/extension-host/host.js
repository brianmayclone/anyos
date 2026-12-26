// Runs extensions for one project. anyOS Studio starts it like a language server:
//   node host.js <folder of the extensions> <project>
'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const Module = require('node:module');
const path = require('node:path');
const { pathToFileURL } = require('node:url');

// Only messages may go to the standard output. Extensions print there, too.
const send = process.stdout.write.bind(process.stdout);
process.stdout.write = (data, encoding, done) => process.stderr.write(data, encoding, done);
console.log = console.info = console.debug = console.error;

const t = require('./types.js');
const glob = require('./glob.js');
const { Connection } = require('./protocol.js');
const { create, icons } = require('./api.js');
const { Backups } = require('./backups.js');
const { Compare } = require('./compare.js');
const { TextDocument, TextEditor, Languages, plain, readText } = require('./documents.js');
const languages = require('./languages.js');
const { Options } = require('./options.js');
const { Settings, parse } = require('./settings.js');
const { installed } = require('./catalog.js');
const { Colors } = require('./colors.js');
const { Debug } = require('./debug.js');
const { Terminals } = require('./terminals.js');
const { Tests } = require('./tests.js');
const { NodeTests } = require('./node-tests.js');
const { PythonTests } = require('./python-tests.js');
const { Views } = require('./views.js');
const { WebViews } = require('./webviews.js');
const { Editors } = require('./editors.js');

const { Providers, readable, range, location, textEdit, workspaceEdit } = languages;

class Host {
  constructor(home, root) {
    this.home = home;
    this.root = root;
    this.folders = root ? [{ uri: t.Uri.file(root), name: path.basename(root), index: 0 }] : [];
    this.sessionId = crypto.randomUUID();
    this.machineId = this.identity();
    this.locale = 'en';
    this.dark = true;
    this.trusted = false;
    this.items = 0;
    this.connection = new Connection(process.stdin, send);
    this.languages = new Languages();
    this.documents = new Map();
    this.contents = new Map();
    this.files = new Map();
    this.watchers = new Set();
    this.commands = new Map();
    this.missed = new Set();
    this.statusShown = new Map();
    this.statusCommands = new Map();
    this.events = Object.fromEntries(
      ['open', 'close', 'change', 'save', 'willSave', 'settings', 'editor', 'visible', 'selection', 'focus', 'theme', 'tabs',
        'trust', 'created', 'deleted', 'taskStart', 'taskExit', 'taskEnd'].map((n) => [n, new t.EventEmitter()]),
    );
    this.providers = new Providers(this);
    this.colors = new Colors(this);
    this.debug = new Debug(this);
    this.compare = new Compare(this);
    this.views = new Views(this);
    this.terminals = new Terminals(this);
    this.tests = new Tests(this);
    this.nodeTests = new NodeTests(this);
    this.pythonTests = new PythonTests(this);
    this.webviews = new WebViews(this);
    this.editors = new Editors(this);
    this.backups = new Backups(this);
    this.settings = new Settings(path.join(home, 'settings.json'), null);
    this.options = new Options(this);
    this.extensions = [];
    this.serve();
  }

  identity() {
    const file = path.join(this.home, 'installation');
    try {
      return fs.readFileSync(file, 'utf8').trim();
    } catch {
      const id = crypto.randomUUID();
      fs.mkdirSync(this.home, { recursive: true });
      fs.writeFileSync(file, id);
      return id;
    }
  }

  log(text) {
    this.connection.notify('anycode/output', { channel: 'Extensions', text: `${text}\n` });
  }

  missing(name) {
    if (this.missed.has(name)) return;
    this.missed.add(name);
    this.log(`Not available in anyOS Studio: ${name}`);
  }

  // ── Extensions ──

  load() {
    const off = new Set(this.settings.section('anycode.extensions').get('disabled', []));
    for (const { folder, manifest } of installed(this.home)) {
      const id = `${manifest.publisher}.${manifest.name}`;
      if (off.has(id)) continue;
      this.add(id, folder, manifest);
    }
    // Defaults of all extensions come first, then what they want to change.
    for (const e of this.extensions) this.settings.contribute(e.manifest.contributes?.configuration);
    for (const e of this.extensions) this.settings.override(e.manifest.contributes?.configurationDefaults);
    this.tellCommands();
    this.colors.start();
    this.debug.tellChoices();
    this.views.changed();
  }

  add(id, folder, raw) {
    const manifest = translated(folder, raw, this.locale);
    const extension = {
      id,
      folder,
      manifest,
      name: manifest.displayName || manifest.name,
      state: 'waiting',
      exports: undefined,
      translations: bundle(folder, manifest, this.locale),
    };
    const host = this;
    extension.api = {
      id,
      extensionPath: folder,
      extensionUri: t.Uri.file(folder),
      extensionKind: 2,
      packageJSON: manifest,
      get isActive() {
        return extension.state === 'active';
      },
      get exports() {
        return extension.exports;
      },
      activate: () => host.start(extension).then(() => extension.exports),
    };
    this.extensions.push(extension);
    const { contributes = {} } = manifest;
    for (const language of contributes.languages ?? []) this.languages.add(language);
    for (const { language, path: file } of contributes.snippets ?? []) this.snippets(folder, language, file);
    extension.wakes = wakes(manifest);
    this.views.add(extension);
  }

  snippets(folder, language, file) {
    let items;
    const read = () => {
      try {
        const all = parse(fs.readFileSync(path.join(folder, file), 'utf8'));
        return Object.entries(all).flatMap(([name, s]) =>
          [s.prefix ?? []].flat().map((prefix) => ({
            label: prefix,
            kind: t.CompletionItemKind.Snippet,
            detail: s.description ? [s.description].flat().join(' ') : name,
            insertText: new t.SnippetString([s.body ?? ''].flat().join('\n')),
          })),
        );
      } catch (error) {
        this.log(`${file}: ${error.message}`);
        return [];
      }
    };
    this.providers.register('Completion', language ?? '*', {
      provideCompletionItems(document, position) {
        items ??= read();
        const line = document.lineAt(position.line).text.slice(0, position.character);
        const typed = /\S*$/.exec(line)[0];
        // A prefix may have signs that are no part of a word.
        return items
          .filter((i) => typed && i.label.toLowerCase().startsWith(typed.toLowerCase()))
          .map((i) => ({
            ...i,
            range: new t.Range(position.line, position.character - typed.length, position.line, position.character),
          }));
      },
    });
  }

  find(id) {
    return this.extensions.find((e) => e.id.toLowerCase() === String(id).toLowerCase());
  }

  /** An untrusted project may only be seen by extensions that expect it. */
  allowed({ manifest }) {
    if (this.trusted || !this.root || !manifest.main) return true;
    const supported = manifest.capabilities?.untrustedWorkspaces?.supported;
    return supported === true || supported === 'limited';
  }

  async activate(event) {
    const waiting = this.extensions.filter((e) => e.state === 'waiting' && e.wakes.has(event));
    await Promise.all(waiting.map((e) => this.start(e).catch(() => {})));
  }

  async wakeForFiles() {
    for (const extension of this.extensions.filter((e) => e.state === 'waiting')) {
      for (const wake of extension.wakes) {
        if (!wake.startsWith('workspaceContains:') || !this.root) continue;
        const pattern = wake.slice(18);
        const found = /[*?{[]/.test(pattern)
          ? (await glob.find(this.root, pattern, undefined, 1)).length
          : fs.existsSync(path.join(this.root, pattern));
        if (found) {
          this.start(extension).catch(() => {});
          break;
        }
      }
    }
  }

  start(extension) {
    if (!this.allowed(extension)) {
      this.connection.notify('anycode/trust', { extension: extension.name });
      return Promise.reject(new Error(`${extension.name} waits until the project is trusted`));
    }
    extension.starting ??= this.run(extension);
    return extension.starting;
  }

  async run(extension) {
    const { manifest, folder } = extension;
    extension.state = 'starting';
    try {
      for (const id of manifest.extensionDependencies ?? []) {
        // Some depend on extensions which come with VS Code itself.
        const other = this.find(id);
        if (other) await this.start(other);
        else if (!id.startsWith('vscode.')) throw new Error(`It needs the extension ${id}`);
      }
      if (manifest.main) {
        const code = await load(entry(folder, manifest.main), manifest);
        const run = code.activate ?? code.default?.activate;
        extension.code = code;
        extension.context = this.context(extension);
        const started = Date.now();
        extension.exports = run ? await run.call(code, extension.context) : code;
        this.log(`${extension.name} started in ${Date.now() - started} ms`);
      }
      extension.state = 'active';
    } catch (error) {
      extension.state = 'failed';
      this.log(`${extension.name} could not start: ${error?.stack ?? error}`);
      this.connection.notify('window/showMessage', {
        type: 1,
        source: extension.name,
        message: `${extension.name}: ${String(error?.message ?? error).split('\n')[0]}`,
      });
      throw error;
    }
  }

  context(extension) {
    const data = path.join(this.home, 'data', extension.id.toLowerCase());
    const project = this.root ? crypto.createHash('sha256').update(this.root).digest('hex').slice(0, 16) : 'none';
    const place = (...names) => {
      const folder = path.join(data, ...names);
      fs.mkdirSync(folder, { recursive: true });
      return folder;
    };
    place();
    const storage = place('projects', project);
    const logs = place('logs');
    const secrets = new Store(path.join(data, 'secrets.json'), 0o600);
    const changed = new t.EventEmitter();
    const { folder } = extension;
    return {
      subscriptions: [],
      extension: extension.api,
      extensionPath: folder,
      extensionUri: t.Uri.file(folder),
      extensionMode: 1,
      asAbsolutePath: (name) => path.join(folder, name),
      storagePath: storage,
      storageUri: t.Uri.file(storage),
      globalStoragePath: data,
      globalStorageUri: t.Uri.file(data),
      logPath: logs,
      logUri: t.Uri.file(logs),
      globalState: Object.assign(new Store(path.join(data, 'state.json')), { setKeysForSync() {} }),
      workspaceState: new Store(path.join(storage, 'state.json')),
      secrets: {
        get: async (key) => secrets.get(key),
        keys: async () => secrets.keys(),
        store: async (key, value) => (await secrets.update(key, value), changed.fire({ key })),
        delete: async (key) => (await secrets.update(key, undefined), changed.fire({ key })),
        onDidChange: changed.event,
      },
      environmentVariableCollection: Object.assign(new Map(), {
        persistent: false, replace() {}, append() {}, prepend() {}, getScoped() { return this; },
      }),
      languageModelAccessInformation: { onDidChange: new t.EventEmitter().event, canSendRequest: () => undefined },
    };
  }

  // ── Commands ──

  register(name, run) {
    if (this.commands.has(name)) throw new Error(`command '${name}' already exists`);
    this.commands.set(name, run);
    return new t.Disposable(() => this.commands.delete(name));
  }

  /** Runs something nobody waits for. */
  report(work) {
    return this.editors.report(Promise.resolve(work));
  }

  async execute(name, ...args) {
    if (!this.commands.has(name)) await this.activate(`onCommand:${name}`);
    const run = this.commands.get(name);
    if (run) return run(...args);
    const own = BUILT_IN[name];
    if (own) return own(this, ...args);
    // Commands of the window that anyOS Studio may know under the same name.
    if (/^(editor|workbench|revealLine|cursor|_?vscode|notifications|extension\.)/.test(name)) {
      this.missing(`the command ${name}`);
      return undefined;
    }
    const owner = this.extensions.find((e) => !this.allowed(e) && e.wakes.has(`onCommand:${name}`));
    if (owner) {
      this.connection.notify('anycode/trust', { extension: owner.name, asked: true });
      return undefined;
    }
    throw new Error(`command '${name}' not found`);
  }

  tellCommands() {
    const list = [];
    for (const { manifest, name } of this.extensions) {
      const hidden = new Set((manifest.contributes?.menus?.commandPalette ?? []).filter((m) => m.when === 'false').map((m) => m.command));
      for (const c of [manifest.contributes?.commands ?? []].flat()) {
        if (c.command && c.title && !hidden.has(c.command)) {
          list.push({ command: c.command, title: icons(c.title), category: c.category || name });
        }
      }
    }
    this.connection.notify('anycode/commands', { commands: list });
    this.editors.tell();
  }

  status(id, item) {
    const shown = { id, text: item?.text ?? '', tooltip: readable(item?.tooltip), command: !!item?.command };
    // Many set every field again and again.
    const before = this.statusShown.get(id);
    if (JSON.stringify(before) !== JSON.stringify(shown) && (before || shown.text)) {
      this.statusShown.set(id, shown);
      this.connection.notify('anycode/status', shown);
    }
    if (item?.command) this.statusCommands.set(id, item.command);
    else this.statusCommands.delete(id);
  }

  // ── Files and editors ──

  folder(uri) {
    return this.folders.find((f) => uri.fsPath.startsWith(f.uri.fsPath + '/'));
  }

  configuration(section, scope) {
    const document = scope?.languageId ? scope : this.documents.get((scope?.uri ?? scope)?.toString?.());
    return this.settings.section(section, scope?.languageId ?? document?.languageId, (names) => this.settingsChanged(names));
  }

  /** A path as seen from the project. */
  relative(file) {
    return this.root && file.startsWith(this.root + '/') ? file.slice(this.root.length + 1) : file === this.root ? '' : file;
  }

  settingsChanged(names) {
    if (!names.length) return;
    this.options.changed(names);
    this.views.changed();
    if (names.some((n) => n.startsWith('workbench'))) {
      this.colors.choose();
      this.editors.tell();
    }
    this.events.settings.fire({
      affectsConfiguration: (section) =>
        names.some((n) => n === section || n.startsWith(section + '.') || section.startsWith(n + '.') || n.startsWith('[')),
    });
  }

  async open(what) {
    if (what && !(what instanceof t.Uri) && typeof what === 'object') {
      const uri = t.Uri.from({ scheme: 'untitled', path: `Untitled-${++this.items}` });
      return new TextDocument(this, uri, what.language ?? 'plaintext', 1, what.content ?? '');
    }
    const uri = typeof what === 'string' ? t.Uri.file(what) : what;
    const known = this.documents.get(uri.toString()) ?? this.editors.own(uri.toString())?.document;
    if (known) return known;
    let text;
    if (uri.scheme === 'file') {
      text = await readText(uri);
    } else {
      const provider = this.contents.get(uri.scheme);
      const files = this.files.get(uri.scheme)?.provider;
      if (files) text = Buffer.from(await files.readFile(uri)).toString('utf8').replace(/^\ufeff/, '');
      else if (provider) text = (await provider.provideTextDocumentContent(uri, new t.CancellationTokenSource().token)) ?? '';
      else throw new Error(`cannot open ${uri}`);
    }
    return new TextDocument(this, uri, this.languages.of(uri, text), 1, text);
  }

  async show(what, options) {
    const document = what instanceof t.Uri ? await this.open(what) : (what.document ?? what);
    const place = options?.selection;
    if (document.uri.scheme !== 'file') {
      this.connection.notify('anycode/text', { title: path.basename(document.uri.path), text: document.getText() });
      return new TextEditor(this, document);
    }
    await this.connection.request('window/showDocument', {
      uri: document.uri.toString(),
      selection: place && range(place),
    });
    return this.editor?.document.uri.toString() === document.uri.toString() ? this.editor : new TextEditor(this, document);
  }

  reveal(uri, selection) {
    this.connection.notify('window/showDocument', { uri: uri.toString(), selection: range(selection) });
  }

  /** Moves a text that can be seen. The cursor stays. */
  scroll(editor, line) {
    if (editor !== this.editor || !this.visible().includes(editor)) return;
    this.connection.notify('anycode/scroll', { uri: editor.document.uri.toString(), line });
  }

  async save(document) {
    if (document.uri.scheme !== 'file') return false;
    const held = this.editors.own(document.uri.toString());
    if (held) return this.editors.write(held);
    return !!(await this.connection.request('anycode/save', { uri: document.uri.toString() }));
  }

  async applyEdit(edit) {
    try {
      for (const { kind, uri, oldUri, newUri, options = {} } of edit.files ?? []) {
        if (kind === 'create') {
          await fs.promises.mkdir(path.dirname(uri.fsPath), { recursive: true });
          const flag = options.overwrite ? 'w' : 'wx';
          await fs.promises.writeFile(uri.fsPath, options.contents ?? '', { flag }).catch((e) => {
            if (!(options.ignoreIfExists && e.code === 'EEXIST')) throw e;
          });
        } else if (kind === 'delete') {
          await fs.promises.rm(uri.fsPath, { recursive: !!options.recursive, force: !!options.ignoreIfNotExists });
        } else {
          if (fs.existsSync(newUri.fsPath) && !options.overwrite) {
            if (options.ignoreIfExists) continue;
            return false;
          }
          await fs.promises.rename(oldUri.fsPath, newUri.fsPath);
        }
      }
    } catch (error) {
      this.log(error.message);
      return false;
    }
    const { changes } = workspaceEdit(edit);
    for (const uri of Object.keys(changes)) {
      const held = this.editors.own(t.Uri.parse(uri).toString());
      if (!held) continue;
      if (!this.editors.apply(held, changes[uri])) return false;
      delete changes[uri];
    }
    if (!Object.values(changes).some((c) => c.length)) return true;
    // anyOS Studio refuses the edit if the user has typed since.
    const versions = {};
    for (const uri of Object.keys(changes)) {
      const document = this.documents.get(uri);
      if (document) versions[uri] = document.version;
    }
    return !!(await this.connection.request('workspace/applyEdit', { edit: { changes }, versions }))?.applied;
  }

  watch(pattern, { noCreate, noChange, noDelete }) {
    const emitters = { created: new t.EventEmitter(), changed: new t.EventEmitter(), deleted: new t.EventEmitter() };
    const watcher = { pattern, emitters, off: { created: noCreate, changed: noChange, deleted: noDelete } };
    this.watchers.add(watcher);
    return {
      ignoreCreateEvents: !!noCreate,
      ignoreChangeEvents: !!noChange,
      ignoreDeleteEvents: !!noDelete,
      onDidCreate: emitters.created.event,
      onDidChange: emitters.changed.event,
      onDidDelete: emitters.deleted.event,
      dispose: () => this.watchers.delete(watcher),
    };
  }

  fileEvent(kind, uri) {
    if (kind === 'changed') this.editors.reread(uri);
    this.compare.touched(uri);
    for (const { pattern, emitters, off } of this.watchers) {
      if (!off[kind] && glob.matches(pattern, uri.fsPath)) emitters[kind].fire(uri);
    }
    if (kind !== 'changed') this.events[kind].fire({ files: [uri] });
  }

  async opened({ textDocument: { uri: name, version, text } }) {
    const uri = t.Uri.parse(name);
    const document = this.editors.share(uri.toString(), version, text) ?? new TextDocument(this, uri, this.languages.of(uri, text), version, text);
    this.documents.set(uri.toString(), document);
    this.colors.opened(document);
    this.events.open.fire(document);
    this.events.tabs.fire({ opened: [], closed: [], changed: [] });
    await this.activate(`onLanguage:${document.languageId}`);
    await this.activate('onLanguage');
  }

  changed({ textDocument: { uri, version }, contentChanges }) {
    const document = this.document(uri);
    const changes = document.update(version, contentChanges.at(-1).text);
    document.isDirty = true;
    this.colors.changed(document, changes);
    if (changes.length) this.events.change.fire({ document, contentChanges: changes, reason: undefined });
  }

  saved({ textDocument: { uri } }) {
    const document = this.document(uri);
    document.isDirty = false;
    this.events.save.fire(document);
    this.fileEvent('changed', document.uri);
    this.debug.tellChoices();
    const file = document.uri.fsPath;
    if (file === this.settings.files.user || file === this.settings.files.project) this.settingsChanged(this.settings.load());
  }

  closed({ textDocument: { uri } }) {
    const document = this.document(uri);
    this.documents.delete(document.uri.toString());
    this.colors.closed(document);
    if (this.editor?.document === document) this.focus({});
    if (this.editors.release(document.uri.toString())) return;
    document.isClosed = true;
    this.events.close.fire(document);
  }

  focus({ uri, selection }) {
    const document = uri && this.documents.get(t.Uri.parse(uri).toString());
    const before = this.editor;
    if (before?.document !== document) {
      this.editor = document ? new TextEditor(this, document) : undefined;
      this.seen();
      this.events.editor.fire(this.editor);
      this.debug.tellChoices();
    }
    if (this.editor && selection) {
      const { start, end } = selection;
      const place = new t.Selection(start.line, start.character, end.line, end.character);
      if (place.isEqual(this.editor.selection)) return;
      this.editor.place = [place];
      this.events.selection.fire({ textEditor: this.editor, selections: [place], kind: 1 });
    }
  }

  /** Texts that can be seen, also those in comparisons. */
  visible() {
    return [!this.webviews.covers() && this.editor, ...this.compare.editors()].filter(Boolean);
  }

  seen() {
    this.events.visible.fire(this.visible());
  }

  document(uri) {
    const document = this.documents.get(t.Uri.parse(uri).toString());
    if (!document) throw new Error(`${uri} is not open`);
    return document;
  }

  // ── What anyOS Studio asks for ──

  serve() {
    const { connection, providers } = this;
    const on = (method, run) => connection.notifications.set(method, run.bind(this));
    const answer = (method, run) =>
      connection.requests.set(method, async (params, cancelled) => {
        const source = new t.CancellationTokenSource();
        cancelled(() => source.cancel());
        const document = params?.textDocument && this.document(params.textDocument.uri);
        const at = params?.position && t.Position.of(params.position);
        return run(document, at, source.token, params);
      });

    connection.requests.set('initialize', (params) => this.initialize(params));
    on('initialized', () => {
      this.load();
      this.activate('*');
      this.wakeForFiles();
      // The first files come right after this message.
      setTimeout(() => {
        this.activate('onStartupFinished');
        this.report(this.backups.offer());
      }, 1500);
    });
    on('textDocument/didOpen', this.opened);
    on('textDocument/didChange', this.changed);
    on('textDocument/didSave', this.saved);
    on('textDocument/didClose', this.closed);
    on('anycode/focus', this.focus);
    this.terminals.listen(on);
    this.tests.listen(on);
    this.webviews.listen(on);
    this.editors.listen(on);
    this.options.listen(on);
    on('anycode/appearance', ({ dark }) => {
      this.dark = dark;
      this.colors.choose();
    });
    on('anycode/trusted', () => {
      if (this.trusted) return;
      this.trusted = true;
      this.projectSettings();
      this.events.trust.fire();
      this.debug.tellChoices();
      this.editors.tell();
      for (const document of this.documents.values()) this.activate(`onLanguage:${document.languageId}`);
      this.activate('*');
      this.wakeForFiles();
      this.activate('onStartupFinished');
    });
    on('anycode/statusClicked', ({ id }) => {
      const command = this.statusCommands.get(id);
      if (typeof command === 'string') return this.execute(command);
      if (command) return this.execute(command.command, ...(command.arguments ?? []));
    });
    on('exit', () => {
      this.backups.end();
      process.exit(0);
    });
    connection.requests.set('shutdown', () => this.stop());

    answer('textDocument/completion', (document, at, token, { context }) => {
      const character = at.character && document.line(at.line)[at.character - 1];
      const typed = character && !/[\w\s]/.test(character) ? character : undefined;
      const known = context && { triggerKind: context.triggerKind - 1, triggerCharacter: context.triggerCharacter };
      return providers.completion(document, at, token, known ?? { triggerKind: typed ? 1 : 0, triggerCharacter: typed });
    });
    answer('textDocument/hover', async (document, at, token) => {
      const all = await providers.all('Hover', document, (p) => p.provideHover(document, at, token));
      const value = all.flatMap((h) => h.contents).map(readable).filter(Boolean).join('\n\n');
      return value ? { contents: { kind: 'plaintext', value } } : null;
    });
    const places = (method, kind, call) =>
      answer(method, async (document, at, token) => {
        const all = await providers.all(kind, document, (p) => p[call](document, at, token, { includeDeclaration: true }));
        const seen = new Map(all.flat().map((l) => [JSON.stringify(location(l)), location(l)]));
        return [...seen.values()];
      });
    places('textDocument/definition', 'Definition', 'provideDefinition');
    places('textDocument/implementation', 'Implementation', 'provideImplementation');
    answer('textDocument/references', async (document, at, token) => {
      const all = await providers.all('References', document, (p) =>
        p.provideReferences(document, at, { includeDeclaration: true }, token),
      );
      return all.flat().map(location);
    });
    answer('textDocument/signatureHelp', async (document, at, token) => {
      const context = { triggerKind: 1, isRetrigger: false };
      const help = await providers.first('SignatureHelp', document, (p) => p.provideSignatureHelp(document, at, token, context));
      if (!help) return null;
      const signatures = help.signatures.map((s) => ({ label: s.label, documentation: readable(s.documentation) }));
      return { signatures, activeSignature: help.activeSignature, activeParameter: help.activeParameter };
    });
    answer('textDocument/rename', async (document, at, token, { newName }) => {
      const edit = await providers.first('Rename', document, (p) => p.provideRenameEdits(document, at, newName, token));
      return edit ? workspaceEdit(edit) : null;
    });
    answer('textDocument/formatting', async (document, at, token, { options }) => {
      const edits = await providers.format(document, options, token);
      if (!edits) throw new Error('No extension can format this file');
      return edits.filter((e) => e.newText !== undefined).map(textEdit);
    });
    answer('textDocument/codeAction', (document, at, token, params) =>
      providers.codeActions(document, t.Range.of(params.range), params.context?.only?.[0], token),
    );
    connection.requests.set('codeAction/resolve', (entry) =>
      providers.resolveAction(entry, new t.CancellationTokenSource().token),
    );
    connection.requests.set('workspace/symbol', ({ query }) =>
      providers.symbols(query, new t.CancellationTokenSource().token),
    );
    connection.requests.set('workspace/executeCommand', async ({ command, arguments: args }) => {
      await this.execute(command, ...(args ?? []));
      return null;
    });
  }

  initialize({ initializationOptions: options }) {
    this.locale = options?.locale ?? 'en';
    this.dark = options?.dark ?? true;
    this.trusted = !!options?.trusted;
    this.projectSettings();
    process.env.VSCODE_NLS_CONFIG = JSON.stringify({ locale: this.locale, availableLanguages: {} });
    const yes = true;
    return {
      capabilities: {
        positionEncoding: 'utf-16',
        textDocumentSync: { openClose: yes, change: 1, save: yes },
        completionProvider: {},
        hoverProvider: yes,
        definitionProvider: yes,
        implementationProvider: yes,
        referencesProvider: yes,
        signatureHelpProvider: {},
        renameProvider: yes,
        documentFormattingProvider: yes,
        codeActionProvider: { resolveProvider: yes },
        workspaceSymbolProvider: yes,
        executeCommandProvider: { commands: [] },
      },
      serverInfo: { name: 'anyOS Studio extensions' },
    };
  }

  /** Settings of a project can name programs, so they need trust. */
  projectSettings() {
    this.settings.files.project = this.trusted && this.root ? path.join(this.root, '.vscode/settings.json') : null;
    this.settingsChanged(this.settings.load());
  }

  async stop() {
    await this.debug.root?.stop();
    this.terminals.dispose();
    const stop = async (e) => {
      try {
        await (e.code?.deactivate ?? e.code?.default?.deactivate)?.();
        for (const s of e.context.subscriptions.reverse()) await s?.dispose?.();
      } catch (error) {
        console.error(error);
      }
    };
    const all = Promise.all(this.extensions.filter((e) => e.state === 'active' && e.context).map(stop));
    await Promise.race([all, new Promise((resolve) => setTimeout(resolve, 3000))]);
    return null;
  }
}

/** Values kept in a file. */
class Store {
  constructor(file, mode = 0o644) {
    Object.defineProperties(this, { file: { value: file }, mode: { value: mode }, values: { value: new Map() } });
    try {
      for (const [k, v] of Object.entries(JSON.parse(fs.readFileSync(file, 'utf8')))) this.values.set(k, v);
    } catch {
      // There is nothing yet.
    }
  }
  keys() {
    return [...this.values.keys()];
  }
  get(key, fallback) {
    return this.values.has(key) ? this.values.get(key) : fallback;
  }
  async update(key, value) {
    if (value === undefined) this.values.delete(key);
    else this.values.set(key, value);
    const text = JSON.stringify(Object.fromEntries(this.values));
    // Written beside it first, so that a crash does not lose everything.
    fs.writeFileSync(`${this.file}.new`, text, { mode: this.mode });
    fs.renameSync(`${this.file}.new`, this.file);
  }
}

/** The events that start an extension. Some follow from what it brings. */
function wakes({ main, activationEvents = [], contributes = {} }) {
  const all = new Set(activationEvents);
  if (!main) return new Set();
  for (const c of [contributes.commands ?? []].flat()) all.add(`onCommand:${c.command}`);
  for (const l of contributes.languages ?? []) if (l.configuration || l.extensions) all.add(`onLanguage:${l.id}`);
  for (const e of contributes.customEditors ?? []) all.add(`onCustomEditor:${e.viewType}`);
  return all;
}

function translated(folder, manifest, locale) {
  const read = (name) => {
    try {
      return parse(fs.readFileSync(path.join(folder, name), 'utf8'));
    } catch {
      return {};
    }
  };
  const texts = { ...read('package.nls.json'), ...(locale === 'en' ? {} : read(`package.nls.${locale}.json`)) };
  const walk = (v) => {
    if (typeof v === 'string') {
      const key = /^%([^%]+)%$/.exec(v)?.[1];
      const text = key && texts[key];
      return text ? (text.message ?? text) : v;
    }
    if (Array.isArray(v)) return v.map(walk);
    if (v && typeof v === 'object') return Object.fromEntries(Object.entries(v).map(([k, x]) => [k, walk(x)]));
    return v;
  };
  return walk(manifest);
}

function bundle(folder, { l10n }, locale) {
  if (!l10n || locale === 'en') return undefined;
  try {
    return JSON.parse(fs.readFileSync(path.join(folder, l10n, `bundle.l10n.${locale}.json`), 'utf8'));
  } catch {
    return undefined;
  }
}

function entry(folder, main) {
  const base = path.join(folder, main);
  for (const file of [base, `${base}.js`, `${base}.cjs`, `${base}.mjs`, path.join(base, 'index.js')]) {
    if (fs.statSync(file, { throwIfNoEntry: false })?.isFile()) return file;
  }
  throw new Error(`${main} is missing`);
}

function load(file, manifest) {
  const module = file.endsWith('.mjs') || (manifest.type === 'module' && !file.endsWith('.cjs'));
  return module ? import(pathToFileURL(file).href) : require(file);
}

const provide = (kind, call) => async (host, uri, position) => {
  const document = await host.open(uri);
  const token = new t.CancellationTokenSource().token;
  const all = await host.providers.all(kind, document, (p) => p[call](document, ...(position ? [t.Position.of(position)] : []), token));
  return all.flat();
};
const BUILT_IN = {
  setContext: (host, name, value) => host.views.set(name, value),
  'vscode.open': (host, uri, options) => {
    const target = typeof uri === 'string' ? t.Uri.parse(uri) : uri;
    if (target.scheme === 'file') return host.show(target, typeof options === 'object' ? options : undefined);
    host.connection.notify('window/showDocument', { uri: target.toString(), external: true });
  },
  'vscode.diff': (host, left, right, title, options) => host.compare.show(left, right, title, options),
  'vscode.openWith': (host, uri, type) => {
    const target = typeof uri === 'string' ? t.Uri.parse(uri) : uri;
    return type === 'default' ? host.show(target) : host.editors.show(target, type);
  },
  'vscode.executeDocumentSymbolProvider': provide('DocumentSymbols', 'provideDocumentSymbols'),
  'vscode.executeDefinitionProvider': provide('Definition', 'provideDefinition'),
  'vscode.executeHoverProvider': provide('Hover', 'provideHover'),
  'vscode.executeImplementationProvider': provide('Implementation', 'provideImplementation'),
  'vscode.executeReferenceProvider': async (host, uri, position) => {
    const document = await host.open(uri);
    const token = new t.CancellationTokenSource().token;
    const all = await host.providers.all('References', document, (p) =>
      p.provideReferences(document, t.Position.of(position), { includeDeclaration: true }, token));
    return all.flat();
  },
  'vscode.executeWorkspaceSymbolProvider': async (host, query) =>
    (await host.providers.all('WorkspaceSymbols', null, (p) => p.provideWorkspaceSymbols(query, new t.CancellationTokenSource().token))).flat(),
  'vscode.executeFormatDocumentProvider': async (host, uri, options) =>
    host.providers.format(await host.open(uri), options ?? { tabSize: 4, insertSpaces: true }, new t.CancellationTokenSource().token),
  'editor.action.formatDocument': async (host) => {
    const document = host.editor?.document;
    const edits = document && (await host.providers.format(document, host.editor.options, new t.CancellationTokenSource().token));
    if (!edits) return;
    const all = new t.WorkspaceEdit();
    all.set(document.uri, edits);
    await host.applyEdit(all);
  },
  'workbench.action.files.save': (host) => host.editor?.document.save(),
  'workbench.action.openSettings': (host, words) =>
    host.connection.notify('anycode/settings', { words: String((typeof words === 'object' ? words?.query : words) ?? '') }),
  // The user is asked before anything is installed.
  'workbench.extensions.installExtension': (host, id) => {
    if (typeof id === 'string') host.connection.notify('anycode/install', { id });
  },
  'workbench.extensions.search': (host, words) => host.connection.notify('anycode/search', { words: String(words ?? '') }),
  // There is one group of tabs.
  'workbench.action.lockEditorGroup': () => {},
  'workbench.action.selectTheme': (host) => host.colors.pick(),
  'workbench.action.reloadWindow': (host) => host.connection.notify('anycode/restart', {}),
};

// ── The module `vscode` ──

let host;
const apis = new Map();
function api(from) {
  const file = from ? path.resolve(from) : '';
  const extension = host.extensions.find((e) => file.startsWith(e.folder + path.sep)) ?? host.extensions[0];
  if (!apis.has(extension)) apis.set(extension, create(host, extension));
  return apis.get(extension);
}
const resolve = Module._load;
Module._load = function (request, parent, isMain) {
  return request === 'vscode' ? api(parent?.filename) : resolve.call(this, request, parent, isMain);
};
const { fileURLToPath } = require('node:url');
globalThis[Symbol.for('anycode.vscode')] = api;
// Extensions made of ES modules use the import statement.
Module.registerHooks?.({
  resolve(request, context, next) {
    if (request !== 'vscode') return next(request, context);
    const from = context.parentURL?.startsWith('file:') ? fileURLToPath(context.parentURL) : '';
    return { url: `anycode:vscode?${encodeURIComponent(from)}`, format: 'module', shortCircuit: true };
  },
  load(url, context, next) {
    if (!url.startsWith('anycode:vscode')) return next(url, context);
    const from = JSON.stringify(decodeURIComponent(url.split('?')[1] ?? ''));
    const names = Object.keys(api(JSON.parse(from)));
    const source = `const v = globalThis[Symbol.for('anycode.vscode')](${from});
      export default v; export const { ${names.join(', ')} } = v;`;
    return { format: 'module', source, shortCircuit: true };
  },
});

// One extension must not take the others down.
process.on('uncaughtException', (error) => host?.log(error?.stack ?? error));
process.on('unhandledRejection', (error) => {
  if (error?.name !== 'Canceled') host?.log(error?.stack ?? error);
});
process.stdin.on('end', () => process.exit(0));

const [, , home, root] = process.argv;
// Programs that extensions start should be as new as the one that runs this.
process.env.PATH = [path.dirname(process.execPath), process.env.PATH].filter(Boolean).join(':');
host = new Host(home, root);
