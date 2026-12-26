'use strict';
// Finds and runs the tests that use node:test, the test runner of Node.js. They
// appear beside those of extensions. Other runners bring an own extension.
const { spawn } = require('node:child_process');
const fs = require('node:fs');
const os = require('node:os');
const path = require('node:path');
const t = require('./types');

const REPORTER = path.join(__dirname, 'node-reporter.js');
// Node.js runs TypeScript as it is, since version 22.18.
const SCRIPT = /(?<!\.d)\.[cm]?[jt]s$/;
// The names that Node.js itself looks for.
const NAMED = /^(test|test-.+|.+[.\-_]test)\.[cm]?[jt]s$/;
const USES = /(?:from|require\(|import)\s*['"]node:test['"]/;
const BEGINS = /^(\s*)(?:(?:await|return|void)\s+)?(?:[\w$]+\.)?(test|it|describe|suite)(?:\.(?:skip|todo|only))?\s*\(\s*(['"`])((?:\\.|(?!\3).)*)\3/;
const MOST_FILES = 2000;
const LARGE = 2 << 20;
const LOOK = 100;
const KINDS = { Run: 1, Debug: 2, Coverage: 3 };

/** Names of tests with their lines, nested as they are indented. */
function tests(text) {
  const roots = [];
  const above = [];
  text.split(/\r?\n/).forEach((line, number) => {
    const found = BEGINS.exec(line);
    if (!found || (found[3] === '`' && found[4].includes('${'))) return;
    const depth = found[1].replace(/\t/g, '    ').length;
    while (above.length && above.at(-1).depth >= depth) above.pop();
    const name = found[4].replace(/\\(.)/g, (_, c) => ({ n: '\n', t: '\t' })[c] ?? c);
    const test = { name, line: number, suite: found[2] === 'describe' || found[2] === 'suite', depth, tests: [] };
    (above.at(-1)?.tests ?? roots).push(test);
    above.push(test);
  });
  return roots;
}

function files(root) {
  const found = [];
  const walk = (folder, within, depth) => {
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
        if (depth < 12 && entry.name !== 'node_modules' && !entry.name.startsWith('.')) walk(file, within || entry.name === 'test', depth + 1);
      } else if (within ? SCRIPT.test(entry.name) : NAMED.test(entry.name)) {
        found.push(file);
      }
    }
  };
  walk(root, false, 0);
  return found;
}

const exactly = (name) => `/^${name.replace(/[\\^$.*+?()[\]{}|/]/g, '\\$&')}$/`;
const below = (item) => [...item.children.items.values()].flatMap((child) => [child, ...below(child)]);

class NodeTests {
  constructor(host) {
    this.host = host;
    this.suites = new WeakSet();
    if (!host.root || !fs.existsSync(path.join(host.root, 'package.json'))) return;
    const api = host.tests.create('node', 'Node.js');
    this.api = api;
    api.resolveHandler = (item) => item || this.find();
    api.refreshHandler = () => this.find();
    for (const [name, kind] of Object.entries(KINDS)) api.createRunProfile(name, kind, (request, token) => this.run(request, token, kind), true);
    host.events.save.event(({ uri }) => host.tests.looking && uri.scheme === 'file' && SCRIPT.test(uri.fsPath) && this.find());
  }

  find() {
    const items = [];
    for (const file of files(this.host.root)) {
      let text = '';
      try {
        if (fs.statSync(file).size < LARGE) text = fs.readFileSync(file, 'utf8');
      } catch {
        // Deleted meanwhile.
      }
      if (!USES.test(text)) continue;
      const item = this.api.createTestItem(file, path.relative(this.host.root, file), t.Uri.file(file));
      this.fill(item, tests(text));
      items.push(this.api.items.get(file) ? this.renew(this.api.items.get(file), item) : item);
    }
    this.api.items.replace(items);
  }

  fill(parent, list) {
    for (const { name, line, suite, tests: inner } of list) {
      const item = this.api.createTestItem(`${parent.id}\n${name}`, name, parent.uri);
      item.range = new t.Range(line, 0, line, 0);
      if (suite) this.suites.add(item);
      parent.children.add(item);
      this.fill(item, inner);
    }
  }

  /** Known tests keep their results. */
  renew(old, fresh) {
    old.range = fresh.range;
    old.children.replace([...fresh.children.items.values()].map((child) => {
      const known = old.children.get(child.id);
      return known ? this.renew(known, child) : child;
    }));
    return old;
  }

  async run(request, token, kind) {
    const run = this.api.createTestRun(request);
    const debug = kind === KINDS.Debug;
    const covered = kind === KINDS.Coverage ? new Map() : undefined;
    try {
      const chosen = new Map();
      for (const item of request.include ?? [...this.api.items.items.values()]) {
        let file = item;
        while (file.parent) file = file.parent;
        chosen.set(file, [...(chosen.get(file) ?? []), item]);
      }
      if (debug && chosen.size > 1) throw new Error('Only the tests of one file can be debugged at once');
      for (const [file, items] of chosen) {
        if (token.isCancellationRequested) break;
        await this.file(run, file, items.includes(file) ? undefined : items, token, debug, covered);
      }
      this.cover(run, covered, new Set(this.api.items.items.keys()));
    } finally {
      run.end();
    }
  }

  /** Every test file is a program of its own, and they can reach the same lines. */
  count(covered, files) {
    for (const { path: name, lines } of files) {
      const known = covered.get(name) ?? new Map();
      covered.set(name, known);
      for (const [line, count] of lines) known.set(line, (known.get(line) ?? 0) + count);
    }
  }

  /** The tests themselves and packages say nothing about the project. */
  cover(run, covered, tests) {
    const real = new Set([...tests].map((name) => fs.realpathSync(name)));
    const root = fs.realpathSync(this.host.root);
    for (const [name, lines] of covered ?? []) {
      const rel = path.relative(root, name);
      if (real.has(name) || rel.startsWith('..') || rel.split(path.sep).includes('node_modules')) continue;
      const parts = [...lines].map(([line, count]) => new t.StatementCoverage(count, new t.Position(line - 1, 0)));
      run.addCoverage(t.FileCoverage.fromDetails(t.Uri.file(path.join(this.host.root, rel)), parts));
    }
  }

  /** Runs one file, or only these tests of it. */
  async file(run, file, items, token, debug, covered) {
    const names = new Set();
    for (const item of items ?? []) {
      for (const inner of [item, ...below(item)]) names.add(inner.label);
      // A test has to run for those within it. A suite always does.
      for (let above = item.parent; above?.parent; above = above.parent) if (!this.suites.has(above)) names.add(above.label);
    }
    const wanted = items && new Set(items.flatMap((item) => [item, ...below(item)]));
    for (const item of wanted ?? below(file)) run.enqueued(item);
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), 'anycode-tests-'));
    const results = path.join(folder, 'results');
    const options = [`--test-reporter=${REPORTER}`, '--test-reporter-destination=stdout', ...[...names].map((name) => `--test-name-pattern=${exactly(name)}`)];
    if (covered) options.unshift('--experimental-test-coverage');
    const env = { ANYCODE_TESTS: results };
    const follower = new Follower(this, run, file, wanted);
    let read = 0;
    let rest = '';
    const look = () => {
      if (!fs.existsSync(results)) return;
      const all = fs.readFileSync(results);
      const lines = (rest + all.subarray(read).toString()).split('\n');
      read = all.length;
      rest = lines.pop();
      for (const line of lines) {
        const event = JSON.parse(line);
        if (event.kind === 'coverage') this.count(covered, event.files);
        else follower.event(event);
      }
    };
    const timer = setInterval(look, LOOK);
    try {
      const said = debug ? await this.debug(file, options, env, token) : await this.start(run, file, options, env, token);
      look();
      // It never came to its tests, for example because the text is wrong.
      if (!follower.count && !token.isCancellationRequested) {
        const place = said?.split(file.id)[1]?.match(/^:(\d+)/);
        const line = place ? Number(place[1]) - 1 : 0;
        const message = new t.TestMessage(said?.trim() || 'The file ended before its tests');
        message.location = new t.Location(file.uri, new t.Position(line, 0));
        for (const item of wanted ?? below(file)) run.errored(item, message);
        if (!below(file).length) run.errored(file, message);
      }
    } finally {
      clearInterval(timer);
      fs.rmSync(folder, { recursive: true, force: true });
    }
  }

  start(run, file, options, env, token) {
    return new Promise((resolve, reject) => {
      const child = spawn('node', [...options, file.id], { cwd: this.host.root, env: { ...process.env, ...env }, stdio: ['ignore', 'pipe', 'pipe'], detached: true });
      const kill = () => {
        try {
          process.kill(-child.pid, 'SIGKILL');
        } catch {
          // It has ended already.
        }
      };
      const stop = token.onCancellationRequested(kill);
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

  async debug(file, runtimeArgs, env, token) {
    const { debug } = this.host;
    let stop;
    const ended = new Promise((resolve) => {
      stop = debug.events.ended.event((session) => session.configuration.program === file.id && resolve());
    });
    const cancel = token.onCancellationRequested(() => debug.root?.stop());
    try {
      const good = await debug.request({ type: 'anycode-node', request: 'launch', name: file.label, program: file.id, cwd: this.host.root, runtimeArgs, env });
      if (!good) throw new Error('The debugger did not start');
      await ended;
    } finally {
      stop.dispose();
      cancel.dispose();
    }
    return undefined;
  }
}

/** Finds the tests that Node.js reports. A test comes after those within it. */
class Follower {
  constructor(tests, run, file, wanted) {
    Object.assign(this, { tests, run, file, wanted, count: 0, inner: [] });
    this.names = [];
  }

  event({ kind, name, nesting, ...about }) {
    this.count++;
    if (kind === 'start') {
      this.names.length = nesting;
      this.names[nesting] = name;
      const item = this.item(this.names, false);
      if (item && !item.children.size && (!this.wanted || this.wanted.has(item))) this.run.started(item);
      return;
    }
    const inner = this.inner[nesting + 1] ?? [];
    this.inner.length = nesting + 1;
    (this.inner[nesting] ??= []).push({ kind, name, inner, ...about });
    if (nesting) return;
    this.inner = [];
    this.result([], { kind, name, inner, ...about });
  }

  item(names, make, line) {
    let item = this.file;
    for (const name of names) {
      const id = `${item.id}\n${name}`;
      let next = item.children.get(id);
      if (!next) {
        if (!make) return undefined;
        // The name was put together while it ran.
        next = this.tests.api.createTestItem(id, name, this.file.uri);
        if (line) next.range = new t.Range(line - 1, 0, line - 1, 0);
        item.children.add(next);
      }
      item = next;
    }
    return item;
  }

  result(above, { kind, name, inner, millis, error, line, skipped }) {
    // Left out because of the choice of the user.
    if (skipped === 'test name does not match pattern') return;
    const names = [...above, name];
    const known = this.item(names, false);
    if (this.wanted && known && !this.wanted.has(known) && !inner.length) return;
    for (const one of inner) this.result(names, one);
    // Suites have no result of their own, unless something outside of a test failed.
    if (inner.length && (kind === 'pass' || error?.inner)) return;
    const item = known ?? this.item(names, true, line);
    if (skipped !== undefined) return this.run.skipped(item);
    if (kind === 'pass') return this.run.passed(item, millis);
    const message = new t.TestMessage(error.text);
    if (error.values) Object.assign(message, { expectedOutput: error.values[0], actualOutput: error.values[1], sides: 'named' });
    if (error.file) message.location = new t.Location(t.Uri.file(error.file), new t.Position(error.line - 1, 0));
    this.run.failed(item, message, millis);
  }
}

module.exports = { NodeTests, tests };
