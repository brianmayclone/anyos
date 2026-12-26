'use strict';
// WEB_TOOLS=/opt/web node --test tests/anycode_web_tests.js
// Talks to the service for HTML and CSS like anyOS Studio does. WEB_TOOLS is
// the folder that "lxe toolchain install web" fills.
const assert = require('node:assert');
const { spawn } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { test, before, after } = require('node:test');
const { pathToFileURL } = require('node:url');
const host = path.join(__dirname, '../apps/anycode/extension-host');
const { Connection } = require(`${host}/protocol.js`);

let folder;
let server;
let link;
const heard = [];

before(async () => {
  folder = fs.mkdtempSync(path.join(os.tmpdir(), 'pages-'));
  fs.writeFileSync(path.join(folder, 'style.css'), '');
  fs.mkdirSync(path.join(folder, 'pictures'));
  server = spawn(process.execPath, [`${host}/web-pages.js`, process.env.WEB_TOOLS], { stdio: ['pipe', 'pipe', 'inherit'] });
  link = new Connection(server.stdout, (data) => server.stdin.write(data));
  link.notifications.set('textDocument/publishDiagnostics', (params) => heard.push(params));
  const { capabilities } = await link.request('initialize', {});
  assert.strictEqual(capabilities.positionEncoding, 'utf-16');
});
after(() => {
  server.kill();
  fs.rmSync(folder, { recursive: true });
});

const uriOf = (name) => pathToFileURL(path.join(folder, name)).href;

/// Opens a text and gives the place of "|" in it.
function open(name, marked) {
  const at = marked.indexOf('|');
  const text = marked.replace('|', '');
  const lines = marked.slice(0, Math.max(at, 0)).split('\n');
  const uri = uriOf(name);
  link.notify('textDocument/didOpen', { textDocument: { uri, version: 1, text } });
  return { textDocument: { uri }, position: { line: lines.length - 1, character: lines.at(-1).length } };
}

const labels = async (place) => (await link.request('textDocument/completion', place)).items.map((item) => item.label);

async function problems(name) {
  for (let i = 0; i < 40; i++) {
    const found = heard.findLast((one) => one.uri === uriOf(name));
    if (found) return found.diagnostics;
    await new Promise((done) => setTimeout(done, 50));
  }
  throw new Error('nothing heard');
}

test('elements, attributes and files of a page', async () => {
  assert.ok((await labels(open('a.html', '<body><se|</body>'))).includes('section'));
  assert.ok((await labels(open('b.html', '<input ty|>'))).includes('type'));
  assert.ok((await labels(open('c.html', '<input type="|">'))).includes('checkbox'));
  assert.ok((await labels(open('d.html', '<link href="|">'))).includes('style.css'));
});

test('places to fill in reach the editor', async () => {
  const item = async (place, label) => (await link.request('textDocument/completion', place)).items.find((one) => one.label === label);
  const type = await item(open('j.html', '<input ty|>'), 'type');
  assert.deepStrictEqual([type.textEdit.newText, type.insertTextFormat], ['type="$1"', 2]);
  const color = await item(open('j.css', 'p { colo| }'), 'color');
  assert.match(color.textEdit.newText, /^color: ?(\$0)?;?$/);
});

test('style blocks know CSS, the rest of the page does not', async () => {
  const page = '<style>\n.box { disp| }\n</style>\n<p>ä</p>';
  assert.ok((await labels(open('e.html', page))).includes('display'));
  assert.ok(!(await labels(open('f.html', '<style>.box { }</style><p |>'))).includes('display'));
});

test('style sheets', async () => {
  assert.ok((await labels(open('a.css', '.box { display: |; }'))).includes('flex'));
  assert.ok((await labels(open('a.scss', '$big: 2px; .box { width: |; }'))).includes('$big'));
  const variable = open('b.css', ':root { --main: red; }\np { color: var(--ma|in); }');
  assert.strictEqual((await link.request('textDocument/definition', variable)).range.start.line, 0);
  const { changes } = await link.request('textDocument/rename', { ...variable, newName: '--accent' });
  assert.strictEqual(Object.values(changes)[0].length, 2);
});

test('mistakes', async () => {
  open('bad.css', 'p { color red; }');
  assert.strictEqual((await problems('bad.css')).length > 0, true);
  open('bad.html', '<p>ä</p>\n<style>\np { colr: red; }\n</style>');
  const [first] = await problems('bad.html');
  assert.deepStrictEqual(first.range.start, { line: 2, character: 4 });
  open('good.html', '<!DOCTYPE html>\n<p>fine</p>');
  assert.deepStrictEqual(await problems('good.html'), []);
});

test('help, outline, format and links', async () => {
  const place = open('g.html', '<main><h|1 id="top">Hi</h1><a href="style.css">x</a></main>');
  assert.match(JSON.stringify(await link.request('textDocument/hover', place)), /heading/i);
  const outline = await link.request('textDocument/documentSymbol', place);
  assert.ok(JSON.stringify(outline).includes('h1#top'));
  const edits = await link.request('textDocument/formatting', { ...place, options: { tabSize: 2, insertSpaces: true } });
  assert.match(edits[0].newText, /\n {2}<h1/);
  const behind = open('h.html', '<a href="sty|le.css">x</a>');
  assert.strictEqual((await link.request('textDocument/definition', behind)).uri, uriOf('style.css'));
});

test('changes reach the document', async () => {
  const place = open('i.css', 'p { }|');
  link.notify('textDocument/didChange', { textDocument: { uri: place.textDocument.uri, version: 2 }, contentChanges: [{ text: 'p { col }' }] });
  assert.ok((await labels({ ...place, position: { line: 0, character: 7 } })).includes('color'));
});

test('changed parts reach the document, one after the other', async () => {
  const place = open('j.css', 'a { }\n/* ü */ p { }\n|');
  const at = (line, character) => ({ line, character });
  link.notify('textDocument/didChange', {
    textDocument: { uri: place.textDocument.uri, version: 2 },
    contentChanges: [
      { range: { start: at(0, 0), end: at(1, 0) }, text: '' },
      { range: { start: at(0, 12), end: at(0, 12) }, text: 'col' },
    ],
  });
  assert.ok((await labels({ ...place, position: at(0, 15) })).includes('color'));
});
