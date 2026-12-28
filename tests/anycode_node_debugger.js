'use strict';
// node --test tests/anycode_node_debugger.js
// Debugs small programs with the Node.js that runs this file.
const assert = require('node:assert');
const { execFileSync, spawn } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { test } = require('node:test');
const { NodeDebugger } = require('../apps/anycode/extension-host/node-debug.js');
const { SourceMap } = require('../apps/anycode/extension-host/source-map.js');

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const env = { PATH: `${path.dirname(process.execPath)}:${process.env.PATH}` };

function project(files) {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'anycode test '));
  process.on('exit', () => fs.rmSync(folder, { recursive: true, force: true }));
  for (const [name, text] of Object.entries(files)) fs.writeFileSync(path.join(folder, name), text);
  return folder;
}

class Client {
  constructor() {
    this.adapter = new NodeDebugger();
    this.waiting = new Map();
    this.next = 1;
    this.events = [];
    this.output = '';
    this.adapter.onDidSendMessage((m) => {
      if (m.type === 'response') this.waiting.get(m.request_seq)(m);
      else if (m.type === 'event' && m.event === 'output') this.output += m.body.output;
      else this.events.push(m);
    });
  }
  async ask(command, args = {}) {
    const seq = this.next++;
    const answer = new Promise((resolve) => this.waiting.set(seq, resolve));
    this.adapter.handleMessage({ seq, type: 'request', command, arguments: args });
    const { success, message, body } = await answer;
    if (!success) throw new Error(message);
    return body;
  }
  async event(name) {
    for (let i = 0; i < 500; i++) {
      const at = this.events.findIndex((e) => e.event === name);
      if (at >= 0) return this.events.splice(at, 1)[0].body;
      await wait(20);
    }
    throw new Error(`no ${name}: ${JSON.stringify(this.events)} ${this.output}`);
  }
  breakpoints(file, ...lines) {
    const breakpoints = lines.map((line) => (typeof line === 'object' ? line : { line }));
    return this.ask('setBreakpoints', { source: { path: file }, breakpoints });
  }
  async start(cwd, about, stops = {}, request = 'launch') {
    await this.ask('initialize');
    await this.event('initialized');
    for (const [name, lines] of Object.entries(stops)) await this.breakpoints(path.join(cwd, name), ...lines);
    await this.ask('setExceptionBreakpoints', { filters: ['uncaught'] });
    const begun = this.ask(request, { cwd, env, ...about });
    await this.ask('configurationDone');
    await begun;
  }
  /** The place of the next stop, and the variables there. */
  async stop() {
    const { threadId, reason, text } = await this.event('stopped');
    this.thread = { threadId };
    const { stackFrames } = await this.ask('stackTrace', this.thread);
    if (!stackFrames.length) return { reason, text, frames: [] };
    const { scopes } = await this.ask('scopes', { frameId: stackFrames[0].id });
    // A program that failed has no variables any more.
    const locals = scopes.length ? await this.variables(scopes[0].variablesReference) : {};
    this.frame = stackFrames[0].id;
    return { reason, text, frames: stackFrames, line: stackFrames[0].line, file: path.basename(stackFrames[0].source.path ?? ''), scopes, locals };
  }
  async variables(reference) {
    const { variables } = await this.ask('variables', { variablesReference: reference });
    return Object.fromEntries(variables.map((v) => [v.name, v]));
  }
  go(command = 'continue') {
    return this.ask(command, this.thread);
  }
  async end(code) {
    const { exitCode } = await this.event('exited');
    await this.event('terminated');
    assert.strictEqual(exitCode, code);
    assert.ok(!/ebugger|For help/.test(this.output), this.output);
  }
}

