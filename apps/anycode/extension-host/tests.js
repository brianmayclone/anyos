'use strict';
// Tests that extensions find and run. anyOS Studio shows them in its test view.
const t = require('./types');

const plain = (text) => String(text?.value ?? text ?? '').replace(/\x1b(?:\[[0-?]*[ -/]*[@-~]|\][^\x07\x1b]*(?:\x07|\x1b\\)|[ -/]*[0-~])/g, '').replace(/\r\n?/g, '\n');
const words = (text) => plain(text).replace(/\$\([\w-]+(~spin)?\)\s*/g, '').replace(/\s+/g, ' ').trim();
/** Files of a project are resolved without being asked, up to this many. */
const MOST = 1000;

/** The items below another one, or below the controller. */
class Collection {
  constructor(tests, parent) {
    this.tests = tests;
    this.parent = parent;
    this.items = new Map();
  }
  get size() {
    return this.items.size;
  }
  get(id) {
    return this.items.get(id);
  }
  add(item) {
    const before = this.items.get(item.id);
    if (before && before !== item) before.parent = undefined;
    if (item.parent && item.parent !== this.parent) item.parent.children.items.delete(item.id);
    item.parent = this.parent;
    this.items.set(item.id, item);
    this.tests.changed();
  }
  delete(id) {
    if (this.items.delete(id)) this.tests.changed();
  }
  replace(items) {
    this.items.clear();
    for (const item of items) this.add(item);
    this.tests.changed();
  }
  forEach(call, self) {
    for (const item of [...this.items.values()]) call.call(self, item, this);
  }
  [Symbol.iterator]() {
    return this.items[Symbol.iterator]();
  }
}

class Item {
  constructor(tests, id, label, uri) {
    this.id = id;
    this.uri = uri;
    this.parent = undefined;
    this.children = new Collection(tests, this);
    // These appear in the list, so a change has to reach it.
    const shown = { label, description: undefined, sortText: undefined, range: undefined, error: undefined, busy: false, canResolveChildren: false, tags: [] };
    for (const name of Object.keys(shown)) {
      Object.defineProperty(this, name, {
        enumerable: true,
        get: () => shown[name],
        set: (value) => {
          shown[name] = value;
          tests.changed();
        },
      });
    }
  }
}

const below = (item) => [...item.children.items.values()].flatMap((child) => [child, ...below(child)]);

function sorted(items) {
  const key = (item) => item.sortText ?? item.label;
  return [...items.values()].sort((a, b) => {
    if (!a.sortText && !b.sortText && a.range && b.range && a.uri?.fsPath === b.uri?.fsPath) return a.range.start.line - b.range.start.line;
    return String(key(a)).localeCompare(String(key(b)), undefined, { numeric: true });
  });
}

const LONGEST_VALUE = 65536;

/** What a failure says, and where. A message with `sides` names its values itself. */
function told(messages) {
  const all = [messages ?? []].flat();
  const lines = all.map((m) => {
    const parts = [plain(m.message)];
    if (m.expectedOutput !== undefined && !m.sides) parts.push(`Expected: ${plain(m.expectedOutput)}`, `Actual: ${plain(m.actualOutput)}`);
    return parts.join('\n');
  });
  const place = all.find((m) => m.location?.uri?.scheme === 'file')?.location;
  const two = all.findLast((m) => m.expectedOutput !== undefined && m.actualOutput !== undefined);
  const cut = (value) => plain(value).slice(0, LONGEST_VALUE);
  const values = two && { left: cut(two.expectedOutput), right: cut(two.actualOutput), expected: two.sides !== 'equal' };
  return { message: lines.join('\n\n').slice(0, 16384), values, file: place?.uri.fsPath, line: place ? (place.range?.start?.line ?? 0) + 1 : undefined };
}

class Tests {
  constructor(host) {
    this.host = host;
    this.controllers = new Map();
    this.next = 1;
    this.numbers = new WeakMap();
    this.items = new Map();
    this.states = new Map();
    this.runs = new Set();
    this.looking = false;
  }

