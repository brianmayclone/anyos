// Code assistance for HTML and CSS. It joins two free libraries to a language
// server. They lie in the folder that is given as the first argument.
'use strict';

const { createRequire } = require('module');
const path = require('path');
const { plain } = require('./documents');
const { Connection } = require('./protocol');

const load = createRequire(path.join(path.resolve(process.argv[2]), 'index.js'));
const { TextDocument } = load('vscode-languageserver-textdocument');
const html = load('vscode-html-languageservice');
const css = load('vscode-css-languageservice');

const connection = new Connection(process.stdin, (data) => process.stdout.write(data));
// Console output would mix with the messages.
console.log = console.error;

const documents = new Map();
const pages = html.getLanguageService({ fileSystemProvider: fileSystem() });
const styles = {
  css: css.getCSSLanguageService(),
  scss: css.getSCSSLanguageService(),
  less: css.getLESSLanguageService(),
};

// Names of files for links and pictures.
function fileSystem() {
  const fs = require('fs/promises');
  const { fileURLToPath } = require('url');
  const type = (entry) => (entry.isDirectory() ? html.FileType.Directory : html.FileType.File);
  return {
    stat: async (uri) => {
      const found = await fs.stat(fileURLToPath(uri));
      return { type: type(found), ctime: found.ctimeMs, mtime: found.mtimeMs, size: found.size };
    },
    readDirectory: async (uri) => {
      const found = await fs.readdir(fileURLToPath(uri), { withFileTypes: true });
      return found.map((entry) => [entry.name, type(entry)]);
    },
  };
}

function languageOf(uri) {
  const ending = uri.slice(uri.lastIndexOf('.') + 1).toLowerCase();
  return ending in styles ? ending : 'html';
}

// The parsed document. Pages know their own style blocks: everything else is
// replaced by blanks, so that places stay the same.
function parsed(uri) {
  const entry = documents.get(uri);
  if (!entry) throw new Error('unknown document');
  if (!entry.tree) {
    const { document } = entry;
    if (document.languageId === 'html') {
      entry.tree = pages.parseHTMLDocument(document);
      entry.sheet = embedded(document);
    } else {
      entry.tree = styles[document.languageId].parseStylesheet(document);
    }
  }
  return entry;
}

function embedded(document) {
  const text = document.getText();
  const scanner = pages.createScanner(text);
  const parts = [];
  let at = 0;
  for (let token = scanner.scan(); token !== html.TokenType.EOS; token = scanner.scan()) {
    if (token !== html.TokenType.Styles) continue;
    parts.push(text.slice(at, scanner.getTokenOffset()).replace(/[^\r\n]/g, ' '));
    at = scanner.getTokenEnd();
    parts.push(text.slice(scanner.getTokenOffset(), at));
  }
  if (!at) return null;
  parts.push(text.slice(at).replace(/[^\r\n]/g, ' '));
  const sheet = TextDocument.create(document.uri, 'css', document.version, parts.join(''));
  return { document: sheet, tree: styles.css.parseStylesheet(sheet) };
}

// The style sheet at a place: the file itself or a block of a page.
function styleAt(entry, position) {
  if (entry.document.languageId !== 'html') {
    return { service: styles[entry.document.languageId], document: entry.document, tree: entry.tree };
  }
  if (!entry.sheet) return null;
  const node = entry.tree.findNodeAt(entry.document.offsetAt(position));
  const inside = node.tag === 'style' && node.startTagEnd !== undefined
    && entry.document.offsetAt(position) >= node.startTagEnd
    && (node.endTagStart === undefined || entry.document.offsetAt(position) <= node.endTagStart);
  return inside ? { service: styles.css, ...entry.sheet } : null;
}

const references = {
  resolveReference(ref, base) {
    try {
      return new URL(ref, base).href;
    } catch {
      return undefined;
    }
  },
};

function check(uri) {
  const entry = documents.get(uri);
  if (!entry) return;
  const found = [];
  const { document, tree, sheet } = parsed(uri);
  if (document.languageId !== 'html') found.push(...styles[document.languageId].doValidation(document, tree));
  else if (sheet) found.push(...styles.css.doValidation(sheet.document, sheet.tree));
  connection.notify('textDocument/publishDiagnostics', { uri, version: document.version, diagnostics: found });
}

// Waits until nobody types, a half word is no mistake.
function checkSoon(uri) {
  const entry = documents.get(uri);
  clearTimeout(entry.timer);
  entry.timer = setTimeout(() => check(uri), 400);
}

// Notifications are heard a moment later than they arrive. A request waits as
// long, so that it sees the text that was sent before it.
const ask = (method, handler) => connection.requests.set(method, async (params) => {
  await null;
  return handler(params);
});
const hear = (method, handler) => connection.notifications.set(method, handler);

