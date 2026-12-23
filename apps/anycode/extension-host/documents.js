// The files that are open in anyCode, as extensions see them.
'use strict';
const fs = require('node:fs');
const t = require('./types.js');

const WORD = /(-?\d*\.\d\w*)|([^`~!@#%^&*()\-=+[{\]}\\|;:'",.<>/?\s]+)/g;

class TextDocument {
  constructor(host, uri, languageId, version, text) {
    Object.assign(this, { uri, languageId, version, isDirty: false, isClosed: false });
    Object.defineProperty(this, 'host', { value: host });
    Object.defineProperty(this, 'lines', { value: null, writable: true });
    Object.defineProperty(this, 'text', { value: text, writable: true });
  }
  get fileName() {
    return this.uri.fsPath;
  }
  get isUntitled() {
    return this.uri.scheme === 'untitled';
  }
  get eol() {
    return this.text.includes('\r\n') ? 2 : 1;
  }
  get lineCount() {
    return this.starts().length;
  }
  starts() {
    if (!this.lines) {
      this.lines = [0];
      for (let i = this.text.indexOf('\n'); i >= 0; i = this.text.indexOf('\n', i + 1)) this.lines.push(i + 1);
    }
    return this.lines;
  }
  save() {
    return this.host.save(this);
  }
  getText(range) {
    if (!range) return this.text;
    const { start, end } = this.validateRange(range);
    return this.text.slice(this.offsetAt(start), this.offsetAt(end));
  }
  line(number) {
    const starts = this.starts();
    const end = number + 1 < starts.length ? starts[number + 1] - 1 : this.text.length;
    const text = this.text.slice(starts[number], end);
    return text.endsWith('\r') ? text.slice(0, -1) : text;
  }
  lineAt(place) {
    const lineNumber = typeof place === 'number' ? place : place.line;
    if (!(lineNumber >= 0 && lineNumber < this.lineCount)) throw new Error('Illegal value for `line`');
    const text = this.line(lineNumber);
    const first = /^\s*/.exec(text)[0].length;
    const last = lineNumber + 1 === this.lineCount;
    return {
      lineNumber,
      text,
      range: new t.Range(lineNumber, 0, lineNumber, text.length),
      rangeIncludingLineBreak: last
        ? new t.Range(lineNumber, 0, lineNumber, text.length)
        : new t.Range(lineNumber, 0, lineNumber + 1, 0),
      firstNonWhitespaceCharacterIndex: first,
      isEmptyOrWhitespace: first === text.length,
    };
  }
  offsetAt(position) {
    const { line, character } = this.validatePosition(position);
    return this.starts()[line] + character;
  }
  positionAt(offset) {
    offset = Math.max(0, Math.min(Math.floor(offset), this.text.length));
    const starts = this.starts();
    let low = 0;
    let high = starts.length;
    while (high - low > 1) {
      const middle = (low + high) >> 1;
      if (starts[middle] <= offset) low = middle;
      else high = middle;
    }
    return new t.Position(low, Math.min(offset - starts[low], this.line(low).length));
  }
  validatePosition(position) {
    const line = Math.max(0, Math.min(position.line, this.lineCount - 1));
    if (line !== position.line) return new t.Position(line, line < position.line ? this.line(line).length : 0);
    const character = Math.max(0, Math.min(position.character, this.line(line).length));
    return character === position.character ? position : new t.Position(line, character);
  }
  validateRange(range) {
    return new t.Range(this.validatePosition(range.start), this.validatePosition(range.end));
  }
  getWordRangeAtPosition(position, pattern = WORD) {
    const { line, character } = this.validatePosition(position);
    const flags = pattern.flags.includes('g') ? pattern.flags : pattern.flags + 'g';
    for (const match of this.line(line).matchAll(new RegExp(pattern.source, flags))) {
      if (!match[0]) continue;
      const end = match.index + match[0].length;
      if (match.index <= character && character <= end) return new t.Range(line, match.index, line, end);
    }
    return undefined;
  }
  /** Takes the new text and returns what changed, as one replacement. */
  update(version, text) {
    const old = this.text;
    let start = 0;
    const most = Math.min(old.length, text.length);
    while (start < most && old[start] === text[start]) start++;
    let end = 0;
    while (end < most - start && old[old.length - 1 - end] === text[text.length - 1 - end]) end++;
    // Never cut a line break or a character of two units in half.
    const split = (s, at) => at > 0 && at < s.length && (/[\uDC00-\uDFFF]/.test(s[at]) || (s[at] === '\n' && s[at - 1] === '\r'));
    while (start > 0 && (split(old, start) || split(text, start))) start--;
    while (end > 0 && (split(old, old.length - end) || split(text, text.length - end))) end--;
    const range = new t.Range(this.positionAt(start), this.positionAt(old.length - end));
    const change = { range, rangeOffset: start, rangeLength: old.length - end - start, text: text.slice(start, text.length - end) };
    this.text = text;
    this.lines = null;
    this.version = version;
    return old === text ? [] : [change];
  }
}

class TextEditor {
  constructor(host, document) {
    this.document = document;
    this.viewColumn = 1;
    this.options = { tabSize: 4, insertSpaces: true, cursorStyle: 1, lineNumbers: 1 };
    Object.defineProperty(this, 'host', { value: host });
    this.place = [new t.Selection(0, 0, 0, 0)];
  }
  get selection() {
    return this.place[0];
  }
  set selection(value) {
    this.selections = [value];
  }
  get selections() {
    return this.place;
  }
  set selections(value) {
    this.place = value;
    this.host.reveal(this.document.uri, value[0]);
  }
  get visibleRanges() {
    const line = this.selection.active.line;
    const last = this.document.lineCount - 1;
    return [new t.Range(Math.max(0, line - 40), 0, Math.min(last, line + 40), 0)];
  }
  async edit(change) {
    const edits = [];
    change({
      replace: (where, text) => edits.push(new t.TextEdit(where instanceof t.Position ? new t.Range(where, where) : where, text)),
      insert: (position, text) => edits.push(t.TextEdit.insert(position, text)),
      delete: (range) => edits.push(t.TextEdit.delete(range)),
      setEndOfLine() {},
    });
    const all = new t.WorkspaceEdit();
    all.set(this.document.uri, edits);
    return this.host.applyEdit(all);
  }
  insertSnippet(snippet, place = this.selections) {
    const text = plain(snippet.value, this.document);
    return this.edit((e) => [place].flat().forEach((p) => e.replace(p, text)));
  }
  setDecorations() {}
  revealRange(range) {
    this.host.reveal(this.document.uri, new t.Selection(range.start, range.start));
  }
  show() {}
  hide() {}
}

/** The text of a snippet with its suggestions filled in. */
function plain(snippet, document) {
  const name = document?.uri.path.split('/').pop() ?? '';
  const now = new Date();
  const two = (n) => String(n).padStart(2, '0');
  const variables = {
    TM_FILENAME: name,
    TM_FILENAME_BASE: name.replace(/\.[^.]*$/, ''),
    TM_FILEPATH: document?.uri.fsPath,
    TM_DIRECTORY: document?.uri.fsPath.replace(/\/[^/]*$/, ''),
    CURRENT_YEAR: String(now.getFullYear()),
    CURRENT_YEAR_SHORT: String(now.getFullYear()).slice(2),
    CURRENT_MONTH: two(now.getMonth() + 1),
    CURRENT_DATE: two(now.getDate()),
    CURRENT_HOUR: two(now.getHours()),
    CURRENT_MINUTE: two(now.getMinutes()),
    CURRENT_SECOND: two(now.getSeconds()),
  };
  const known = new Map();
  let at = 0;
  const read = (stop) => {
    let out = '';
    while (at < snippet.length) {
      const c = snippet[at];
      if (c === '\\' && at + 1 < snippet.length) {
        out += /[\\$}|,]/.test(snippet[at + 1]) ? snippet[at + 1] : c + snippet[at + 1];
        at += 2;
      } else if (c === stop) {
        return out;
      } else if (c === '$') {
        const m = /^\$(?:(\d+)|([A-Za-z_]\w*)|\{(\d+|[A-Za-z_]\w*))/.exec(snippet.slice(at));
        if (!m) {
          out += c;
          at++;
          continue;
        }
        at += m[0].length;
        const id = m[1] ?? m[2] ?? m[3];
        let value = /\d/.test(id[0]) ? known.get(id) : variables[id];
        if (m[3] !== undefined) {
          const kind = snippet[at++];
          if (kind === ':') {
            const inner = read('}');
            value ??= inner;
          } else if (kind === '|') {
            const end = snippet.indexOf('|}', at);
            value ??= snippet.slice(at, end < 0 ? undefined : end).split(/(?<!\\),/)[0].replace(/\\(.)/g, '$1');
            at = end < 0 ? snippet.length : end + 1;
          } else if (kind === '/') {
            // A transformation of the value, which is left as it is.
            while (at < snippet.length && snippet[at] !== '}') at += snippet[at] === '\\' ? 2 : 1;
          }
          if (kind !== '}') at++;
        }
        if (/\d/.test(id[0]) && value !== undefined) known.set(id, value);
        out += value ?? '';
      } else {
        out += c;
        at++;
      }
    }
    return out;
  };
  return read();
}

const BUILT_IN = {
  bat: ['.bat', '.cmd'], c: ['.c', '.i'], clojure: ['.clj'], cpp: ['.cpp', '.cc', '.cxx', '.h', '.hh', '.hpp', '.hxx'],
  csharp: ['.cs'], css: ['.css'], dart: ['.dart'], diff: ['.diff', '.patch'], dockerfile: ['.dockerfile'], fsharp: ['.fs'],
  go: ['.go'], groovy: ['.groovy', '.gradle'], handlebars: ['.hbs'], html: ['.html', '.htm', '.xhtml'], ini: ['.ini', '.conf'],
  java: ['.java'], javascript: ['.js', '.mjs', '.cjs'], javascriptreact: ['.jsx'], json: ['.json', '.webmanifest'],
  jsonc: ['.jsonc', '.code-workspace'], julia: ['.jl'], latex: ['.tex'], less: ['.less'], lua: ['.lua'], makefile: ['.mk'],
  markdown: ['.md', '.markdown'], 'objective-c': ['.m'], perl: ['.pl', '.pm'], php: ['.php'], plaintext: ['.txt'],
  powershell: ['.ps1', '.psm1'], python: ['.py', '.pyi', '.pyw'], r: ['.r'], ruby: ['.rb'], rust: ['.rs'], scss: ['.scss'],
  shellscript: ['.sh', '.bash', '.zsh'], sql: ['.sql'], swift: ['.swift'], typescript: ['.ts', '.mts', '.cts'],
  typescriptreact: ['.tsx'], vb: ['.vb'], xml: ['.xml', '.xsd', '.svg'], yaml: ['.yml', '.yaml'],
};
const NAMES = {
  makefile: 'makefile', gnumakefile: 'makefile', dockerfile: 'dockerfile', 'tsconfig.json': 'jsonc', 'cmakelists.txt': 'cmake',
  '.bashrc': 'shellscript', '.gitignore': 'ignore', gemfile: 'ruby',
};

/** Finds the language of a file. Extensions may bring more languages. */
class Languages {
  constructor() {
    this.names = new Map(Object.entries(NAMES));
    this.endings = new Map();
    this.first = [];
    this.ids = new Set(['plaintext']);
    for (const [id, endings] of Object.entries(BUILT_IN)) this.add({ id, extensions: endings });
  }
  add({ id, extensions, filenames, filenamePatterns, firstLine }) {
    if (!id) return;
    this.ids.add(id);
    for (const e of extensions ?? []) this.endings.set(e.toLowerCase(), id);
    for (const n of [...(filenames ?? []), ...(filenamePatterns ?? []).filter((p) => !/[*?[{]/.test(p))]) {
      this.names.set(n.toLowerCase(), id);
    }
    try {
      if (firstLine) this.first.push([new RegExp(firstLine), id]);
    } catch {
      // Not every pattern is one for JavaScript.
    }
  }
  of(uri, text) {
    const name = uri.path.split('/').pop().toLowerCase();
    if (this.names.has(name)) return this.names.get(name);
    for (let i = name.indexOf('.'); i >= 0; i = name.indexOf('.', i + 1)) {
      const id = this.endings.get(name.slice(i));
      if (id) return id;
    }
    const line = text.slice(0, 200).split('\n')[0];
    if (/^#!.*\b(ba|z|da)?sh\b/.test(line)) return 'shellscript';
    if (/^#!.*\bpython/.test(line)) return 'python';
    if (/^#!.*\bnode\b/.test(line)) return 'javascript';
    return this.first.find(([pattern]) => pattern.test(line))?.[1] ?? 'plaintext';
  }
}

const readText = (uri) => fs.promises.readFile(uri.fsPath, 'utf8');

module.exports = { TextDocument, TextEditor, Languages, plain, readText };