  listen(on) {
    on('anycode/testLook', ({ again }) => this.look(again));
    on('anycode/testRun', (request) => this.run(request));
    on('anycode/testStop', () => {
      this.source?.cancel();
      for (const run of this.runs) run.source.cancel();
    });
  }

  tell(method, fields) {
    this.host.connection.notify(`anycode/test${method}`, fields);
  }

  number(item) {
    let number = this.numbers.get(item);
    if (!number) this.numbers.set(item, (number = this.next++));
    return number;
  }

  // ── The list ──

  /** Somebody looks at the tests, so they have to be found. */
  async look(again) {
    this.looking = true;
    this.changed();
    for (const controller of this.controllers.values()) await this.resolve(controller, again);
  }

  async resolve(controller, again) {
    const attempt = async (call) => {
      try {
        await call();
      } catch (error) {
        console.error(error);
      }
    };
    if (again && controller.api.refreshHandler) await attempt(() => controller.api.refreshHandler(new t.CancellationTokenSource().token));
    if (!controller.api.resolveHandler) return;
    if (!controller.resolved) {
      controller.resolved = true;
      await attempt(() => controller.api.resolveHandler(undefined));
    }
    const asked = (controller.asked ??= new WeakSet());
    for (let count = 0; count < MOST; count++) {
      const item = [...controller.api.items.items.values()].flatMap((i) => [i, ...below(i)]).find((i) => i.canResolveChildren && !asked.has(i));
      if (!item) break;
      asked.add(item);
      await attempt(() => controller.api.resolveHandler(item));
    }
  }

  changed() {
    if (!this.looking || this.timer) return;
    this.timer = setTimeout(() => {
      this.timer = undefined;
      this.show();
    }, 80);
  }

  show() {
    this.items.clear();
    const controllers = [...this.controllers.values()].map((controller) => {
      const tests = [];
      const add = (items, depth) => {
        for (const item of sorted(items)) {
          const id = this.number(item);
          this.items.set(id, item);
          const file = item.uri?.scheme === 'file' ? item.uri.fsPath : undefined;
          const label = words(item.label) || String(item.id);
          tests.push({ id, depth, label, file, line: file ? (item.range?.start.line ?? 0) + 1 : 0 });
          add(item.children.items, depth + 1);
        }
      };
      add(controller.api.items.items, 0);
      const covers = [...controller.profiles].some((p) => p.kind === 3);
      return { id: controller.number, label: words(controller.api.label) || controller.api.id, covers, tests };
    });
    this.host.connection.notify('anycode/tests', { controllers });
  }

  // ── Results ──

  state(controller, item, state, fields = {}) {
    const known = this.states.get(controller) ?? new Map();
    this.states.set(controller, known);
    known.set(this.number(item), { id: this.number(item), state, ...fields });
    this.sending ??= setTimeout(() => this.flush(), 50);
  }

  flush() {
    clearTimeout(this.sending);
    this.sending = undefined;
    for (const [controller, states] of this.states) this.tell('States', { controller: controller.number, tests: [...states.values()] });
    this.states.clear();
  }

  // ── Running ──

  async run({ kind, runs }) {
    this.source = new t.CancellationTokenSource();
    const { token } = this.source;
    let problem;
    await Promise.all(
      runs.map(async ({ controller: number, tests }) => {
        const controller = [...this.controllers.values()].find((c) => c.number === number);
        const fitting = [...(controller?.profiles ?? [])].filter((p) => p.kind === kind);
        const profile = fitting.find((p) => p.isDefault) ?? fitting[0];
        if (!profile) {
          problem = { 1: 'These tests cannot be run', 2: 'These tests cannot be debugged', 3: 'The coverage of these tests cannot be measured' }[kind];
          return;
        }
        const chosen = new Set(tests.map((id) => this.items.get(id)).filter(Boolean));
        // The topmost ones stand for all below them.
        const partly = (item) => below(item).some((child) => !chosen.has(child));
        const alone = chosen.size === 1;
        for (const item of [...chosen]) if (!alone && partly(item)) chosen.delete(item);
        const include = [...chosen].filter((item) => !chosen.has(item.parent));
        const all = [...controller.api.items.items.values()].every((item) => chosen.has(item));
        const request = new t.TestRunRequest(all ? undefined : include, undefined, profile, false);
        request.preserveFocus = true;
        try {
          await profile.runHandler(request, token);
        } catch (error) {
          console.error(error);
          problem = plain(error?.message ?? error);
        }
        const open = [...this.runs].filter((run) => run.controller === controller);
        await Promise.all(open.map((run) => run.ended));
      }),
    );
    this.flush();
    this.tell('End', { problem });
  }

