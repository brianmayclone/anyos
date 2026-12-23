// The data types of the extension API.
'use strict';
const path = require('node:path').posix;

const list = (...names) => {
  const out = {};
  names.forEach((name, i) => (out[(out[name] = i)] = name));
  return out;
};
const values = (map) => {
  const out = { ...map };
  for (const [name, value] of Object.entries(map)) if (typeof value === 'number') out[value] = name;
  return out;
};

class Disposable {
  static from(...items) {
    return new Disposable(() => items.forEach((i) => i?.dispose?.()));
  }
  constructor(run) {
    this.run = run;
  }
  dispose() {
    const run = this.run;
    this.run = undefined;
    return run?.();
  }
  [Symbol.dispose]() {
    this.dispose();
  }
}

class EventEmitter {
  constructor() {
    this.listeners = new Set();
    this.event = (listener, self, disposables) => {
      const entry = { listener, self };
      this.listeners.add(entry);
      const out = new Disposable(() => this.listeners.delete(entry));
      if (Array.isArray(disposables)) disposables.push(out);
      else disposables?.add?.(out);
      return out;
    };
  }
  fire(data) {
    for (const { listener, self } of [...this.listeners]) {
      try {
        const result = listener.call(self, data);
        if (typeof result?.catch === 'function') result.catch((e) => console.error(e));
      } catch (error) {
        console.error(error);
      }
    }
  }
  dispose() {
    this.listeners.clear();
  }
}

class CancellationTokenSource {
  constructor(parent) {
    this.emitter = new EventEmitter();
    const source = this;
    this.token = {
      isCancellationRequested: false,
      // Whoever comes late still has to hear of it.
      onCancellationRequested(listener, self, disposables) {
        if (!this.isCancellationRequested) return source.emitter.event(listener, self, disposables);
        const timer = setTimeout(() => listener.call(self), 0);
        return new Disposable(() => clearTimeout(timer));
      },
    };
    this.link = parent?.onCancellationRequested(() => this.cancel());
  }
  cancel() {
    if (this.token.isCancellationRequested) return;
    this.token.isCancellationRequested = true;
    this.emitter.fire();
  }
  dispose(cancel) {
    if (cancel) this.cancel();
    this.link?.dispose();
    this.emitter.dispose();
  }
}

class CancellationError extends Error {
  constructor() {
    super('Canceled');
    this.name = 'Canceled';
  }
}

