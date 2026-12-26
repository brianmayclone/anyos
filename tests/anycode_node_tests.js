'use strict';
// node --test tests/anycode_node_tests.js
// Finds and runs small tests with the Node.js that runs this file.
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { test } = require('node:test');
const host = '../apps/anycode/extension-host/';
const { Tests } = require(`${host}tests.js`);
const { NodeTests, tests } = require(`${host}node-tests.js`);
const { NodeDebugger } = require(`${host}node-debug.js`);
const t = require(`${host}types.js`);

const SAMPLE = `const { test, describe, it } = require('node:test');
const assert = require('node:assert');
test('adds (1+1)', () => assert.strictEqual(1 + 1, 2));
test("wrong", () => {
  console.log('noise');
  assert.strictEqual(1, 2);
});
describe('a suite', () => {
  it('works', () => {});
  it('fails', async () => { throw new TypeError('bad'); });
  it.skip('later', () => {});
  describe('deep', () => {
    it('works', () => {});
  });
});
test('steps', async (t) => {
  await t.test('one', () => {});
  await t.test('two', () => {});
});
for (const n of [1]) test(\`made \${n}\`, () => {});
`;

function project(files) {
  const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'anycode test '));
  process.on('exit', () => fs.rmSync(folder, { recursive: true, force: true }));
  for (const [name, text] of Object.entries({ 'package.json': '{}', ...files })) {
    fs.mkdirSync(path.dirname(path.join(folder, name)), { recursive: true });
    fs.writeFileSync(path.join(folder, name), text);
  }
  return folder;
}

/** What anyOS Studio would know. */
async function open(files) {
  // The runner would else take our tests for its own.
  delete process.env.NODE_TEST_CONTEXT;
  const root = project(files);
  const states = new Map();
  let list = [];
  let output = '';
  const names = new Map();
  const covered = new Map();
  const connection = {
    notify(method, params) {
      if (method === 'anycode/tests') {
        list = params.controllers[0].tests;
        const above = [];
        for (const one of list) {
          above.length = one.depth;
          above.push(one.label);
          names.set(one.id, above.join(' > '));
        }
      } else if (method === 'anycode/testStates') {
        for (const one of params.tests) states.set(one.id, one);
      } else if (method === 'anycode/testCoverage') {
        for (const { file, lines } of params.files) covered.set(path.relative(root, file), lines);
      } else if (method === 'anycode/testOutput') output += params.text;
    },
  };
  const ended = new t.EventEmitter();
  const about = { root, connection, events: { save: new t.EventEmitter() }, debug: { events: { ended } } };
  about.debug.request = async (configuration) => {
    const adapter = new NodeDebugger();
    about.debug.stops = [];
    let seq = 100;
    const ask = (command, args = {}) => adapter.handleMessage({ seq: seq++, type: 'request', command, arguments: args });
    adapter.onDidSendMessage((m) => {
      if (m.event === 'stopped') {
        about.debug.stops.push(m.body.reason);
        ask('continue', { threadId: m.body.threadId });
      } else if (m.event === 'terminated') ended.fire({ configuration });
    });
    ask('initialize');
    ask('setBreakpoints', { source: { path: configuration.program }, breakpoints: [{ line: 5 }] });
    ask('launch', configuration);
    ask('configurationDone');
    return true;
  };
  about.tests = new Tests(about);
  const node = new NodeTests(about);
  await about.tests.look();
  about.tests.show();
  return {
    root, about, node, covered, list: () => list, output: () => output,
    async run(...chosen) {
      states.clear();
      const ids = list.filter((one) => !chosen.length || chosen.includes(names.get(one.id))).map((one) => one.id);
      await about.tests.run({ kind: this.kind ?? 1, runs: [{ controller: 1, tests: ids }] });
      about.tests.show();
      return Object.fromEntries([...states].filter(([, s]) => s.state !== 'waiting').map(([id, s]) => [names.get(id).replace(/^.*?\.[cm]?js > /, ''), s]));
    },
  };
}
const states = (results) => Object.fromEntries(Object.entries(results).map(([name, r]) => [name, r.state]));

test('names in the text', () => {
  const found = tests(SAMPLE);
  assert.deepStrictEqual(found.map((f) => [f.name, f.line, f.suite, f.tests.length]), [
    ['adds (1+1)', 2, false, 0], ['wrong', 3, false, 0], ['a suite', 7, true, 4], ['steps', 15, false, 2]]);
});