  create(id, label) {
    if (this.controllers.has(id)) throw new Error(`There is a test controller ${id} already`);
    const controller = { number: this.next++, profiles: new Set() };
    const api = {
      id,
      label,
      items: undefined,
      resolveHandler: undefined,
      refreshHandler: undefined,
      createTestItem: (key, name, uri) => new Item(this, key, name, uri),
      createRunProfile: (name, kind, runHandler, isDefault = false, tag, supportsContinuousRun = false) => {
        const changed = new t.EventEmitter();
        const profile = {
          label: name, kind, runHandler, isDefault, tag, supportsContinuousRun,
          configureHandler: undefined, loadDetailedCoverage: undefined, loadDetailedCoverageForTest: undefined,
          onDidChangeDefault: changed.event,
          dispose: () => controller.profiles.delete(profile),
        };
        controller.profiles.add(profile);
        return profile;
      },
      createTestRun: (request, name, persist = true) => this.open(controller, request, name, persist),
      invalidateTestResults: (items) => {
        const roots = items ? [items].flat() : [...api.items.items.values()];
        for (const item of roots.flatMap((i) => [i, ...below(i)])) this.state(controller, item, 'new');
      },
      dispose: () => {
        this.controllers.delete(id);
        this.changed();
      },
    };
    api.items = new Collection(this, undefined);
    controller.api = api;
    this.controllers.set(id, controller);
    // Handlers are set right after this.
    if (this.looking) setTimeout(() => this.resolve(controller), 0);
    this.changed();
    return api;
  }

  /** A run as the extension sees it. */
  open(controller, request, name, isPersisted) {
    const run = { controller, source: new t.CancellationTokenSource(this.source?.token) };
    const disposed = new t.EventEmitter();
    const covered = [];
    let done = false;
    run.ended = new Promise((resolve) => (run.end = resolve));
    this.runs.add(run);
    const state = (kind) => (item, millis) => done || this.state(controller, item, kind, { millis: Number.isFinite(millis) ? Math.round(millis) : undefined });
    const failed = (item, messages, millis) =>
      done || this.state(controller, item, 'failed', { millis: Number.isFinite(millis) ? Math.round(millis) : undefined, ...told(messages) });
    return {
      name,
      isPersisted,
      token: run.source.token,
      enqueued: state('waiting'),
      started: state('running'),
      skipped: state('skipped'),
      passed: state('passed'),
      failed,
      errored: failed,
      appendOutput: (text) => this.tell('Output', { text: plain(text) }),
      addCoverage: (file) => covered.push(file),
      onDidDispose: disposed.event,
      end: async () => {
        if (done) return;
        done = true;
        await this.coverage(request?.profile, covered, run.source.token);
        this.runs.delete(run);
        this.flush();
        disposed.fire();
        run.end();
      },
    };
  }

  /** Lines and how often they ran. */
  async coverage(profile, covered, token) {
    const files = [];
    for (const file of covered) {
      if (file.uri?.scheme !== 'file') continue;
      let details = file.detailedCoverage;
      try {
        details ??= await profile?.loadDetailedCoverage?.(undefined, file, token);
      } catch (error) {
        console.error(error);
      }
      const lines = new Map();
      for (const part of details ?? []) {
        if (!(part instanceof t.StatementCoverage)) continue;
        const line = (part.location.start?.line ?? part.location.line) + 1;
        const count = Number(part.executed);
        // A line counts as reached only if all that begins there is.
        lines.set(line, Math.min(lines.get(line) ?? Infinity, count));
      }
      files.push({ file: file.uri.fsPath, lines: [...lines].flat() });
    }
    if (files.length) this.tell('Coverage', { files });
  }
}

module.exports = { Tests };