const decode = (text) => {
  try {
    return decodeURIComponent(text);
  } catch {
    return text;
  }
};
const encode = (text, keep) =>
  encodeURIComponent(text)
    .replace(/[!'()*]/g, (c) => '%' + c.charCodeAt(0).toString(16).toUpperCase())
    .replace(keep, decodeURIComponent);

class Uri {
  static parse(text, strict) {
    const m = /^(?:([^:/?#]+):)?(?:\/\/([^/?#]*))?([^?#]*)(?:\?([^#]*))?(?:#(.*))?$/s.exec(String(text));
    if (strict && !m[1]) throw new Error(`Scheme is missing: ${text}`);
    const uri = new Uri(m[1] || 'file', decode(m[2] || ''), decode(m[3] || ''), decode(m[4] || ''), decode(m[5] || ''));
    // Taking an address apart loses which of its signs were encoded.
    if (m[1]) Object.defineProperty(uri, Symbol.for('anycode.written'), { value: String(text) });
    return uri;
  }
  static file(file) {
    let authority = '';
    let name = file.startsWith('/') ? file : '/' + file;
    if (name.startsWith('//')) {
      const end = name.indexOf('/', 2);
      authority = end < 0 ? name.slice(2) : name.slice(2, end);
      name = end < 0 ? '/' : name.slice(end);
    }
    return new Uri('file', authority, name, '', '');
  }
  static from(parts) {
    return new Uri(parts.scheme, parts.authority || '', parts.path || '', parts.query || '', parts.fragment || '');
  }
  static joinPath(uri, ...parts) {
    if (!uri.path) throw new Error('The address has no path');
    return uri.with({ path: path.join(uri.path, ...parts) });
  }
  static revive(data) {
    return data instanceof Uri || !data ? data : Uri.from(data);
  }
  static isUri(thing) {
    return thing instanceof Uri;
  }
  constructor(scheme, authority, name, query, fragment) {
    if ((scheme === 'file' || scheme === 'http' || scheme === 'https') && !name.startsWith('/')) name = '/' + name;
    Object.assign(this, { scheme, authority, path: name, query, fragment });
  }
  get fsPath() {
    return this.authority && this.scheme === 'file' ? `//${this.authority}${this.path}` : this.path;
  }
  with(change) {
    const pick = (name) => (change[name] === undefined ? this[name] : change[name] || '');
    return new Uri(pick('scheme'), pick('authority'), pick('path'), pick('query'), pick('fragment'));
  }
  toString(raw) {
    const text = raw ? (t) => t : encode;
    let out = `${this.scheme}:`;
    if (this.authority || this.scheme === 'file') out += '//';
    out += text(this.authority.toLowerCase(), /%3A|%40|%5B|%5D/gi) + text(this.path, /%2F/gi);
    if (this.query) out += '?' + text(this.query, /%2F/gi);
    if (this.fragment) out += '#' + text(this.fragment, /%2F/gi);
    return out;
  }
  toJSON() {
    const { scheme, authority, path: name, query, fragment, fsPath } = this;
    return { $mid: 1, scheme, authority, path: name, query, fragment, fsPath, external: this.toString() };
  }
}

class Position {
  static Min(...all) {
    return all.reduce((a, b) => (b.isBefore(a) ? b : a));
  }
  static Max(...all) {
    return all.reduce((a, b) => (b.isAfter(a) ? b : a));
  }
  static of(p) {
    return p instanceof Position ? p : new Position(p.line, p.character);
  }
  constructor(line, character) {
    if (line < 0 || character < 0) throw new Error('A position cannot be negative');
    this.line = line;
    this.character = character;
  }
  compareTo(other) {
    return this.line - other.line || this.character - other.character;
  }
  isBefore(other) {
    return this.compareTo(other) < 0;
  }
  isBeforeOrEqual(other) {
    return this.compareTo(other) <= 0;
  }
  isAfter(other) {
    return this.compareTo(other) > 0;
  }
  isAfterOrEqual(other) {
    return this.compareTo(other) >= 0;
  }
  isEqual(other) {
    return this.compareTo(other) === 0;
  }
  translate(lines = 0, characters = 0) {
    if (typeof lines === 'object') ({ lineDelta: lines = 0, characterDelta: characters = 0 } = lines);
    return new Position(this.line + lines, this.character + characters);
  }
  with(line = this.line, character = this.character) {
    if (typeof line === 'object') ({ line = this.line, character = this.character } = line);
    return new Position(line, character);
  }
}

class Range {
  static of(r) {
    return r instanceof Range ? r : new Range(Position.of(r.start), Position.of(r.end));
  }
  constructor(a, b, c, d) {
    const start = typeof a === 'number' ? new Position(a, b) : Position.of(a);
    const end = typeof a === 'number' ? new Position(c, d) : Position.of(b);
    [this.start, this.end] = end.isBefore(start) ? [end, start] : [start, end];
  }
  get isEmpty() {
    return this.start.isEqual(this.end);
  }
  get isSingleLine() {
    return this.start.line === this.end.line;
  }
  contains(what) {
    if (what.start) return this.contains(what.start) && this.contains(what.end);
    return this.start.isBeforeOrEqual(what) && this.end.isAfterOrEqual(what);
  }
  isEqual(other) {
    return this.start.isEqual(other.start) && this.end.isEqual(other.end);
  }
  intersection(other) {
    const start = Position.Max(this.start, other.start);
    const end = Position.Min(this.end, other.end);
    return start.isAfter(end) ? undefined : new Range(start, end);
  }
  union(other) {
    return new Range(Position.Min(this.start, other.start), Position.Max(this.end, other.end));
  }
  with(start = this.start, end = this.end) {
    if (start && !(start instanceof Position)) ({ start = this.start, end = this.end } = start);
    return new Range(start, end);
  }
  toJSON() {
    return [this.start, this.end];
  }
}

class Selection extends Range {
  constructor(a, b, c, d) {
    super(a, b, c, d);
    this.anchor = typeof a === 'number' ? new Position(a, b) : Position.of(a);
    this.active = typeof a === 'number' ? new Position(c, d) : Position.of(b);
  }
  get isReversed() {
    return this.active.isBefore(this.anchor);
  }
}

class TextEdit {
  static replace(range, text) {
    return new TextEdit(range, text);
  }
  static insert(position, text) {
    return new TextEdit(new Range(position, position), text);
  }
  static delete(range) {
    return new TextEdit(range, '');
  }
  static setEndOfLine(kind) {
    const edit = new TextEdit(new Range(0, 0, 0, 0), '');
    edit.newEol = kind;
    return edit;
  }
  constructor(range, text) {
    this.range = range;
    this.newText = text ?? '';
  }
}

class SnippetTextEdit {
  static replace(range, snippet) {
    return new SnippetTextEdit(range, snippet);
  }
  static insert(position, snippet) {
    return new SnippetTextEdit(new Range(position, position), snippet);
  }
  constructor(range, snippet) {
    this.range = range;
    this.snippet = snippet;
  }
}

class WorkspaceEdit {
  constructor() {
    this.texts = new Map();
    this.files = [];
  }
  get size() {
    return this.texts.size + this.files.length;
  }
  slot(uri) {
    const key = uri.toString();
    if (!this.texts.has(key)) this.texts.set(key, { uri, edits: [] });
    return this.texts.get(key).edits;
  }
  replace(uri, range, text) {
    this.slot(uri).push(new TextEdit(range, text));
  }
  insert(uri, position, text) {
    this.slot(uri).push(TextEdit.insert(position, text));
  }
  delete(uri, range) {
    this.slot(uri).push(TextEdit.delete(range));
  }
  has(uri) {
    return this.texts.has(uri.toString());
  }
  set(uri, edits) {
    this.texts.delete(uri.toString());
    // An entry may come together with a description of the change.
    for (const edit of edits ?? []) this.slot(uri).push(Array.isArray(edit) ? edit[0] : edit);
  }
  get(uri) {
    return this.texts.get(uri.toString())?.edits ?? [];
  }
  entries() {
    return [...this.texts.values()].map(({ uri, edits }) => [uri, edits]);
  }
  createFile(uri, options) {
    this.files.push({ kind: 'create', uri, options });
  }
  deleteFile(uri, options) {
    this.files.push({ kind: 'delete', uri, options });
  }
  renameFile(oldUri, newUri, options) {
    this.files.push({ kind: 'rename', oldUri, newUri, options });
  }
}

class SnippetString {
  static isSnippetString(thing) {
    return thing instanceof SnippetString;
  }
  constructor(value) {
    this.value = value || '';
    this.stop = 1;
  }
  appendText(text) {
    this.value += text.replace(/[$}\\]/g, '\\$&');
    return this;
  }
  appendTabstop(number = this.stop++) {
    this.value += '$' + number;
    return this;
  }
  appendPlaceholder(value, number = this.stop++) {
    if (typeof value === 'function') {
      const inner = new SnippetString();
      inner.stop = this.stop;
      value(inner);
      this.stop = inner.stop;
      value = inner.value;
    } else {
      value = value.replace(/[$}\\]/g, '\\$&');
    }
    this.value += `\${${number}:${value}}`;
    return this;
  }
  appendChoice(choices, number = this.stop++) {
    this.value += `\${${number}|${choices.map((c) => c.replace(/[|\\,]/g, '\\$&')).join(',')}|}`;
    return this;
  }
  appendVariable(name, value) {
    this.value += value ? `\${${name}:${value}}` : `\${${name}}`;
    return this;
  }
}

class MarkdownString {
  constructor(value = '', icons = false) {
    this.value = value;
    this.supportThemeIcons = icons;
    this.isTrusted = undefined;
    this.supportHtml = false;
  }
  appendText(text) {
    this.value += text.replace(/[\\`*_{}[\]()#+\-!~]/g, '\\$&').replace(/\n/g, '\n\n');
    return this;
  }
  appendMarkdown(text) {
    this.value += text;
    return this;
  }
  appendCodeblock(code, language = '') {
    this.value += `\n\`\`\`${language}\n${code}\n\`\`\`\n`;
    return this;
  }
}

class Diagnostic {
  constructor(range, message, severity = 0) {
    Object.assign(this, { range, message, severity, source: undefined, code: undefined });
  }
}

class CodeActionKind {
  constructor(value) {
    this.value = value;
  }
  append(part) {
    return new CodeActionKind(this.value ? `${this.value}.${part}` : part);
  }
  contains(other) {
    return !this.value || other.value === this.value || other.value.startsWith(this.value + '.');
  }
  intersects(other) {
    return this.contains(other) || other.contains(this);
  }
}
for (const [name, value] of Object.entries({
  Empty: '',
  QuickFix: 'quickfix',
  Refactor: 'refactor',
  RefactorExtract: 'refactor.extract',
  RefactorInline: 'refactor.inline',
  RefactorMove: 'refactor.move',
  RefactorRewrite: 'refactor.rewrite',
  Source: 'source',
  SourceOrganizeImports: 'source.organizeImports',
  SourceFixAll: 'source.fixAll',
  Notebook: 'notebook',
})) {
  CodeActionKind[name] = new CodeActionKind(value);
}

// Plain records: the constructor takes these fields in this order.
const record = (name, ...fields) =>
  ({
    [name]: class {
      constructor(...given) {
        fields.forEach((field, i) => (this[field] = given[i]));
      }
    },
  })[name];

const TestCoverageCount = record('TestCoverageCount', 'covered', 'total');
const BranchCoverage = record('BranchCoverage', 'executed', 'location', 'label');
const DeclarationCoverage = record('DeclarationCoverage', 'name', 'executed', 'location');
const StatementCoverage = class StatementCoverage {
  constructor(executed, location, branches = []) {
    Object.assign(this, { executed, location, branches });
  }
};

const Location = class Location {
  constructor(uri, place) {
    this.uri = uri;
    this.range = place instanceof Position ? new Range(place, place) : place;
  }
};
const Hover = class Hover {
  constructor(contents, range) {
    this.contents = Array.isArray(contents) ? contents : [contents];
    this.range = range;
  }
};
class CompletionList {
  constructor(items = [], incomplete = false) {
    this.items = items;
    this.isIncomplete = incomplete;
  }
}
class DocumentSymbol {
  constructor(name, detail, kind, range, selectionRange) {
    Object.assign(this, { name, detail, kind, range, selectionRange, children: [], tags: [] });
  }
}
class SymbolInformation {
  constructor(name, kind, container, location, uri) {
    const place = location instanceof Range ? new Location(uri, location) : location;
    Object.assign(this, { name, kind, containerName: container ?? '', location: place });
  }
}
class SignatureHelp {
  constructor() {
    Object.assign(this, { signatures: [], activeSignature: 0, activeParameter: 0 });
  }
}
class SignatureInformation {
  constructor(label, documentation) {
    Object.assign(this, { label, documentation, parameters: [] });
  }
}
class SemanticTokensLegend {
  constructor(types, modifiers = []) {
    this.tokenTypes = types;
    this.tokenModifiers = modifiers;
  }
}
class SemanticTokensBuilder {
  constructor(legend) {
    this.legend = legend;
    this.tokens = [];
  }
  push(...given) {
    if (typeof given[0] === 'object') {
      const [range, type, modifiers = []] = given;
      const bits = modifiers.reduce((b, m) => b | (1 << this.legend.tokenModifiers.indexOf(m)), 0);
      const { start, end } = range;
      given = [start.line, start.character, end.character - start.character, this.legend.tokenTypes.indexOf(type), bits];
    }
    this.tokens.push([...given, 0].slice(0, 5));
  }
  build(resultId) {
    const data = [];
    let line = 0;
    let start = 0;
    for (const t of this.tokens.sort((a, b) => a[0] - b[0] || a[1] - b[1])) {
      data.push(t[0] - line, t[0] === line ? t[1] - start : t[1], t[2], t[3], t[4]);
      [line, start] = t;
    }
    return { data: new Uint32Array(data), resultId };
  }
}
class FileSystemError extends Error {
  constructor(what, code = 'Unknown') {
    super(what?.toString?.() ?? code);
    this.name = code;
    this.code = code;
  }
}
for (const code of ['FileNotFound', 'FileExists', 'FileNotADirectory', 'FileIsADirectory', 'NoPermissions', 'Unavailable']) {
  FileSystemError[code] = (what) => new FileSystemError(what, code);
}
class ThemeIcon {
  constructor(id, color) {
    this.id = id;
    this.color = color;
  }
}
ThemeIcon.File = new ThemeIcon('file');
ThemeIcon.Folder = new ThemeIcon('folder');
class TreeItem {
  constructor(what, state = 0) {
    if (what instanceof Uri) this.resourceUri = what;
    else this.label = what;
    this.collapsibleState = state;
  }
}
class RelativePattern {
  constructor(base, pattern) {
    this.baseUri = typeof base === 'string' ? Uri.file(base) : (base.uri ?? base);
    this.pattern = pattern;
  }
  get base() {
    return this.baseUri.fsPath;
  }
}
class ShellExecution {
  constructor(command, args, options) {
    if (Array.isArray(args)) Object.assign(this, { command, args, options });
    else Object.assign(this, { commandLine: command, options: args });
  }
}
class ProcessExecution {
  constructor(program, args, options) {
    const some = Array.isArray(args);
    Object.assign(this, { process: program, args: some ? args : [], options: some ? options : args });
  }
}
class Task {
  constructor(definition, scope, name, source, execution, matchers) {
    // There is an old form without a scope.
    if (typeof scope === 'string') [scope, name, source, execution, matchers] = [2, scope, name, source, execution];
    const problemMatchers = [matchers ?? []].flat();
    Object.assign(this, { definition, scope, name, source, execution, problemMatchers });
    Object.assign(this, { isBackground: false, presentationOptions: {}, runOptions: {} });
  }
}
class TaskGroup {
  constructor(id, label) {
    this.id = id;
    this.label = label;
  }
}
for (const id of ['Clean', 'Build', 'Rebuild', 'Test']) TaskGroup[id] = new TaskGroup(id.toLowerCase(), id);

module.exports = {
  Disposable,
  EventEmitter,
  CancellationTokenSource,
  CancellationError,
  Uri,
  Position,
  Range,
  Selection,
  TextEdit,
  SnippetTextEdit,
  WorkspaceEdit,
  SnippetString,
  MarkdownString,
  Diagnostic,
  CodeActionKind,
  Location,
  Hover,
  CompletionList,
  DocumentSymbol,
  SymbolInformation,
  SignatureHelp,
  SignatureInformation,
  SemanticTokensLegend,
  SemanticTokensBuilder,
  FileSystemError,
  ThemeIcon,
  TreeItem,
  RelativePattern,
  ShellExecution,
  ProcessExecution,
  Task,
  TaskGroup,
  CompletionItem: record('CompletionItem', 'label', 'kind'),
  CodeAction: record('CodeAction', 'title', 'kind'),
  CodeLens: class CodeLens {
    constructor(range, command) {
      this.range = range;
      this.command = command;
    }
    get isResolved() {
      return !!this.command;
    }
  },
  DiagnosticRelatedInformation: record('DiagnosticRelatedInformation', 'location', 'message'),
  ParameterInformation: record('ParameterInformation', 'label', 'documentation'),
  DocumentHighlight: class DocumentHighlight {
    constructor(range, kind = 0) {
      this.range = range;
      this.kind = kind;
    }
  },
  DocumentLink: record('DocumentLink', 'range', 'target'),
  FoldingRange: record('FoldingRange', 'start', 'end', 'kind'),
  SelectionRange: record('SelectionRange', 'range', 'parent'),
  InlayHint: record('InlayHint', 'position', 'label', 'kind'),
  InlayHintLabelPart: record('InlayHintLabelPart', 'value'),
  InlineValueText: record('InlineValueText', 'range', 'text'),
  InlineValueVariableLookup: record('InlineValueVariableLookup', 'range', 'variableName', 'caseSensitiveLookup'),
  InlineValueEvaluatableExpression: record('InlineValueEvaluatableExpression', 'range', 'expression'),
  EvaluatableExpression: record('EvaluatableExpression', 'range', 'expression'),
  InlineCompletionItem: record('InlineCompletionItem', 'insertText', 'range', 'command'),
  InlineCompletionList: record('InlineCompletionList', 'items'),
  LinkedEditingRanges: record('LinkedEditingRanges', 'ranges', 'wordPattern'),
  SemanticTokens: record('SemanticTokens', 'data', 'resultId'),
  SemanticTokensEdit: record('SemanticTokensEdit', 'start', 'deleteCount', 'data'),
  SemanticTokensEdits: record('SemanticTokensEdits', 'edits', 'resultId'),
  Color: record('Color', 'red', 'green', 'blue', 'alpha'),
  ColorInformation: record('ColorInformation', 'range', 'color'),
  ColorPresentation: record('ColorPresentation', 'label'),
  CallHierarchyItem: record('CallHierarchyItem', 'kind', 'name', 'detail', 'uri', 'range', 'selectionRange'),
  CallHierarchyIncomingCall: record('CallHierarchyIncomingCall', 'from', 'fromRanges'),
  CallHierarchyOutgoingCall: record('CallHierarchyOutgoingCall', 'to', 'fromRanges'),
  TypeHierarchyItem: record('TypeHierarchyItem', 'kind', 'name', 'detail', 'uri', 'range', 'selectionRange'),
  DocumentDropEdit: record('DocumentDropEdit', 'insertText'),
  DocumentPasteEdit: record('DocumentPasteEdit', 'insertText', 'title', 'kind'),
  ThemeColor: record('ThemeColor', 'id'),
  FileDecoration: record('FileDecoration', 'badge', 'tooltip', 'color'),
  CustomExecution: record('CustomExecution', 'callback'),
  DebugAdapterExecutable: record('DebugAdapterExecutable', 'command', 'args', 'options'),
  DebugAdapterServer: record('DebugAdapterServer', 'port', 'host'),
  DebugAdapterNamedPipeServer: record('DebugAdapterNamedPipeServer', 'path'),
  DebugAdapterInlineImplementation: record('DebugAdapterInlineImplementation', 'implementation'),
  Breakpoint: record('Breakpoint', 'enabled', 'condition', 'hitCondition', 'logMessage'),
  SourceBreakpoint: record('SourceBreakpoint', 'location', 'enabled', 'condition', 'hitCondition', 'logMessage'),
  FunctionBreakpoint: record('FunctionBreakpoint', 'functionName', 'enabled', 'condition'),
  TabInputText: record('TabInputText', 'uri'),
  TabInputTextDiff: record('TabInputTextDiff', 'original', 'modified'),
  TabInputCustom: record('TabInputCustom', 'uri', 'viewType'),
  TabInputWebview: record('TabInputWebview', 'viewType'),
  TabInputNotebook: record('TabInputNotebook', 'uri', 'notebookType'),
  TabInputNotebookDiff: record('TabInputNotebookDiff', 'original', 'modified', 'notebookType'),
  TabInputTerminal: class TabInputTerminal {},
  NotebookRange: record('NotebookRange', 'start', 'end'),
  NotebookCellData: record('NotebookCellData', 'kind', 'value', 'languageId'),
  NotebookData: record('NotebookData', 'cells'),
  NotebookCellOutput: record('NotebookCellOutput', 'items', 'metadata'),
  NotebookCellOutputItem: class NotebookCellOutputItem {
    constructor(data, mime) {
      Object.assign(this, { data, mime });
    }
    static text(value, mime = 'text/plain') {
      return new NotebookCellOutputItem(new Uint8Array(Buffer.from(String(value))), mime);
    }
    static json(value, mime = 'text/x-json') {
      return NotebookCellOutputItem.text(JSON.stringify(value, undefined, '\t'), mime);
    }
    static stdout(value) {
      return NotebookCellOutputItem.text(value, 'application/vnd.code.notebook.stdout');
    }
    static stderr(value) {
      return NotebookCellOutputItem.text(value, 'application/vnd.code.notebook.stderr');
    }
    static error({ name, message, stack }) {
      return NotebookCellOutputItem.json({ name, message, stack }, 'application/vnd.code.notebook.error');
    }
  },
  NotebookEdit: class NotebookEdit {
    constructor(range, newCells) {
      Object.assign(this, { range, newCells });
    }
    static replaceCells(range, newCells) {
      return new NotebookEdit(range, newCells);
    }
    static insertCells(index, newCells) {
      return new NotebookEdit({ start: index, end: index }, newCells);
    }
    static deleteCells(range) {
      return new NotebookEdit(range, []);
    }
    static updateCellMetadata(index, newCellMetadata) {
      return Object.assign(new NotebookEdit({ start: index, end: index }, []), { newCellMetadata });
    }
    static updateNotebookMetadata(newNotebookMetadata) {
      return Object.assign(new NotebookEdit({ start: 0, end: 0 }, []), { newNotebookMetadata });
    }
  },
  TestTag: record('TestTag', 'id'),
  TestMessage: class TestMessage {
    constructor(message) {
      this.message = message;
    }
    static diff(message, expected, actual) {
      return Object.assign(new TestMessage(message), { expectedOutput: expected, actualOutput: actual });
    }
  },
  TestCoverageCount,
  FileCoverage: class FileCoverage {
    constructor(uri, statementCoverage, branchCoverage, declarationCoverage, includesTests = []) {
      Object.assign(this, { uri, statementCoverage, branchCoverage, declarationCoverage, includesTests });
    }
    static fromDetails(uri, details) {
      const count = (kind, parts) => {
        const all = parts.filter((p) => p instanceof kind);
        return new TestCoverageCount(all.filter((p) => p.executed).length, all.length);
      };
      const branches = details.flatMap((d) => d.branches ?? []);
      const file = new FileCoverage(uri, count(StatementCoverage, details), count(BranchCoverage, branches), count(DeclarationCoverage, details));
      file.detailedCoverage = details;
      return file;
    }
  },
  StatementCoverage,
  BranchCoverage,
  DeclarationCoverage,
  TestRunRequest: record('TestRunRequest', 'include', 'exclude', 'profile', 'continuous'),
  TelemetryTrustedValue: record('TelemetryTrustedValue', 'value'),
  DataTransferItem: record('DataTransferItem', 'value'),
  DataTransfer: Map,

  CompletionItemKind: list(
    'Text', 'Method', 'Function', 'Constructor', 'Field', 'Variable', 'Class', 'Interface', 'Module',
    'Property', 'Unit', 'Value', 'Enum', 'Keyword', 'Snippet', 'Color', 'File', 'Reference', 'Folder',
    'EnumMember', 'Constant', 'Struct', 'Event', 'Operator', 'TypeParameter', 'User', 'Issue',
  ),
  SymbolKind: list(
    'File', 'Module', 'Namespace', 'Package', 'Class', 'Method', 'Property', 'Field', 'Constructor',
    'Enum', 'Interface', 'Function', 'Variable', 'Constant', 'String', 'Number', 'Boolean', 'Array',
    'Object', 'Key', 'Null', 'EnumMember', 'Struct', 'Event', 'Operator', 'TypeParameter',
  ),
  DiagnosticSeverity: list('Error', 'Warning', 'Information', 'Hint'),
  DiagnosticTag: values({ Unnecessary: 1, Deprecated: 2 }),
  CompletionItemTag: values({ Deprecated: 1 }),
  SymbolTag: values({ Deprecated: 1 }),
  CompletionTriggerKind: list('Invoke', 'TriggerCharacter', 'TriggerForIncompleteCompletions'),
  SignatureHelpTriggerKind: values({ Invoke: 1, TriggerCharacter: 2, ContentChange: 3 }),
  CodeActionTriggerKind: values({ Invoke: 1, Automatic: 2 }),
  InlineCompletionTriggerKind: list('Invoke', 'Automatic'),
  DocumentHighlightKind: list('Text', 'Read', 'Write'),
  FoldingRangeKind: values({ Comment: 1, Imports: 2, Region: 3 }),
  InlayHintKind: values({ Type: 1, Parameter: 2 }),
  IndentAction: list('None', 'Indent', 'IndentOutdent', 'Outdent'),
  EndOfLine: values({ LF: 1, CRLF: 2 }),
  TextDocumentSaveReason: values({ Manual: 1, AfterDelay: 2, FocusOut: 3 }),
  TextDocumentChangeReason: values({ Undo: 1, Redo: 2 }),
  TextEditorRevealType: list('Default', 'InCenter', 'InCenterIfOutsideViewport', 'AtTop'),
  TextEditorSelectionChangeKind: values({ Keyboard: 1, Mouse: 2, Command: 3 }),
  TextEditorCursorStyle: values({ Line: 1, Block: 2, Underline: 3, LineThin: 4, BlockOutline: 5, UnderlineThin: 6 }),
  TextEditorLineNumbersStyle: list('Off', 'On', 'Relative', 'Interval'),
  DecorationRangeBehavior: list('OpenOpen', 'ClosedClosed', 'OpenClosed', 'ClosedOpen'),
  OverviewRulerLane: values({ Left: 1, Center: 2, Right: 4, Full: 7 }),
  ViewColumn: values({ Active: -1, Beside: -2, One: 1, Two: 2, Three: 3, Four: 4, Five: 5, Six: 6, Seven: 7, Eight: 8, Nine: 9 }),
  StatusBarAlignment: values({ Left: 1, Right: 2 }),
  ProgressLocation: values({ SourceControl: 1, Window: 10, Notification: 15 }),
  ConfigurationTarget: values({ Global: 1, Workspace: 2, WorkspaceFolder: 3 }),
  FileType: values({ Unknown: 0, File: 1, Directory: 2, SymbolicLink: 64 }),
  FilePermission: values({ Readonly: 1 }),
  FileChangeType: values({ Changed: 1, Created: 2, Deleted: 3 }),
  TreeItemCollapsibleState: list('None', 'Collapsed', 'Expanded'),
  TreeItemCheckboxState: list('Unchecked', 'Checked'),
  QuickPickItemKind: values({ Separator: -1, Default: 0 }),
  QuickInputButtonLocation: values({ Title: 1, Inline: 2 }),
  InputBoxValidationSeverity: values({ Info: 1, Warning: 2, Error: 3 }),
  ColorThemeKind: values({ Light: 1, Dark: 2, HighContrast: 3, HighContrastLight: 4 }),
  ExtensionKind: values({ UI: 1, Workspace: 2 }),
  ExtensionMode: values({ Production: 1, Development: 2, Test: 3 }),
  UIKind: values({ Desktop: 1, Web: 2 }),
  LogLevel: list('Off', 'Trace', 'Debug', 'Info', 'Warning', 'Error'),
  LanguageStatusSeverity: list('Information', 'Warning', 'Error'),
  EnvironmentVariableMutatorType: values({ Replace: 1, Append: 2, Prepend: 3 }),
  TerminalLocation: values({ Panel: 1, Editor: 2 }),
  TerminalExitReason: list('Unknown', 'Shutdown', 'Process', 'User', 'Extension'),
  TaskScope: values({ Global: 1, Workspace: 2 }),
  TaskRevealKind: values({ Always: 1, Silent: 2, Never: 3 }),
  TaskPanelKind: values({ Shared: 1, Dedicated: 2, New: 3 }),
  ShellQuoting: values({ Escape: 1, Strong: 2, Weak: 3 }),
  DebugConsoleMode: list('Separate', 'MergeWithParent'),
  DebugConfigurationProviderTriggerKind: values({ Initial: 1, Dynamic: 2 }),
  TestRunProfileKind: values({ Run: 1, Debug: 2, Coverage: 3 }),
  NotebookCellKind: values({ Markup: 1, Code: 2 }),
  NotebookEditorRevealType: list('Default', 'InCenter', 'InCenterIfOutsideViewport', 'AtTop'),
  CommentMode: list('Editing', 'Preview'),
  CommentThreadCollapsibleState: list('Collapsed', 'Expanded'),
  CommentThreadState: list('Unresolved', 'Resolved'),
};
