'use strict';
// node --test tests/anycode_python.js
// Runs and debugs small programs. Needs Python with pytest and debugpy.
const assert = require('node:assert');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { test } = require('node:test');
const host = '../apps/anycode/extension-host/';
const { Debug } = require(`${host}debug.js`);
const { Tests } = require(`${host}tests.js`);
const { PythonTests, tests } = require(`${host}python-tests.js`);
const t = require(`${host}types.js`);

const SAMPLE = `import unittest

import pytest


def test_good():
    assert 1 + 1 == 2


def test_wrong():
    print("noise")
    assert [1, 2] == [1, 3]


@pytest.mark.parametrize("value", [1, "a::b [c]"])
def test_values(value):
    assert value != 1


@pytest.mark.skip
def test_later():
    pass


class TestGroup:
    def test_inner(self):
        def test_no(): ...

    async def helper(self): ...


class Old(unittest.TestCase):
    def test_equal(self):
        self.assertEqual(1, 2)


TEXT = """
def test_quoted():
"""
`;
const PROGRAM = `import sys


class Point:
    def __init__(self):
        self.x = 7


def double(number):
    point = Point()
    result = number * 2
    return result


print("sum", double(int(sys.argv[1])))
raise SystemExit(3)
`;

async function open(files) {
  const root = fs.realpathSync(fs.mkdtempSync(path.join(os.tmpdir(), 'anycode test ')));
  process.on('exit', () => fs.rmSync(root, { recursive: true, force: true }));
  for (const [name, text] of Object.entries({ 'requirements.txt': '', ...files })) {
    fs.mkdirSync(path.dirname(path.join(root, name)), { recursive: true });
    fs.writeFileSync(path.join(root, name), text);
  }
  const all = { root, stops: [], output: '', console: '', states: new Map(), names: new Map(), ended: undefined };
  const connection = {
    notifications: new Map(),
    request: async (method) => method === 'anycode/debugWanted' ? { run: 1, breakpoints: all.breakpoints ?? [], watches: [] } : undefined,
    notify(method, params) {
      if (method === 'anycode/tests') for (const one of params.controllers.flatMap((c) => c.tests)) all.names.set(one.id, one);
      if (method === 'anycode/testStates') for (const one of params.tests) all.states.set(one.id, one);
      if (method === 'anycode/testOutput') all.output += params.text;
      if (method === 'anycode/debugOutput') all.console += params.text;
      if (method === 'anycode/debugEnded') all.done?.(params);
      if (method === 'anycode/debug' && params.state === 'stopped' && all.last !== params.stop && params.frames.length) {
        all.last = params.stop;
        all.stops.push(params);
        connection.notifications.get('anycode/debugDo')({ run: 1, action: all.stops.length === 1 ? 'next' : 'continue' });
      }
    },
  };
  const about = {
    root, connection, extensions: [], folders: [], trusted: true, locale: 'en', events: { save: new t.EventEmitter() },
    activate: async () => {}, execute: async () => {}, log: (text) => { all.output += text; },
  };
  about.debug = new Debug(about);
  about.tests = new Tests(about);
  new PythonTests(about);
  await about.tests.look();
  about.tests.show();
  all.run = async (kind, choose = () => true) => {
    const ids = [...all.names.values()].filter(choose).map((one) => one.id);
    all.states.clear();
    await about.tests.run({ kind, runs: [{ controller: 1, tests: ids }] });
    about.tests.show();
    return Object.fromEntries([...all.states].filter(([, s]) => s.state !== 'waiting').map(([id, s]) => [all.names.get(id).label, s]));
  };
  all.start = (configuration, breakpoints) => new Promise((resolve) => {
    all.done = resolve;
    connection.notifications.get('anycode/debugStart')({ run: 1, name: 'x', configuration: { type: 'anycode-python', request: 'launch', ...configuration }, breakpoints });
  });
  return all;
}
const states = (results) => Object.fromEntries(Object.entries(results).map(([name, r]) => [name, r.state]));

test('names in the text', () => {
  assert.deepStrictEqual(tests(SAMPLE).map((f) => [f.name, f.line, f.tests.map((x) => x.name)]), [
    ['test_good', 5, []], ['test_wrong', 9, []], ['test_values', 15, []], ['test_later', 20, []],
    ['TestGroup', 24, ['test_inner']], ['Old', 31, ['test_equal']]]);
});

test('all tests of a project', async () => {
  const p = await open({ 'tests/test_a.py': SAMPLE, 'tests/helper.py': SAMPLE, '.venv/lib/test_x.py': SAMPLE });
  assert.deepStrictEqual([...p.names.values()].filter((one) => !one.depth).map((one) => one.label), ['tests/test_a.py']);
  const results = await p.run(1);
  assert.deepStrictEqual(states(results), {
    test_good: 'passed', test_wrong: 'failed', 1: 'failed', 'a::b [c]': 'passed', test_later: 'skipped', test_inner: 'passed', test_equal: 'failed' });
  assert.match(results.test_wrong.message, /\[1, 2\] == \[1, 3\]/);
  assert.deepStrictEqual(results.test_wrong.values, { left: '[1, 2]', right: '[1, 3]', expected: false });
  assert.deepStrictEqual([path.basename(results.test_wrong.file), results.test_wrong.line], ['test_a.py', 12]);
  // The library of unittest failed, but the own line is wanted.
  assert.deepStrictEqual([path.basename(results.test_equal.file), results.test_equal.line], ['test_a.py', 34]);
  assert.match(p.output, /noise/);
});

test('only some tests', async () => {
  const p = await open({ 'test_a.py': SAMPLE });
  assert.deepStrictEqual(states(await p.run(1, (one) => one.label === 'test_inner')), { test_inner: 'passed' });
});

test('a file that cannot start', async () => {
  const p = await open({ 'test_a.py': 'def test_x():\n    pass\n\nlet a = 1\n' });
  const { test_x } = await p.run(1);
  assert.strictEqual(test_x.state, 'failed');
  assert.match(test_x.message, /SyntaxError|invalid syntax/);
});

test('debugging a test', async () => {
  const p = await open({ 'test_a.py': SAMPLE });
  p.breakpoints = [{ path: path.join(p.root, 'test_a.py'), line: 10, enabled: true, condition: '' }];
  assert.deepStrictEqual(states(await p.run(2, (one) => one.label === 'test_wrong')), { test_wrong: 'failed' });
  assert.deepStrictEqual([p.stops[0].reason, p.stops[0].frames[0].name, p.stops[0].frames[0].line], ['breakpoint', 'test_wrong', 10]);
});

test('debugging a program', async () => {
  const p = await open({ 'main.py': PROGRAM });
  const program = path.join(p.root, 'main.py');
  const { code, error } = await p.start({ program, args: ['21'] }, [{ path: program, line: 10, enabled: true, condition: 'number > 20' }]);
  assert.strictEqual(error, undefined, p.output);
  assert.deepStrictEqual(p.stops.map((s) => s.frames[0].line), [10, 11, 15]);
  // An end with a failure counts as one.
  assert.strictEqual(p.stops[2].reason, 'exception');
  assert.deepStrictEqual(p.stops[1].locals.map((v) => [v.name, v.value, v.parts]).filter((v) => v[0] !== 'point'), [['number', '21', false], ['result', '42', false], ['Globals', '', true]]);
  assert.match(p.console, /sum 42/);
  assert.strictEqual(code, 3);
});
