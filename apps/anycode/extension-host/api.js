// The `vscode` module as one extension sees it.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { spawn } = require('node:child_process');
const t = require('./types.js');
const { short, written } = require('./links.js');
const glob = require('./glob.js');
const { score } = require('./languages.js');
const { TextDocument } = require('./documents.js');

/** The version of the interface that extensions are told. */
const VERSION = '1.145.0';

/** Stands for a part of the interface which anyOS Studio does not have. It can be
 * called, extended and disposed of, so that the rest of an extension works. */
function absent(host, name) {
  const target = class {};
  return new Proxy(target, {
    get(_, key) {
      if (key === 'prototype') return target.prototype;
      if (key === Symbol.iterator) return () => [][Symbol.iterator]();
      if (key === 'then') return undefined;
      if (typeof key === 'symbol') return undefined;
      return absent(host, `${name}.${key}`);
    },
    apply() {
      host.missing(name);
      // Everything that is registered can be given back.
      return /\.(on[A-Z]|register|create)/.test(name) ? withDispose(host, name) : undefined;
    },
  });
}
const withDispose = (host, name) =>
  new Proxy({ dispose() {} }, {
    get: (o, key) => (key in o || typeof key === 'symbol' || key === 'then' ? o[key] : absent(host, `${name}().${key}`)),
    set: (o, key, value) => ((o[key] = value), true),
  });

/** Reports unknown names instead of failing with "undefined". */
const complete = (host, name, known) =>
  new Proxy(known, {
    get(object, key) {
      if (key in object || typeof key === 'symbol' || key === 'then') return object[key];
      return absent(host, `${name}.${key}`);
    },
  });