ask('initialize', () => ({
  capabilities: {
    positionEncoding: 'utf-16',
    textDocumentSync: { openClose: true, change: 1 },
    completionProvider: { triggerCharacters: ['<', '/', '"', "'", ' ', '=', ':', '-'] },
    hoverProvider: true,
    definitionProvider: true,
    referencesProvider: true,
    documentSymbolProvider: true,
    documentFormattingProvider: true,
    renameProvider: true,
  },
  serverInfo: { name: 'web-pages' },
}));
ask('shutdown', () => null);
hear('exit', () => process.exit(0));

hear('textDocument/didOpen', ({ textDocument: { uri, version, text } }) => {
  documents.set(uri, { document: TextDocument.create(uri, languageOf(uri), version, text) });
  checkSoon(uri);
});
hear('textDocument/didChange', ({ textDocument: { uri, version }, contentChanges }) => {
  const entry = documents.get(uri);
  if (!entry) return;
  entry.document = TextDocument.update(entry.document, contentChanges, version);
  entry.tree = entry.sheet = null;
  checkSoon(uri);
});
hear('textDocument/didClose', ({ textDocument: { uri } }) => {
  clearTimeout(documents.get(uri)?.timer);
  documents.delete(uri);
  connection.notify('textDocument/publishDiagnostics', { uri, diagnostics: [] });
});

// Places to fill in become plain text. The cursor goes back to the first empty
// one, which the editor is told in "back".
function filled(item) {
  if (item.insertTextFormat !== 2) return item;
  const text = item.textEdit?.newText ?? item.insertText ?? item.label;
  const newText = plain(text);
  const stop = text.search(/(?<!\\)\$(\d|\{\d+\})/);
  const back = stop < 0 ? 0 : newText.length - plain(text.slice(0, stop)).length;
  const reachable = !newText.slice(newText.length - back).includes('\n');
  return {
    ...item,
    insertTextFormat: 1,
    ...(item.textEdit ? { textEdit: { ...item.textEdit, newText } } : { insertText: newText }),
    data: { back: reachable ? back : 0 },
  };
}

ask('textDocument/completion', async ({ textDocument, position }) => {
  const entry = parsed(textDocument.uri);
  const style = styleAt(entry, position);
  const list = style
    ? await style.service.doComplete2(style.document, position, style.tree, references)
    : await pages.doComplete2(entry.document, position, entry.tree, references);
  return { ...list, items: list.items.map(filled) };
});

ask('textDocument/hover', ({ textDocument, position }) => {
  const entry = parsed(textDocument.uri);
  const style = styleAt(entry, position);
  if (style) return style.service.doHover(style.document, position, style.tree);
  return pages.doHover(entry.document, position, entry.tree);
});

ask('textDocument/definition', async ({ textDocument, position }) => {
  const entry = parsed(textDocument.uri);
  const style = styleAt(entry, position);
  if (style) return style.service.findDefinition(style.document, position, style.tree);
  // The file behind a link or picture.
  const at = entry.document.offsetAt(position);
  const link = pages.findDocumentLinks(entry.document, references)
    .find(({ range }) => entry.document.offsetAt(range.start) <= at && at <= entry.document.offsetAt(range.end));
  if (!link?.target?.startsWith('file:')) return null;
  const start = { line: 0, character: 0 };
  return { uri: link.target.split('#')[0], range: { start, end: start } };
});

ask('textDocument/references', ({ textDocument, position }) => {
  const entry = parsed(textDocument.uri);
  const style = styleAt(entry, position);
  return style ? style.service.findReferences(style.document, position, style.tree) : [];
});

ask('textDocument/documentSymbol', ({ textDocument }) => {
  const { document, tree } = parsed(textDocument.uri);
  if (document.languageId === 'html') return pages.findDocumentSymbols(document, tree);
  return styles[document.languageId].findDocumentSymbols(document, tree);
});

ask('textDocument/formatting', ({ textDocument, options }) => {
  const { document } = parsed(textDocument.uri);
  if (document.languageId === 'html') {
    return pages.format(document, undefined, { ...options, wrapLineLength: 0, contentUnformatted: 'pre,code,textarea' });
  }
  return styles[document.languageId].format(document, undefined, options);
});

ask('textDocument/rename', ({ textDocument, position, newName }) => {
  const entry = parsed(textDocument.uri);
  const style = styleAt(entry, position);
  if (style) return style.service.doRename(style.document, position, newName, style.tree);
  return pages.doRename(entry.document, position, newName, entry.tree);
});
