// What extensions know about languages, answered in the form of the Language
// Server Protocol. Columns count UTF-16 units on both sides.
'use strict';
const t = require('./types.js');
const { matches } = require('./glob.js');
const { plain } = require('./documents.js');

/** How well a selector fits a document, 0 if it does not. */
function score(selector, document) {
  if (Array.isArray(selector)) return selector.reduce((best, s) => Math.max(best, score(s, document)), 0);
  if (typeof selector === 'string') return selector === '*' ? 5 : selector === document.languageId ? 10 : 0;
  if (!selector) return 0;
  const { language, scheme, pattern } = selector;
  let best = 0;
  if (scheme) {
    if (scheme === document.uri.scheme) best = 10;
    else if (scheme === '*') best = 5;
    else return 0;
  }
  if (language) {
    if (language === document.languageId) best = 10;
    else if (language === '*') best = Math.max(best, 5);
    else return 0;
  }
  if (pattern) {
    if (!matches(pattern, document.uri.fsPath)) return 0;
    best = 10;
  }
  return best;
}

const text = (value) => {
  if (value === undefined || value === null) return '';
  if (typeof value === 'string') return value;
  if (value.language !== undefined && value.value !== undefined) return value.value;
  return value.value ?? '';
};

/** Markdown as it reads best in a plain hint. */
function readable(value) {
  return text(value)
    .replace(/^```.*$/gm, '')
    .replace(/<!--[\s\S]*?-->/g, '')
    .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/\*\*([^*]+)\*\*/g, '$1')
    .replace(/`([^`\n]+)`/g, '$1')
    .replace(/\$\([a-z-]+(~spin)?\)/g, '')
    .replace(/&nbsp;/g, ' ')
    .replace(/^#+ /gm, '')
    .replace(/\\([\\`*_{}[\]()#+\-.!~<>])/g, '$1')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
}

const position = (p) => ({ line: p.line, character: p.character });
const range = (r) => ({ start: position(r.start), end: position(r.end) });
const textEdit = (e) => ({ range: range(e.range), newText: e.newText ?? plain(e.snippet?.value ?? '') });

function location(l) {
  const uri = l.targetUri ?? l.uri;
  const place = l.targetSelectionRange ?? l.targetRange ?? l.range;
  return { uri: uri.toString(), range: range(place) };
}

function workspaceEdit(edit) {
  const changes = {};
  for (const [uri, edits] of edit?.entries?.() ?? []) changes[uri.toString()] = edits.map(textEdit);
  return { changes };
}

function diagnostic(d) {
  const code = d.code !== null && typeof d.code === 'object' ? d.code?.value : d.code;
  return { range: range(d.range), severity: (d.severity ?? 0) + 1, message: d.message, source: d.source, code };
}

const KINDS = [
  'Completion', 'Hover', 'Definition', 'Declaration', 'Implementation', 'TypeDefinition', 'References', 'Rename',
  'SignatureHelp', 'Format', 'RangeFormat', 'OnTypeFormat', 'CodeActions', 'CodeLens', 'DocumentSymbols',
  'WorkspaceSymbols', 'DocumentLink', 'Highlight', 'Color', 'FoldingRange', 'SelectionRange', 'InlayHints',
  'SemanticTokens', 'RangeSemanticTokens', 'CallHierarchy', 'TypeHierarchy', 'LinkedEditing', 'InlineCompletion',
  'InlineValues', 'EvaluatableExpression', 'DocumentDrop', 'DocumentPaste', 'MultiRangeFormat',
];

class Providers {
  constructor(host) {
    this.host = host;
    this.lists = new Map(KINDS.map((k) => [k, []]));
    this.collections = new Map();
    this.changed = new t.EventEmitter();
    this.published = new Set();
    this.actions = new Map();
  }

  register(kind, selector, provider, extra) {
    const entry = { selector, provider, extra };
    const list = this.lists.get(kind);
    list.push(entry);
    return new t.Disposable(() => {
      const i = list.indexOf(entry);
      if (i >= 0) list.splice(i, 1);
    });
  }

  /** The best fitting providers come first, among equals the newest. */
  for(kind, document) {
    return this.lists
      .get(kind)
      .map((entry, i) => ({ ...entry, i, score: document ? score(entry.selector, document) : 1 }))
      .filter((e) => e.score > 0)
      .sort((a, b) => b.score - a.score || b.i - a.i);
  }

  async all(kind, document, call) {
    const answers = await Promise.all(
      this.for(kind, document).map(async (entry) => {
        try {
          return await call(entry.provider, entry.extra);
        } catch (error) {
          if (error?.name !== 'Canceled') console.error(error);
          return undefined;
        }
      }),
    );
    return answers.filter((a) => a !== undefined && a !== null);
  }

  async first(kind, document, call) {
    for (const { provider, extra } of this.for(kind, document)) {
      const answer = await call(provider, extra);
      if (answer !== undefined && answer !== null) return answer;
    }
    return undefined;
  }

  async completion(document, at, token, context) {
    const lists = await this.all('Completion', document, (p, triggers) => {
      const known = context.triggerCharacter && !triggers?.includes(context.triggerCharacter);
      return p.provideCompletionItems(document, at, token, known ? { triggerKind: 0 } : context);
    });
    const word = document.getWordRangeAtPosition(at);
    const start = word && word.contains(at) ? new t.Range(word.start, at) : new t.Range(at, at);
    const items = lists.flatMap((l) => (Array.isArray(l) ? l : (l.items ?? [])));
    return { isIncomplete: true, items: items.slice(0, 5000).map((i) => completion(i, start)) };
  }

  async codeActions(document, where, wanted, token) {
    const inside = this.diagnostics(document.uri).filter((d) => d.range.intersection(where));
    const context = { diagnostics: inside, triggerKind: 1, only: wanted ? new t.CodeActionKind(wanted) : undefined };
    const out = [];
    this.actions.clear();
    for (const { provider } of this.for('CodeActions', document)) {
      let answer;
      try {
        answer = await provider.provideCodeActions(document, where, context, token);
      } catch (error) {
        console.error(error);
      }
      for (const action of answer ?? []) {
        const id = this.actions.size + 1;
        this.actions.set(id, { action, provider });
        const bare = typeof action.command === 'string';
        const entry = { title: action.title, data: { id } };
        if (!bare && action.disabled) entry.disabled = action.disabled;
        if (!bare && action.isPreferred) out.unshift(entry);
        else out.push(entry);
      }
    }
    return out;
  }

  /** Completes a chosen action. Its command runs after the edit was made. */
  async resolveAction(entry, token) {
    const known = this.actions.get(entry.data?.id);
    if (!known) throw new Error('This action is no longer available');
    let { action } = known;
    if (typeof action.command === 'string') {
      await this.host.execute(action.command, ...(action.arguments ?? []));
      return { ...entry, edit: { changes: {} } };
    }
    if (!action.edit && known.provider.resolveCodeAction) {
      action = (await known.provider.resolveCodeAction(action, token)) ?? action;
    }
    if (action.command) {
      // Edits and commands belong together, so this edit is not left to others.
      if (action.edit) await this.host.applyEdit(action.edit);
      await this.host.execute(action.command.command, ...(action.command.arguments ?? []));
      return { ...entry, edit: { changes: {} } };
    }
    return { ...entry, edit: workspaceEdit(action.edit) };
  }

  async format(document, options, token) {
    const whole = await this.first('Format', document, (p) => p.provideDocumentFormattingEdits(document, options, token));
    if (whole) return whole;
    const all = document.validateRange(new t.Range(0, 0, document.lineCount, 0));
    return this.first('RangeFormat', document, (p) => p.provideDocumentRangeFormattingEdits(document, all, options, token));
  }

  async symbols(query, token) {
    const lists = await this.all('WorkspaceSymbols', null, (p) => p.provideWorkspaceSymbols(query, token));
    return lists
      .flat()
      .filter((s) => s.location?.range)
      .map((s) => ({ name: s.name, kind: s.kind + 1, containerName: s.containerName, location: location(s.location) }));
  }

  // ── Problems ──

  collection(name = `collection-${this.collections.size}`) {
    const own = new Map();
    const id = Symbol(name);
    this.collections.set(id, own);
    const tell = (uris) => uris.length && this.publish(uris);
    const providers = this;
    return {
      name,
      set(uri, list) {
        if (Array.isArray(uri)) {
          const seen = new Set();
          for (const [u, some] of uri) {
            const key = u.toString();
            const before = seen.has(key) ? (own.get(key)?.list ?? []) : [];
            seen.add(key);
            own.set(key, { uri: u, list: some ? [...before, ...some] : [] });
          }
          tell(uri.map(([u]) => u));
        } else if (!list) {
          this.delete(uri);
        } else {
          own.set(uri.toString(), { uri, list: [...list] });
          tell([uri]);
        }
      },
      delete(uri) {
        if (own.delete(uri.toString())) tell([uri]);
      },
      clear() {
        const uris = [...own.values()].map((e) => e.uri);
        own.clear();
        tell(uris);
      },
      forEach(call, self) {
        for (const { uri, list } of own.values()) call.call(self, uri, list, this);
      },
      get: (uri) => own.get(uri.toString())?.list,
      has: (uri) => own.has(uri.toString()),
      dispose() {
        this.clear();
        providers.collections.delete(id);
      },
      *[Symbol.iterator]() {
        for (const { uri, list } of own.values()) yield [uri, list];
      },
    };
  }

  diagnostics(uri) {
    const key = uri?.toString();
    if (key) return [...this.collections.values()].flatMap((c) => c.get(key)?.list ?? []);
    const all = new Map();
    for (const c of this.collections.values()) {
      for (const [k, { uri: u, list }] of c) all.set(k, [u, [...(all.get(k)?.[1] ?? []), ...list]]);
    }
    return [...all.values()];
  }

  /** Several changes in a row are told together. */
  publish(uris) {
    if (!this.published.size) {
      setImmediate(() => {
        const files = [...this.published].map((u) => t.Uri.parse(u));
        this.published.clear();
        for (const uri of files) {
          if (uri.scheme !== 'file') continue;
          const diagnostics = this.diagnostics(uri).slice(0, 1000).map(diagnostic);
          this.host.connection.notify('textDocument/publishDiagnostics', { uri: uri.toString(), diagnostics });
        }
        this.changed.fire({ uris: files });
      });
    }
    for (const uri of uris) this.published.add(uri.toString());
  }
}

function completion(item, start) {
  const label = typeof item.label === 'string' ? item.label : item.label.label;
  let insert = item.insertText ?? item.textEdit?.newText ?? label;
  // The editor leads through the places to fill in.
  const snippet = typeof insert === 'object';
  if (snippet) insert = insert.value;
  const place = item.range?.replacing ?? item.range ?? item.textEdit?.range ?? start;
  const out = {
    label,
    kind: (item.kind ?? 0) + 1,
    detail: item.detail ?? (readable(item.documentation).split('\n')[0] || undefined),
    filterText: item.filterText,
    sortText: item.sortText,
    insertText: insert,
    insertTextFormat: snippet ? 2 : 1,
    textEdit: { range: range(place), newText: insert },
  };
  if (item.additionalTextEdits?.length) out.additionalTextEdits = item.additionalTextEdits.map(textEdit);
  return out;
}

module.exports = { Providers, score, readable, position, range, location, textEdit, workspaceEdit, diagnostic };