function create(host, extension) {
  const { providers, connection, events } = host;
  const at = (kind) => (selector, provider, ...extra) => providers.register(kind, selector, provider, extra.flat());
  const id = extension.id;

  const commands = {
    registerCommand: (name, run, self) => host.register(name, (...args) => run.apply(self, args)),
    registerTextEditorCommand: (name, run, self) =>
      host.register(name, (...args) => {
        const editor = host.editor;
        if (editor) return editor.edit((edit) => run.call(self, editor, edit, ...args));
      }),
    registerDiffInformationCommand: () => new t.Disposable(),
    executeCommand: (name, ...args) => host.execute(name, ...args),
    getCommands: async () => [...host.commands.keys()],
  };

  const message = (type) => async (text, ...rest) => {
    const options = typeof rest[0] === 'object' && !('title' in rest[0]) ? rest.shift() : {};
    const items = rest.flat().filter((i) => i !== undefined);
    const titles = items.map((i) => (typeof i === 'string' ? i : i.title));
    const full = [String(text), options?.detail].filter(Boolean).join('\n');
    if (!items.length) {
      connection.notify('window/showMessage', { type, message: full, source: extension.name });
      return undefined;
    }
    const params = { type, message: full, source: extension.name, actions: titles.map((title) => ({ title })) };
    const answer = await connection.request('window/showMessageRequest', params);
    return answer ? items[titles.indexOf(answer.title)] : (items.find((i) => i.isCloseAffordance) ?? undefined);
  };

  const pick = async (items, options = {}, token) => {
    const all = (await items).filter((i) => i.kind !== -1);
    const rows = all.map((i) => (typeof i === 'string' ? { label: i } : i));
    options.onDidSelectItem?.(all[0]);
    const chosen = await connection.request('anycode/pick', {
      title: options.title ?? options.placeHolder ?? extension.name,
      many: !!options.canPickMany,
      items: rows.map((r) => ({ label: icons(r.label), detail: icons(r.description ?? r.detail ?? ''), picked: !!r.picked })),
    });
    if (!chosen || token?.isCancellationRequested) return undefined;
    return options.canPickMany ? chosen.map((i) => all[i]) : all[chosen[0]];
  };
  const input = async (options = {}, token) => {
    let value = options.value ?? '';
    let hint = options.prompt ?? options.placeHolder ?? '';
    for (;;) {
      value = await connection.request('anycode/input', {
        title: options.title ?? extension.name,
        prompt: hint,
        value,
        password: !!options.password,
      });
      if (typeof value !== 'string' || token?.isCancellationRequested) return undefined;
      const problem = await options.validateInput?.(value);
      if (!problem || problem.severity < 3) return value;
      hint = typeof problem === 'string' ? problem : problem.message;
    }
  };

  /** Pickers and input fields that extensions build themselves. */
  const quick = (kind) => {
    const accept = new t.EventEmitter();
    const change = new t.EventEmitter();
    const hide = new t.EventEmitter();
    const button = new t.EventEmitter();
    const state = {
      items: [], activeItems: [], selectedItems: [], buttons: [], value: '', title: undefined, enabled: true, busy: false,
      onDidAccept: accept.event,
      onDidHide: hide.event,
      onDidTriggerButton: button.event,
      onDidTriggerItemButton: button.event,
      onDidChangeValue: new t.EventEmitter().event,
      onDidChangeActive: new t.EventEmitter().event,
      onDidChangeSelection: change.event,
      async show() {
        // The items often arrive a moment after the window was asked for.
        for (let i = 0; i < 100 && kind === 'pick' && (state.busy || !state.items.length); i++) await wait(50);
        if (kind === 'pick') {
          const options = { title: state.title, placeHolder: state.placeholder, canPickMany: state.canSelectMany };
          const chosen = await pick(state.items, options);
          if (chosen !== undefined) {
            state.selectedItems = state.activeItems = [chosen].flat();
            change.fire(state.selectedItems);
            accept.fire();
          }
        } else {
          const value = await input({ title: state.title, prompt: state.prompt ?? state.placeholder, value: state.value, password: state.password });
          if (value !== undefined) {
            state.value = value;
            accept.fire();
          }
        }
        state.hide();
      },
      hide: () => hide.fire({ reason: 1 }),
      dispose: () => {},
    };
    return state;
  };

  const channel = (name, options) => {
    const write = (text) => connection.notify('anycode/output', { channel: name, text });
    const log = (level) => (text, ...rest) => write(`[${level}] ${[text, ...rest].map(show).join(' ')}\n`);
    const base = {
      name,
      append: (text) => write(String(text)),
      appendLine: (text) => write(`${text}\n`),
      replace(text) {
        this.clear();
        write(String(text));
      },
      clear: () => connection.notify('anycode/output', { channel: name, clear: true }),
      show: (_, keep) => connection.notify('anycode/output', { channel: name, show: true, keep: keep !== false }),
      hide() {},
      dispose() {},
    };
    const quiet = () => {};
    return !options?.log
      ? base
      : { ...base, logLevel: 3, onDidChangeLogLevel: new t.EventEmitter().event, trace: quiet, debug: quiet, info: log('info'), warn: log('warning'), error: log('error') };
  };

  const statusItem = (name, alignment, priority) => {
    if (typeof name !== 'string') [name, alignment, priority] = [`${id}.${host.items++}`, name, alignment];
    const item = { id: name, alignment: alignment ?? 1, priority, text: '', tooltip: undefined, command: undefined };
    let visible = false;
    const tell = () => host.status(name, visible && item.text ? { text: icons(item.text), tooltip: item.tooltip, command: item.command } : null);
    return new Proxy(item, {
      get: (o, key) => ({
        show: () => ((visible = true), tell()),
        hide: () => ((visible = false), tell()),
        dispose: () => ((visible = false), tell()),
      })[key] ?? o[key],
      set(o, key, value) {
        o[key] = value;
        if (visible) tell();
        return true;
      },
    });
  };

  const window = complete(host, 'window', {
    showInformationMessage: message(3),
    showWarningMessage: message(2),
    showErrorMessage: message(1),
    showQuickPick: pick,
    showInputBox: input,
    createQuickPick: () => quick('pick'),
    createInputBox: () => quick('input'),
    createOutputChannel: channel,
    createStatusBarItem: statusItem,
    setStatusBarMessage(text, until) {
      connection.notify('anycode/note', { text: icons(text) });
      const end = () => connection.notify('anycode/note', { text: '' });
      if (typeof until === 'number') setTimeout(end, until);
      else until?.then?.(end, end);
      return new t.Disposable(end);
    },
    async withProgress(options, task) {
      const token = `p${host.items++}`;
      const source = new t.CancellationTokenSource();
      let percentage = 0;
      const tell = (value) => connection.notify('$/progress', { token, value });
      tell({ kind: 'begin', title: icons(options.title ?? extension.name) });
      const report = ({ message: text, increment } = {}) => {
        percentage += increment ?? 0;
        tell({ kind: 'report', message: text, percentage: increment || percentage ? Math.min(100, Math.round(percentage)) : undefined });
      };
      try {
        return await task({ report }, source.token);
      } finally {
        tell({ kind: 'end' });
      }
    },
    withScmProgress: (task) => window.withProgress({}, task),
    get activeTextEditor() {
      return host.editor;
    },
    get visibleTextEditors() {
      return host.visible();
    },
    activeNotebookEditor: undefined,
    // Nothing leads from a browser back into an extension; sign-ins use a local address or a code.
    registerUriHandler: () => new t.Disposable(),
    // The shells in anyOS Studio do not tell what runs in them.
    onDidChangeTerminalShellIntegration: new t.EventEmitter().event,
    onDidStartTerminalShellExecution: new t.EventEmitter().event,
    onDidEndTerminalShellExecution: new t.EventEmitter().event,
    visibleNotebookEditors: [],
    get activeTerminal() {
      return host.terminals.active;
    },
    get terminals() {
      return host.terminals.all();
    },
    onDidOpenTerminal: host.terminals.opened.event,
    onDidCloseTerminal: host.terminals.closed.event,
    onDidChangeActiveTerminal: host.terminals.activeChanged.event,
    onDidChangeTerminalState: host.terminals.stateChanged.event,
    state: { focused: true, active: true },
    get activeColorTheme() {
      return { kind: host.shownDark ?? host.dark ? 2 : 1 };
    },
    tabGroups: complete(host, 'window.tabGroups', {
      get all() {
        return [this.activeTabGroup];
      },
      get activeTabGroup() {
        const tabs = [...host.documents.values()].map((d) => ({
          label: path.basename(d.fileName), input: new t.TabInputText(d.uri), isActive: d === host.editor?.document, isDirty: d.isDirty,
        }));
        tabs.push(...host.editors.tabs(), ...host.compare.tabs());
        return { isActive: true, viewColumn: 1, tabs, activeTab: tabs.find((x) => x.isActive) };
      },
      onDidChangeTabs: events.tabs.event,
      onDidChangeTabGroups: new t.EventEmitter().event,
      close: async (tabs) => {
        const pages = [tabs].flat().filter((tab) => tab.page);
        for (const { page } of pages) page.close();
        return pages.length > 0;
      },
    }),
    onDidChangeActiveTextEditor: events.editor.event,
    onDidChangeVisibleTextEditors: events.visible.event,
    onDidChangeTextEditorSelection: events.selection.event,
    onDidChangeWindowState: events.focus.event,
    onDidChangeActiveColorTheme: events.theme.event,
    showTextDocument: (what, options) => host.show(what, options),
    createTextEditorDecorationType: () => ({ key: `decoration${host.items++}`, dispose() {} }),
    showWorkspaceFolderPick: async () => host.folders[0],
    async showOpenDialog(options = {}) {
      const answer = await input({ title: options.title ?? options.openLabel, prompt: 'Path', value: options.defaultUri?.fsPath ?? host.root ?? '' });
      return answer ? [t.Uri.file(answer)] : undefined;
    },
    async showSaveDialog(options = {}) {
      const answer = await input({ title: options.title ?? options.saveLabel, prompt: 'Path', value: options.defaultUri?.fsPath ?? host.root ?? '' });
      return answer ? t.Uri.file(answer) : undefined;
    },
    createTerminal(options, shell, args) {
      const settings = typeof options === 'object' ? options : { name: options, shellPath: shell, shellArgs: args };
      return host.terminals.create(extension, settings);
    },
    registerTreeDataProvider(name, provider) {
      const view = host.views.register(extension, name, provider);
      return new t.Disposable(() => view.detach());
    },
    createTreeView: (name, options) => host.views.register(extension, name, options.treeDataProvider).api(),
    registerWebviewViewProvider: (name, provider) => host.webviews.provide(extension, name, provider),
    createWebviewPanel: (type, title, place, options) => host.webviews.panel(extension, type, title, place, options),
    registerCustomEditorProvider: (type, provider, options) => host.editors.register(extension, type, provider, options),
    // Pages are not opened again after a restart.
    registerWebviewPanelSerializer: () => new t.Disposable(),
  });

  const workspace = complete(host, 'workspace', {
    get workspaceFolders() {
      return host.folders.length ? host.folders : undefined;
    },
    get name() {
      return host.folders[0]?.name;
    },
    get rootPath() {
      return host.root;
    },
    workspaceFile: undefined,
    get textDocuments() {
      return [...host.documents.values(), ...host.editors.documents()];
    },
    notebookDocuments: [],
    get isTrusted() {
      return host.trusted;
    },
    onDidGrantWorkspaceTrust: events.trust.event,
    onDidOpenTextDocument: events.open.event,
    onDidCloseTextDocument: events.close.event,
    onDidChangeTextDocument: events.change.event,
    onDidSaveTextDocument: events.save.event,
    onWillSaveTextDocument: events.willSave.event,
    onDidChangeConfiguration: events.settings.event,
    onDidChangeWorkspaceFolders: new t.EventEmitter().event,
    onDidCreateFiles: events.created.event,
    onDidDeleteFiles: events.deleted.event,
    onDidRenameFiles: new t.EventEmitter().event,
    // anyOS Studio has no notebooks.
    onDidOpenNotebookDocument: new t.EventEmitter().event,
    onDidCloseNotebookDocument: new t.EventEmitter().event,
    onDidChangeNotebookDocument: new t.EventEmitter().event,
    onDidSaveNotebookDocument: new t.EventEmitter().event,
    onWillCreateFiles: new t.EventEmitter().event,
    onWillDeleteFiles: new t.EventEmitter().event,
    onWillRenameFiles: new t.EventEmitter().event,
    getConfiguration: (section, scope) => host.configuration(section, scope),
    getWorkspaceFolder: (uri) => host.folders.find((f) => uri.fsPath === f.uri.fsPath || uri.fsPath.startsWith(f.uri.fsPath + '/')),
    asRelativePath(what, withFolder) {
      const file = typeof what === 'string' ? what : what.fsPath;
      const folder = host.root;
      if (!folder || !file.startsWith(folder + '/')) return file;
      const name = file.slice(folder.length + 1);
      return withFolder ? `${host.folders[0].name}/${name}` : name;
    },
    updateWorkspaceFolders: () => false,
    openTextDocument: (what) => host.open(what),
    applyEdit: (edit) => host.applyEdit(edit),
    save: async (uri) => ((await host.documents.get(uri.toString())?.save()) ? uri : undefined),
    async saveAll() {
      const all = await Promise.all([...host.documents.values()].filter((d) => d.isDirty).map((d) => d.save()));
      return all.every(Boolean);
    },
    async findFiles(include, exclude, most, token) {
      const own = typeof include === 'object';
      const folder = own ? include.baseUri.fsPath : host.root;
      if (!folder) return [];
      const out = typeof exclude === 'object' ? exclude?.pattern : exclude;
      const files = await glob.find(folder, own ? include.pattern : include, out, most, token);
      return files.map((f) => t.Uri.file(f));
    },
    findTextInFiles: undefined,
    createFileSystemWatcher: (pattern, noCreate, noChange, noDelete) => host.watch(pattern, { noCreate, noChange, noDelete }),
    registerTextDocumentContentProvider(scheme, provider) {
      host.contents.set(scheme, provider);
      const heard = provider.onDidChange?.((uri) => host.compare.touched(uri));
      return new t.Disposable(() => {
        heard?.dispose();
        host.contents.delete(scheme);
      });
    },
    fs: fileSystem(host),
    registerFileSystemProvider(scheme, provider, options = {}) {
      if (scheme === 'file' || host.files.has(scheme)) throw new Error(`a file system for ${scheme} exists already`);
      host.files.set(scheme, { provider, options });
      const heard = provider.onDidChangeFile?.((all) => {
        for (const { uri } of all) host.compare.touched(uri);
      });
      return new t.Disposable(() => {
        heard?.dispose();
        host.files.delete(scheme);
      });
    },
    encode: async (text) => new Uint8Array(Buffer.from(text, 'utf8')),
    decode: async (bytes) => Buffer.from(bytes).toString('utf8'),
  });

  const two = (kind) => (selector, provider, ...rest) => at(kind)(selector, provider, ...rest);
  const languages = complete(host, 'languages', {
    getLanguages: async () => [...host.languages.ids],
    async setTextDocumentLanguage(document, languageId) {
      events.close.fire(document);
      document.languageId = languageId;
      events.open.fire(document);
      host.activate(`onLanguage:${languageId}`);
      return document;
    },
    match: (selector, document) => score(selector, document),
    createDiagnosticCollection: (name) => providers.collection(name),
    getDiagnostics: (uri) => providers.diagnostics(uri),
    onDidChangeDiagnostics: providers.changed.event,
    createLanguageStatusItem: (name) => withDispose(host, `languages.createLanguageStatusItem(${name})`),
    setLanguageConfiguration: () => new t.Disposable(),
    registerCompletionItemProvider: two('Completion'),
    registerInlineCompletionItemProvider: two('InlineCompletion'),
    registerHoverProvider: two('Hover'),
    registerDefinitionProvider: two('Definition'),
    registerDeclarationProvider: two('Declaration'),
    registerImplementationProvider: two('Implementation'),
    registerTypeDefinitionProvider: two('TypeDefinition'),
    registerReferenceProvider: two('References'),
    registerRenameProvider: two('Rename'),
    registerSignatureHelpProvider: two('SignatureHelp'),
    registerDocumentFormattingEditProvider: two('Format'),
    registerDocumentRangeFormattingEditProvider: two('RangeFormat'),
    registerOnTypeFormattingEditProvider: two('OnTypeFormat'),
    registerCodeActionsProvider: two('CodeActions'),
    registerCodeLensProvider: two('CodeLens'),
    registerDocumentSymbolProvider: two('DocumentSymbols'),
    registerWorkspaceSymbolProvider: (provider) => providers.register('WorkspaceSymbols', '*', provider),
    registerDocumentLinkProvider: two('DocumentLink'),
    registerDocumentHighlightProvider: two('Highlight'),
    registerColorProvider: two('Color'),
    registerFoldingRangeProvider: two('FoldingRange'),
    registerSelectionRangeProvider: two('SelectionRange'),
    registerInlayHintsProvider: two('InlayHints'),
    registerDocumentSemanticTokensProvider: two('SemanticTokens'),
    registerDocumentRangeSemanticTokensProvider: two('RangeSemanticTokens'),
    registerCallHierarchyProvider: two('CallHierarchy'),
    registerTypeHierarchyProvider: two('TypeHierarchy'),
    registerLinkedEditingRangeProvider: two('LinkedEditing'),
    registerInlineValuesProvider: two('InlineValues'),
    registerEvaluatableExpressionProvider: two('EvaluatableExpression'),
    registerDocumentDropEditProvider: two('DocumentDrop'),
    registerDocumentPasteEditProvider: two('DocumentPaste'),
  });

  const env = complete(host, 'env', {
    appName: 'anyOS Studio',
    appRoot: host.home,
    appHost: 'desktop',
    language: host.locale,
    uriScheme: 'anycode',
    uiKind: 1,
    remoteName: undefined,
    shell: '/bin/bash',
    // Made up for this installation, it says nothing about the machine.
    machineId: host.machineId,
    sessionId: host.sessionId,
    isNewAppInstall: false,
    isTelemetryEnabled: false,
    onDidChangeTelemetryEnabled: new t.EventEmitter().event,
    onDidChangeShell: new t.EventEmitter().event,
    logLevel: 3,
    onDidChangeLogLevel: new t.EventEmitter().event,
    createTelemetryLogger: () => ({
      logUsage() {}, logError() {}, dispose() {},
      isUsageEnabled: false, isErrorsEnabled: false, onDidChangeEnableStates: new t.EventEmitter().event,
    }),
    clipboard: {
      readText: async () => (await connection.request('anycode/clipboard', {})) ?? '',
      writeText: (text) => connection.request('anycode/clipboard', { text }),
    },
    openExternal: async (uri) => {
      connection.notify('window/showDocument', { uri: await short(written(uri)), external: true });
      return true;
    },
    asExternalUri: async (uri) => uri,
  });

  const extensions = complete(host, 'extensions', {
    get all() {
      return host.extensions.map((e) => e.api);
    },
    getExtension: (name) => host.find(name)?.api,
    onDidChange: new t.EventEmitter().event,
  });

  const tasks = complete(host, 'tasks', {
    taskExecutions: [],
    registerTaskProvider: () => new t.Disposable(),
    fetchTasks: async () => [],
    onDidStartTask: events.taskStart.event,
    onDidEndTask: events.taskEnd.event,
    onDidStartTaskProcess: events.taskStart.event,
    onDidEndTaskProcess: events.taskExit.event,
    executeTask: async (task) => runTask(host, extension, task),
  });

  const none = () => new t.Disposable();
  const never = () => new t.EventEmitter().event;
  const sessions = host.debug;
  const debug = complete(host, 'debug', {
    get activeDebugSession() {
      return sessions.active?.api;
    },
    activeStackItem: undefined,
    activeDebugConsole: { append: (text) => sessions.write(String(text)), appendLine: (text) => sessions.write(`${text}\n`) },
    get breakpoints() {
      return sessions.wanted.map((b) =>
        new t.SourceBreakpoint(new t.Location(t.Uri.file(b.path), new t.Position(b.line, 0)), b.enabled, b.condition || undefined, b.hits > 1 ? `${b.hits}` : undefined, b.message || undefined));
    },
    registerDebugConfigurationProvider: (type, provider) => sessions.register(sessions.providers, type, provider),
    registerDebugAdapterDescriptorFactory: (type, factory) => sessions.register(sessions.factories, type, factory),
    registerDebugAdapterTrackerFactory: (type, factory) => sessions.register(sessions.trackers, type, factory),
    onDidStartDebugSession: sessions.events.started.event,
    onDidTerminateDebugSession: sessions.events.ended.event,
    onDidChangeActiveDebugSession: sessions.events.active.event,
    onDidReceiveDebugSessionCustomEvent: sessions.events.custom.event,
    onDidChangeBreakpoints: sessions.events.breakpoints.event,
    onDidChangeActiveStackItem: never(),
    addBreakpoints() {},
    removeBreakpoints() {},
    stopDebugging: async (session) => (sessions.sessions.find((x) => x.api === session) ?? sessions.root)?.stop(),
    startDebugging: (folder, configuration, options) => sessions.request(configuration, options),
  });

  const l10n = {
    bundle: extension.translations,
    uri: undefined,
    t(text, ...args) {
      if (typeof text === 'object') [text, args] = [text.message, [text.args ?? []].flat(0)];
      const values = args.length === 1 && typeof args[0] === 'object' ? args[0] : args;
      const known = extension.translations?.[text];
      const template = (typeof known === 'string' ? known : known?.message) ?? String(text);
      return template.replace(/\{(\w+)\}/g, (all, key) => values[key] ?? all);
    },
  };

  const authentication = complete(host, 'authentication', {
    onDidChangeSessions: never(),
    registerAuthenticationProvider: none,
    getAccounts: async () => [],
    async getSession(provider, scopes, options) {
      if (options?.createIfNone || options?.forceNewSession) throw new Error(`anyOS Studio cannot sign in to ${provider}`);
      return undefined;
    },
  });

  const api = { ...t, version: VERSION, commands, window, workspace, languages, env, extensions, tasks, debug, l10n, authentication };
  api.tests = complete(host, 'tests', { createTestController: (name, label) => host.tests.create(name, label) });
  for (const name of ['scm', 'comments', 'notebooks', 'chat', 'lm', 'interactive', 'ai']) api[name] = complete(host, name, {});
  return complete(host, 'vscode', api);
}

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
/** Signs like $(check) have no picture here, and the fonts have no ornamental stars. */
const icons = (label) => String(label ?? '').replace(/\$\([\w-]+(~spin)?\)\s*/g, '').trim().replace(/^[\u2720-\u274b]\s*(?=\S)/, '');
const show = (value) => (value instanceof Error ? value.stack : typeof value === 'string' ? value : JSON.stringify(value));

