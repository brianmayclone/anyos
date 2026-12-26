'use strict';
// Finds the tests of a Python project and runs them with pytest, which also
// knows those of unittest.
const { spawn } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const { interpreter } = require('./python.js');
const t = require('./types');

const NAMED = /^(test_.*|.*_test)\.py$/;
const CLASS = /^(\s*)class\s+(\w+)\s*(?:\(([^)]*)\))?\s*:/;
const FUNCTION = /^(\s*)(?:async\s+)?def\s+(test\w*)\s*\(/;
const ENVIRONMENTS = new Set(['node_modules', '__pycache__', 'venv', 'env', 'build', 'dist', 'site-packages']);
const MARKS = ['pyproject.toml', 'requirements.txt', 'setup.py', 'pytest.ini', 'main.py', 'app.py'];
const MOST_FILES = 2000;
const LARGE = 2 << 20;
const LOOK = 100;

const width = (space) => space.replace(/\t/g, '        ').length;
const below = (item) => [...item.children.items.values()].flatMap((child) => [child, ...below(child)]);

/** Names of tests with their lines. Classes contain those further in. */
function tests(text) {
  const roots = [];
  let group;
  let quoted;
  text.split(/\r?\n/).forEach((line, number) => {
    // Examples in a long text are no tests.
    const quotes = line.match(/"""|'''/g) ?? [];
    const within = quoted;
    for (const quote of quotes) {
      if (!quoted) quoted = quote;
      else if (quoted === quote) quoted = undefined;
    }
    if (within || !line.trim() || line.trimStart().startsWith('#')) return;
    const depth = width(/^\s*/.exec(line)[0]);
    if (group && depth <= group.depth) group = undefined;
    const kind = CLASS.exec(line);
    if (kind && !group && !depth && (/^Test/.test(kind[2]) || /TestCase\b/.test(kind[3] ?? ''))) {
      group = { name: kind[2], line: number, depth, tests: [] };
      roots.push(group);
      return;
    }
    const found = FUNCTION.exec(line);
    if (!found) return;
    const test = { name: found[2], line: number, depth, tests: [] };
    if (group && (group.inside ??= depth) === depth) group.tests.push(test);
    else if (!depth) roots.push(test);
  });
  return roots.filter((r) => !('inside' in r) || r.tests.length);
}

function files(root) {
  const found = [];
  const walk = (folder, depth) => {
    let entries = [];
    try {
      entries = fs.readdirSync(folder, { withFileTypes: true });
    } catch {
      // Not readable, then it cannot be run either.
    }
    for (const entry of entries) {
      if (found.length >= MOST_FILES) return;
      const file = path.join(folder, entry.name);
      if (entry.isDirectory()) {
        if (depth < 12 && !ENVIRONMENTS.has(entry.name) && !entry.name.startsWith('.')) walk(file, depth + 1);
      } else if (NAMED.test(entry.name)) {
        found.push(file);
      }
    }
  };
  walk(root, 0);
  return found.sort();
}

class PythonTests {
  constructor(host) {
    this.host = host;
    if (!host.root || !MARKS.some((name) => fs.existsSync(path.join(host.root, name)))) return;
    const api = host.tests.create('python', 'Python');
    this.api = api;
    api.resolveHandler = (item) => item || this.find();
    api.refreshHandler = () => this.find();
    api.createRunProfile('Run', 1, (request, token) => this.run(request, token, false), true);
    api.createRunProfile('Debug', 2, (request, token) => this.run(request, token, true), true);
    host.events.save.event(({ uri }) => host.tests.looking && uri.scheme === 'file' && uri.fsPath.endsWith('.py') && this.find());
  }

  /** Items are called as pytest calls them, for example a_test.py::TestA::test_b. */
  find() {
    const items = [];
    for (const file of files(this.host.root)) {
      let text = '';
      try {
        if (fs.statSync(file).size < LARGE) text = fs.readFileSync(file, 'utf8');
      } catch {
        // Deleted meanwhile.
      }
      const found = tests(text);
      if (!found.length) continue;
      const name = path.relative(this.host.root, file);
      const item = this.api.createTestItem(name, name, t.Uri.file(file));
      this.fill(item, found);
      const known = this.api.items.get(name);
      items.push(known ? this.renew(known, item) : item);
    }
    this.api.items.replace(items);
  }

  fill(parent, list) {
    for (const { name, line, tests: inner } of list) {
      const item = this.api.createTestItem(`${parent.id}::${name}`, name, parent.uri);
      item.range = new t.Range(line, 0, line, 0);
      parent.children.add(item);
      this.fill(item, inner);
    }
  }

  /** Known tests keep their results, and those found while they ran stay. */
  renew(old, fresh) {
    old.range = fresh.range;
    const values = [...old.children.items.values()].filter((child) => child.id.startsWith(`${old.id}[`));
    old.children.replace([...values, ...[...fresh.children.items.values()].map((child) => {
      const known = old.children.get(child.id);
      return known ? this.renew(known, child) : child;
    })]);
    return old;
  }

  async run(request, token, debug) {
    const run = this.api.createTestRun(request);
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'anycode-tests-'));
    try {
      const all = request.include ?? [...this.api.items.items.values()];
      // What contains another one runs it, too.
      const chosen = all.filter((item) => {
        for (let above = item.parent; above; above = above.parent) if (all.includes(above)) return false;
        return true;
      });
      const wanted = new Set(chosen.flatMap((item) => [item, ...below(item)]).filter((item) => !item.children.size));
      for (const item of wanted) run.enqueued(item);
      const results = path.join(folder, 'results');
      const follower = new Follower(this, run);
      const args = ['--rootdir=.', '-p', 'anycode_pytest', '-p', 'no:cacheprovider', '--color=no', ...chosen.map((item) => item.id)];
      const env = { ANYCODE_TESTS: results, PYTHONPATH: [__dirname, process.env.PYTHONPATH].filter(Boolean).join(':'), PYTHONUNBUFFERED: '1' };
      let read = 0;
      const look = () => {
        if (!fs.existsSync(results)) return;
        const text = fs.readFileSync(results, 'utf8');
        const end = text.lastIndexOf('\n') + 1;
        for (const line of text.slice(read, end).split('\n')) if (line) follower.event(JSON.parse(line));
        read = Math.max(read, end);
      };
      const timer = setInterval(look, LOOK);
      let said;
      try {
        said = await (debug ? this.debug(args, env, token) : this.start(run, args, env, token));
      } finally {
        clearInterval(timer);
      }
      look();
      if (token.isCancellationRequested) return;
      for (const item of wanted) {
        if (follower.done.has(item) || below(item).some((child) => follower.done.has(child))) continue;
        run.errored(item, follower.broken.get(item.uri.fsPath) ?? new t.TestMessage(said?.trim().slice(-4096) || 'The tests ended before this one'));
      }
    } finally {
      fs.rmSync(folder, { recursive: true, force: true });
      run.end();
    }
  }

  start(run, args, env, token) {
    return new Promise((resolve, reject) => {
      const child = spawn(interpreter(this.host.root), ['-m', 'pytest', ...args], {
        cwd: this.host.root, env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'], detached: true,
      });
      const stop = token.onCancellationRequested(() => {
        try {
          process.kill(-child.pid, 'SIGKILL');
        } catch {
          // It has ended already.
        }
      });
      let said = '';
      for (const stream of [child.stdout, child.stderr]) {
        stream.setEncoding('utf8').on('data', (text) => {
          run.appendOutput(text);
          said = (said + text).slice(-8192);
        });
      }
      child.on('error', reject);
      child.on('close', () => {
        stop.dispose();
        resolve(said);
      });
    });
  }

  async debug(args, env, token) {
    const { debug } = this.host;
    const { root } = this.host;
    let stop;
    const ended = new Promise((resolve) => {
      stop = debug.events.ended.event((session) => session.configuration.env?.ANYCODE_TESTS === env.ANYCODE_TESTS && resolve());
    });
    const cancel = token.onCancellationRequested(() => debug.root?.stop());
    try {
      const good = await debug.request({ type: 'anycode-python', request: 'launch', name: 'pytest', module: 'pytest', args, cwd: root, env, python: [interpreter(root)] });
      if (!good) throw new Error('The debugger did not start');
      await ended;
    } finally {
      stop.dispose();
      cancel.dispose();
    }
    return undefined;
  }
}

/** Finds the tests that pytest reports. */
class Follower {
  constructor(tests, run) {
    Object.assign(this, { tests, run, done: new Set(), broken: new Map() });
  }

  item(id) {
    // Values of one test follow its name in brackets and may contain anything.
    const at = id.indexOf('[');
    const names = (at < 0 ? id : id.slice(0, at)).split('::');
    let item = this.tests.api.items.get(names[0]);
    for (let i = 1; item && i < names.length; i++) item = this.child(item, names.slice(0, i + 1).join('::'), names[i]);
    return item && at >= 0 ? this.child(item, id, id.slice(at + 1, -1)) : item;
  }

  child(parent, id, name) {
    const known = parent.children.get(id);
    if (known) return known;
    const item = this.tests.api.createTestItem(id, name, parent.uri);
    item.range = parent.range;
    parent.children.add(item);
    return item;
  }

  event({ kind, id, millis, text, values, file, line }) {
    const message = () => {
      const told = new t.TestMessage(text);
      // Python has no order for what is expected.
      if (values) Object.assign(told, { expectedOutput: values[0], actualOutput: values[1], sides: 'equal' });
      if (file) told.location = new t.Location(t.Uri.file(file), new t.Position(line - 1, 0));
      return told;
    };
    if (kind === 'broken') {
      this.broken.set(path.join(this.tests.host.root, id), message());
      return;
    }
    const item = this.item(id);
    if (!item) return;
    if (kind === 'start') return void this.run.started(item);
    this.done.add(item);
    if (kind === 'pass') this.run.passed(item, millis);
    else if (kind === 'skip') this.run.skipped(item);
    else this.run.failed(item, message(), millis);
  }
}

module.exports = { PythonTests, tests };