test('all tests of a project', async () => {
  const p = await open({ 'test/a.js': SAMPLE, 'b.test.mjs': `import test from 'node:test';\ntest('b', () => {});\n`, 'test/helper.js': 'exports.x = 1;\n', 'other.js': SAMPLE });
  assert.deepStrictEqual(p.list().filter((one) => !one.depth).map((one) => one.label), ['b.test.mjs', 'test/a.js']);
  const results = await p.run();
  assert.deepStrictEqual(states(results), {
    b: 'passed', 'adds (1+1)': 'passed', wrong: 'failed', 'a suite > works': 'passed', 'a suite > fails': 'failed', 'a suite > later': 'skipped',
    'a suite > deep > works': 'passed', 'steps > one': 'passed', 'steps > two': 'passed', 'made 1': 'passed',
  });
  assert.match(results.wrong.message, /1 !== 2/);
  assert.deepStrictEqual(results.wrong.values, { left: '2', right: '1', expected: true });
  assert.strictEqual(results['a suite > fails'].values, undefined);
  assert.deepStrictEqual([path.basename(results.wrong.file), results.wrong.line], ['a.js', 6]);
  assert.deepStrictEqual([results['a suite > fails'].message, results['a suite > fails'].line], ['bad', 10]);
  assert.match(p.output(), /noise/);
});

test('only some tests', async () => {
  const p = await open({ 'test/a.js': SAMPLE });
  assert.deepStrictEqual(states(await p.run('test/a.js > adds (1+1)')), { 'adds (1+1)': 'passed' });
  assert.deepStrictEqual(states(await p.run('test/a.js > a suite > deep > works')), { 'a suite > deep > works': 'passed' });
  assert.deepStrictEqual(states(await p.run('test/a.js > steps > two')), { 'steps > two': 'passed' });
});

test('a file that cannot start', async () => {
  const p = await open({ 'test/a.js': `const { test } = require('node:test');\ntest('x', () => {});\nlet a = = 1;\n` });
  const { x } = await p.run();
  assert.strictEqual(x.state, 'failed');
  assert.match(x.message, /SyntaxError/);
  assert.strictEqual(x.line, 3);
});

test('debugging a test', async () => {
  const p = await open({ 'test/a.js': SAMPLE });
  p.kind = 2;
  assert.deepStrictEqual(states(await p.run('test/a.js > wrong')), { wrong: 'failed' });
  assert.deepStrictEqual(p.about.debug.stops, ['breakpoint']);
});

test('coverage of several test files', async () => {
  const lib = `// Sizes.
/**
 * Two ways.
 */
exports.size = (n) => {
  if (n > 5) {
    return 'large';
  }

  return 'small';
};
exports.never = () => {
  return 1;
};
`;
  const one = (n) => `const { test } = require('node:test');\ntest('x', () => { require('../lib.js').size(${n}); });\n`;
  const p = await open({ 'lib.js': lib, 'test/a.js': one(1), 'test/b.js': one(9), 'test/c.js': `require('node:test').test('bad', () => { throw new Error('no'); });\n` });
  p.kind = 3;
  const results = await p.run();
  assert.strictEqual(results.bad.state, 'failed');
  assert.deepStrictEqual([...p.covered.keys()], ['lib.js']);
  const lines = p.covered.get('lib.js');
  const reached = Object.fromEntries(lines.filter((_, i) => i % 2 === 0).map((line, i) => [line, lines[i * 2 + 1] > 0]));
  assert.deepStrictEqual(Object.keys(reached).map(Number), [5, 6, 7, 8, 10, 11, 12, 13, 14]);
  assert.deepStrictEqual([reached[7], reached[10], reached[13]], [true, true, false]);
});

test('tests in TypeScript', async (t) => {
  if (!process.features.typescript) return t.skip('this Node.js cannot run it');
  const p = await open({ 'a.test.ts': `import { test } from 'node:test';\nimport { twice } from './lib.ts';\ntest('ts', () => { if (twice(2) !== 4) throw new Error(); });\n`, 'lib.ts': 'export const twice = (n: number): number => n * 2;\n', 'x.test.d.ts': "import 'node:test';\n", 'package.json': '{"type":"module"}' });
  assert.deepStrictEqual(p.list().filter((one) => !one.depth).map((one) => one.label), ['a.test.ts']);
  assert.deepStrictEqual(states(await p.run()), { ts: 'passed' });
});