const problem = (error, uri) => {
  const { FileSystemError: E } = t;
  const kind = { ENOENT: 'FileNotFound', EEXIST: 'FileExists', ENOTDIR: 'FileNotADirectory', EISDIR: 'FileIsADirectory', EACCES: 'NoPermissions', EPERM: 'NoPermissions' }[error.code];
  return kind ? E[kind](uri) : new E(error.message);
};
const kindOf = (e) => (e.isDirectory() ? 2 : e.isFile() ? 1 : 0) | (e.isSymbolicLink() ? 64 : 0);
/** Files of the project, and those that extensions make up (`registerFileSystemProvider`). */
function fileSystem(host) {
  const guard = (name, run) => async (uri, ...rest) => {
    const { provider } = host.files.get(uri.scheme) ?? {};
    if (provider) return name === 'copy' && !provider.copy ? provider.writeFile(rest[0], await provider.readFile(uri), { create: true, overwrite: true }) : provider[name](uri, ...(rest.length ? rest : [{}]));
    if (uri.scheme !== 'file') throw t.FileSystemError.Unavailable(uri);
    try {
      return await run(uri.fsPath, ...rest);
    } catch (error) {
      throw problem(error, uri);
    }
  };
  return {
    readFile: guard('readFile', async (file) => new Uint8Array(await fs.promises.readFile(file))),
    writeFile: guard('writeFile', async (file, data) => {
      await fs.promises.mkdir(path.dirname(file), { recursive: true });
      await fs.promises.writeFile(file, data);
    }),
    stat: guard('stat', async (file) => {
      const s = await fs.promises.stat(file);
      return { type: kindOf(s), ctime: s.ctimeMs, mtime: s.mtimeMs, size: s.size };
    }),
    readDirectory: guard('readDirectory', async (folder) => (await fs.promises.readdir(folder, { withFileTypes: true })).map((e) => [e.name, kindOf(e)])),
    createDirectory: guard('createDirectory', (folder) => fs.promises.mkdir(folder, { recursive: true }).then(() => {})),
    delete: guard('delete', (file, options) => fs.promises.rm(file, { recursive: !!options?.recursive })),
    rename: guard('rename', async (file, to, options) => {
      if (!options?.overwrite && fs.existsSync(to.fsPath)) throw t.FileSystemError.FileExists(to);
      await fs.promises.rename(file, to.fsPath);
    }),
    copy: guard('copy', (file, to, options) => fs.promises.cp(file, to.fsPath, { recursive: true, force: !!options?.overwrite, errorOnExist: true })),
    isWritableFileSystem: (scheme) => (scheme === 'file' ? true : host.files.has(scheme) ? !host.files.get(scheme).options.isReadonly : undefined),
  };
}