test('values are shown as the program names them', async () => {
  const cwd = project({ 'a.js': `class Point { #hidden = 5; constructor() { this.x = 1; this['a b'] = 'two'; } get sum() { return 3; } }
function look(p) {
  const map = new Map([['k', { v: 1 }]]);
  const large = Array.from({ length: 5000 }, (_, i) => i);
  let text = 'a"b';
  { const inner = -0; const p = null;
    debugger;
  }
  return [text, map.size, large[7]];
}
const outer = 9n;
console.log(look(new Point()));
` });
  const c = new Client();
  await c.start(cwd, { program: 'a.js' });
  const at = await c.stop();
  assert.deepStrictEqual([at.reason, at.line, at.frames.map((f) => f.name)], ['pause', 7, ['look', '(module)']]);
  const { locals } = at;
  assert.deepStrictEqual(Object.keys(locals), ['inner', 'p', 'map', 'large', 'text']);
  assert.deepStrictEqual([locals.inner.value, locals.p.value, locals.text.value], ['-0', 'null', '"a\\"b"']);
  assert.match(locals.map.value, /^Map\(1\) \{/);
  assert.match(locals.large.value, /^Array\(5000\) \[0, 1, 2.*…\]$/);
  const parts = await c.variables(locals.large.variablesReference);
  assert.strictEqual(Object.keys(parts).length, 1001);
  assert.strictEqual(parts[7].evaluateName, 'large[7]');
  await c.ask('setVariable', { variablesReference: locals.large.variablesReference, name: '7', value: '70 + 7' });
  await c.ask('setVariable', { variablesReference: at.scopes[0].variablesReference, name: 'text', value: '"new"' });
  const above = (await c.ask('stackTrace', c.thread)).stackFrames[1].id;
  const { scopes } = await c.ask('scopes', { frameId: above });
  const file = await c.variables(scopes[0].variablesReference);
  assert.strictEqual(file.outer.value, '9n');
  assert.ok(!('require' in file) && !('this' in file));
  const point = await c.ask('evaluate', { expression: 'new Point()', frameId: above, context: 'watch' });
  assert.match(point.result, /^Point \{.*x: 1, a b: \"two\"\}/);
  const members = await c.variables(point.variablesReference);
  assert.strictEqual(members['a b'].evaluateName, 'new Point()["a b"]');
  assert.strictEqual(members['#hidden'].value, '5');
  await assert.rejects(c.ask('evaluate', { expression: 'nothing', frameId: above }), /ReferenceError/);
  await assert.rejects(c.ask('evaluate', { expression: 'outer2 = 1', frameId: above, context: 'hover' }), /side.effect/i);
  await c.go();
  await c.end(0);
  assert.match(c.output, /\[ 'new', 1, 77 \]/);
});

test('npm scripts and the programs they start', async () => {
  const cwd = project({
    'package.json': '{"name":"x","scripts":{"start":"node main.js one"}}',
    'main.js': `const { fork } = require('child_process');
const name = process.argv[2];
fork('./child.js').on('exit', (code) => {
  console.log(name, code, process.env.npm_config_update_notifier);
});
`,
    'child.js': 'let n = 4;\nn += 1;\nprocess.exit(n);\n',
  });
  const c = new Client();
  await c.start(cwd, { runtimeExecutable: 'npm', runtimeArgs: ['start'], stopOnEntry: true }, { 'child.js': [2], 'main.js': [4] });
  let at = await c.stop();
  assert.deepStrictEqual([at.reason, at.file, at.line], ['entry', 'main.js', 1]);
  await c.go('next');
  at = await c.stop();
  assert.deepStrictEqual([at.reason, at.line], ['step', 2]);
  await c.go();
  at = await c.stop();
  assert.deepStrictEqual([at.file, at.line, at.locals.n.value], ['child.js', 2, '4']);
  await c.go('next');
  at = await c.stop();
  assert.strictEqual(at.locals.n.value, '5');
  await c.go();
  at = await c.stop();
  assert.deepStrictEqual([at.file, at.locals.code.value], ['main.js', '5']);
  // The functions of Node.js itself are not entered.
  await c.go('stepIn');
  at = await c.stop();
  assert.deepStrictEqual([at.file, at.line], ['main.js', 5]);
  await c.go();
  await c.end(0);
  assert.match(c.output, /one 5 false/);
});

test('modules, awaited functions and failures', async () => {
  const cwd = project({
    'main.mjs': `import { half } from './half.mjs';
const list = [8, 3];
for (const n of list.slice(0, 1)) console.log(await half(n));
half(list[1]);
`,
    'half.mjs': `export async function half(n) {
  await null;
  if (n % 2) throw new TypeError('odd');
  return n / 2;
}
`,
  });
  const c = new Client();
  await c.start(cwd, { program: 'main.mjs' }, { 'half.mjs': [{ line: 4, condition: 'n > 5' }], 'main.mjs': [3] });
  let at = await c.stop();
  assert.deepStrictEqual([at.file, at.line, at.locals.list.value], ['main.mjs', 3, 'Array(2) [8, 3]']);
  await c.breakpoints(path.join(cwd, 'main.mjs'));
  await c.go();
  at = await c.stop();
  assert.deepStrictEqual([at.file, at.line, at.reason, at.locals.n.value], ['half.mjs', 4, 'breakpoint', '8']);
  await c.go();
  at = await c.stop();
  assert.deepStrictEqual([at.reason, at.text, at.line], ['exception', 'TypeError: odd', 3]);
  await c.go();
  await c.end(1);
  assert.match(c.output, /TypeError: odd/);
});

test('breakpoints that count or write a message', async () => {
  const cwd = project({
    'main.js': `function add(a, b) {
  return a + b;
}
let sum = 0;
for (let i = 0; i < 6; i++) {
  sum = add(sum, i);
}
console.log('done');
`,
  });
  const c = new Client();
  const message = '"`i=` {i} {[sum]} {missing}';
  await c.start(cwd, { program: 'main.js' }, { 'main.js': [{ line: 2, hitCondition: '>= 5' }, { line: 6, condition: 'i % 2', hitCondition: '>= 2', logMessage: message }] });
  let at = await c.stop();
  assert.deepStrictEqual([at.line, at.reason, at.locals.b.value], [2, 'breakpoint', '4']);
  assert.match(c.output, /^"`i=` 3 \[ 3 \] <missing is not defined>$/m);
  await c.go();
  at = await c.stop();
  assert.deepStrictEqual([at.line, at.locals.b.value], [2, '5']);
  await c.go();
  await c.end(0);
  assert.strictEqual(c.output.match(/`i=`/g).length, 2);
  assert.match(c.output, /done/);
});

test('failures outside of the functions of a module', async () => {
  const cwd = project({
    'main.mjs': `import { check } from './check.mjs';
try { check(0); } catch { console.log('caught'); }
check(1);
`,
    'check.mjs': `export function check(n) {
  JSON.parse('{}');
  if (!n) throw new Error('none');
  throw new RangeError('far');
}
`,
    'late.mjs': 'await null;\nconst n = 1;\nn();\n',
    'value.mjs': '\nthrow { code: 7 };\n',
    'text.mjs': 'let a = 1;\nlet b = = 2;\n',
    'plain.js': '\nthrow new Error("once");\n',
  });
  const run = async (program) => {
    const c = new Client();
    await c.start(cwd, { program });
    const at = await c.stop();
    await c.go();
    await c.end(1);
    return [at.reason, at.text, at.frames.map((f) => `${f.name} ${path.basename(f.source.path ?? '')}:${f.line}`)];
  };
  assert.deepStrictEqual(await run('main.mjs'), ['exception', 'RangeError: far', ['check check.mjs:4', '(module) main.mjs:3']]);
  assert.deepStrictEqual(await run('late.mjs'), ['exception', 'TypeError: n is not a function', ['(module) late.mjs:3']]);
  assert.deepStrictEqual(await run('text.mjs'), ['exception', "SyntaxError: Unexpected token '='", ['(module) text.mjs:2']]);
  assert.deepStrictEqual(await run('plain.js'), ['exception', 'Error: once', ['(module) plain.js:2']]);
  assert.deepStrictEqual(await run('value.mjs'), ['exception', '{code: 7}', []]);
});

test('sources that were translated', async () => {
  // Three more lines in the translation, and one that has no code.
  const names = 'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/';
  const digit = (n) => names[n < 0 ? (-n << 1) | 1 : n << 1];
  const mappings = `;;;${[0, 1, 1, 2, 1].map((step) => `AA${digit(step)}A`).join(';')}`;
  const map = JSON.stringify({ version: 3, sources: ['a.ts'], mappings });
  const running = 'function twice(n) {\n  const all = n * 2;\n  return all;\n}\nconsole.log(twice(4));\n';
  const make = (address) => ({
    'a.ts': 'function twice(n: number) {\n  const all: number = n * 2;\n  return all;\n\n}\nconsole.log(twice(4));\n',
    'a.js': `"use strict";\n\n\n${running}//# sourceMappingURL=${address}\n`,
    'a.js.map': map,
  });
  const parsed = new SourceMap(map, '/x');
  assert.deepStrictEqual(parsed.original(5, 9), { path: '/x/a.ts', line: 2, column: 0 });
  assert.strictEqual(parsed.generated('/x/a.ts', 3).original, 4);
  assert.strictEqual(parsed.generated('/x/b.ts', 3), undefined);
  for (const address of ['a.js.map', `data:application/json;base64,${Buffer.from(map).toString('base64')}`]) {
    const cwd = project(make(address));
    const c = new Client();
    await c.start(cwd, { program: 'a.js' }, { 'a.ts': [3] });
    let at = await c.stop();
    assert.deepStrictEqual([at.file, at.line, at.reason, at.locals.all.value], ['a.ts', 3, 'breakpoint', '8']);
    assert.strictEqual(at.frames[1].line, 6);
    await c.breakpoints(path.join(cwd, 'a.ts'));
    await c.go('stepOut');
    at = await c.stop();
    assert.deepStrictEqual([at.file, at.line], ['a.ts', 6]);
    await c.go();
    await c.end(0);
  }
});

test('pausing, changing breakpoints while it runs, and ending everything', async () => {
  const cwd = project({ 'a.js': `require('child_process').spawn('sleep', ['98765']);
let n = 0;
setInterval(() => {
  n++;
}, 10);
` });
  const c = new Client();
  await c.start(cwd, { program: 'a.js' });
  await c.event('thread');
  await wait(300);
  await c.go('pause');
  let at = await c.stop();
  assert.strictEqual(at.file, 'a.js');
  await c.go();
  const { breakpoints } = await c.breakpoints(path.join(cwd, 'a.js'), 4);
  assert.deepStrictEqual([breakpoints[0].verified, breakpoints[0].line], [true, 4]);
  at = await c.stop();
  assert.deepStrictEqual([at.reason, at.line], ['breakpoint', 4]);
  const { folder } = c.adapter;
  assert.ok(fs.existsSync(folder));
  await c.ask('terminate');
  await c.ask('disconnect', { terminateDebuggee: true });
  await wait(200);
  assert.throws(() => execFileSync('pgrep', ['-f', 'sleep 9876[5]']));
  assert.ok(!fs.existsSync(folder));
});

test('a program that waits already', async () => {
  const cwd = project({ 'a.js': 'let n = 0;\nsetInterval(() => {\n  n++;\n}, 10);\n' });
  const child = spawn(process.execPath, ['--inspect=127.0.0.1:19337', 'a.js'], { cwd, stdio: 'ignore' });
  await wait(700);
  const c = new Client();
  await c.start(cwd, { port: 19337 }, { 'a.js': [3] }, 'attach');
  assert.strictEqual((await c.stop()).line, 3);
  await c.ask('disconnect', {});
  await wait(300);
  assert.strictEqual(child.exitCode, null);
  child.kill();
  const none = new Client();
  await assert.rejects(none.start(cwd, { port: 19338 }, {}, 'attach'), /No program waits/);
  const missing = new Client();
  await assert.rejects(missing.start(cwd, { runtimeExecutable: 'no-such-program' }), /was not found/);
});

test('threads of a program', async () => {
  const cwd = project({
    'main.js': `const { Worker } = require('node:worker_threads');
const one = new Worker(__dirname + '/part.js', { workerData: 20 });
one.on('message', (n) => {
  console.log('got', n);
});
`,
    'part.js': `const { parentPort, workerData } = require('node:worker_threads');
function twice(n) {
  const all = n * 2;
  return all;
}
parentPort.postMessage(twice(workerData));
`,
  });
  const c = new Client();
  await c.start(cwd, { program: 'main.js' }, { 'part.js': [4], 'main.js': [4] });
  const at = await c.stop();
  assert.deepStrictEqual([at.reason, at.file, at.line, at.locals.all.value], ['breakpoint', 'part.js', 4, '40']);
  assert.deepStrictEqual((await c.ask('threads')).threads.map((one) => one.name), ['part.js (1)']);
  assert.strictEqual((await c.ask('evaluate', { expression: 'n + 1', frameId: c.frame })).result, '21');
  await c.go('next');
  assert.strictEqual((await c.stop()).line, 6);
  await c.go();
  const back = await c.stop();
  assert.deepStrictEqual([back.file, back.line, back.locals.n.value], ['main.js', 4, '40']);
  await c.go();
  await c.end(0);
  assert.match(c.output, /got 40/);
});

test('a thread that fails', async () => {
  const cwd = project({
    'main.js': `const { Worker } = require('node:worker_threads');
new Worker(__dirname + '/part.js').on('error', (e) => console.log('seen', e.message));
`,
    'part.js': `function fail() { throw new Error('bad'); }
setTimeout(fail, 5);
`,
  });
  const c = new Client();
  await c.start(cwd, { program: 'main.js' });
  const at = await c.stop();
  assert.deepStrictEqual([at.reason, at.text, at.file, at.line], ['exception', 'Error: bad', 'part.js', 1]);
  await c.go();
  await c.end(0);
  assert.match(c.output, /seen bad/);
});

test('ending a program while a thread stands still', async () => {
  const cwd = project({
    'main.js': `const { Worker } = require('node:worker_threads');
new Worker('debugger; setInterval(() => {}, 1000);', { eval: true });
`,
  });
  const c = new Client();
  await c.start(cwd, { program: 'main.js' });
  await c.event('stopped');
  await c.ask('terminate');
  await c.event('terminated');
});

test('TypeScript as Node.js runs it', async (t) => {
  if (!process.features.typescript) return t.skip('this Node.js cannot run it');
  const cwd = project({ 'a.ts': `interface Shape {
  size: number;
}
function area(shape: Shape): number {
  const result: number = shape.size ** 2;
  return result;
}
console.log(area({ size: 3 }));
` });
  const c = new Client();
  await c.start(cwd, { program: 'a.ts' }, { 'a.ts': [6] });
  const at = await c.stop();
  assert.deepStrictEqual([at.file, at.line, at.locals.result.value], ['a.ts', 6, '9']);
  await c.go();
  await c.end(0);
});

test('messages of breakpoints in a thread', async () => {
  const cwd = project({
    'main.mjs': `import { Worker } from 'node:worker_threads';
new Worker(new URL('./part.mjs', import.meta.url), { workerData: 20 }).on('message', (n) => console.log('sum', n));
`,
    'part.mjs': `import { parentPort, workerData } from 'node:worker_threads';

let sum = 0;
for (let i = 1; i <= workerData; i++) {
  sum += i;
}
parentPort.postMessage(sum);
`,
  });
  const c = new Client();
  await c.start(cwd, { program: 'main.mjs' }, { 'part.mjs': [{ line: 5, hitCondition: '>= 18', logMessage: 'i is {i}, sum {sum}' }] });
  await c.end(0);
  assert.match(c.output, /i is 18, sum 153\ni is 19, sum 171\ni is 20, sum 190/);
});

test('breakpoints go on counting when others are added', async () => {
  const cwd = project({
    'main.js': `let n = 0;
const timer = setInterval(() => {
  n++;
  if (n === 40) clearInterval(timer);
}, 20);
`,
  });
  const c = new Client();
  const counted = { line: 3, hitCondition: '>= 30', logMessage: 'n is {n}' };
  await c.start(cwd, { program: 'main.js' }, { 'main.js': [counted] });
  for (let i = 0; i < 8; i++) {
    await new Promise((done) => setTimeout(done, 60));
    await c.breakpoints(path.join(cwd, 'main.js'), counted, ...(i % 2 ? [{ line: 4, condition: 'false' }] : []));
  }
  await c.end(0);
  assert.match(c.output, /^n is 29\nn is 30\n/m);
});

test('other users cannot find out how to reach the program', async () => {
  const cwd = project({
    'main.js': `const { hostname, port, pathname } = new URL(require('node:inspector').url());
require('node:http').get({ host: hostname, port, path: '/json/list' }, (answer) => {
  let text = '';
  answer.on('data', (part) => (text += part));
  answer.on('end', () => {
    console.log('at', hostname, 'tells', text.includes(pathname.slice(1)));
  });
});
`,
  });
  const c = new Client();
  await c.start(cwd, { program: 'main.js' });
  await c.end(0);
  assert.match(c.output, /^at 127\.0\.0\.1 tells false$/m);
  assert.doesNotMatch(c.output, /Debugger listening|nodejs\.org/);
});