/** Commands of extensions run here, their output goes to the output view. */
function launch(host, name, program, args, options) {
  const channel = (text) => host.connection.notify('anycode/output', { channel: name, text: String(text) });
  host.connection.notify('anycode/output', { channel: name, show: true });
  const env = { ...process.env, ...Object.fromEntries(Object.entries(options.env ?? {}).filter(([, v]) => v !== null)) };
  const cwd = options.cwd?.fsPath ?? options.cwd ?? host.root;
  const child = spawn(program, args, { cwd, env, stdio: ['pipe', 'pipe', 'pipe'] });
  child.stdout.on('data', channel);
  child.stderr.on('data', channel);
  child.on('error', (error) => channel(`${error.message}\n`));
  child.stdin.on('error', () => {});
  return child;
}

const quoted = (word) => {
  const value = typeof word === 'string' ? word : word.value;
  return /^[\w@%+=:,./-]+$/.test(value) ? value : `'${value.replace(/'/g, `'\\''`)}'`;
};

async function runTask(host, extension, task) {
  const { events } = host;
  const execution = { task, terminate() {} };
  const { process: program, args = [], commandLine, command, options = {} } = task.execution ?? {};
  if (!program && !command && !commandLine) throw new Error(`The task ${task.name} cannot run in anyOS Studio`);
  const line = commandLine ?? [command, ...args].filter(Boolean).map(quoted).join(' ');
  const child = program
    ? launch(host, task.name, program, args, options)
    : launch(host, task.name, '/bin/bash', ['-c', line], options);
  execution.terminate = () => child.kill();
  events.taskStart.fire({ execution, processId: child.pid });
  child.on('close', (exitCode) => {
    events.taskExit.fire({ execution, exitCode: exitCode ?? undefined });
    events.taskEnd.fire({ execution });
  });
  return execution;
}

module.exports = { create, VERSION, icons };
