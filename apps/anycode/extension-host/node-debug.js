'use strict';
// The debugger for Node.js. To the debug view it speaks the Debug Adapter
// Protocol like those of extensions, to the program that of its own inspector.
const { spawn } = require('node:child_process');
const crypto = require('node:crypto');
const fs = require('node:fs');
const http = require('node:http');
const os = require('node:os');
const path = require('node:path');
const { fileURLToPath, pathToFileURL } = require('node:url');
const { SourceMap } = require('./source-map.js');

const LOOK = 40;
const MANY = 1000;
const FAR = 2000;
const LARGE = 8 * 1024 * 1024;
const ATTACH = path.join(__dirname, 'node-attach.js');
const FAILED = path.join(__dirname, 'node-failed.js');
// Written by Node.js for people who bring their own debugger.
const CHATTER = /^(?:Debugger listening on ws:.*|Debugger ending on ws:.*|For help, see: https:\/\/nodejs\.org\/.*inspector|Debugger attached\.|Waiting for the debugger to disconnect\.\.\.)\r?\n/gm;
const MODULE = ['exports', 'require', 'module', '__filename', '__dirname'];
const INNER = new Set(['local', 'block', 'catch', 'with']);

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

// A whole text of less than 64 KiB, with a mask.
const HEAD = Buffer.from([0x81, 0xfe]);

/** The inspector's side of a WebSocket. */
class Wire {
  static open(url, receive, closed) {
    const { hostname, port, pathname } = new URL(url);
    return new Promise((resolve, reject) => {
      const request = http.get({
        host: hostname, port, path: pathname,
        headers: { Connection: 'Upgrade', Upgrade: 'websocket', 'Sec-WebSocket-Version': 13, 'Sec-WebSocket-Key': crypto.randomBytes(16).toString('base64') },
      });
      request.on('error', reject);
      request.on('response', () => reject(new Error('The program refused the debugger')));
      request.on('upgrade', (_, socket, head) => resolve(new Wire(socket, head, receive, closed)));
    });
  }

  constructor(socket, head, receive, closed) {
    Object.assign(this, { socket, receive, buffer: head, parts: [], next: 1, ahead: 0, waiting: new Map() });
    socket.setNoDelay(true);
    socket.on('data', (data) => {
      this.buffer = Buffer.concat([this.buffer, data]);
      this.hurry();
      this.read();
    });
    socket.on('error', () => {});
    socket.on('close', () => {
      for (const { reject } of this.waiting.values()) reject(new Error('The program has ended'));
      this.waiting.clear();
      closed();
    });
    this.closing = false;
    setImmediate(() => this.read());
  }

  read() {
    for (;;) {
      const { buffer } = this;
      if (buffer.length < 2) return;
      let length = buffer[1] & 127;
      let at = 2;
      if (length === 126) {
        if (buffer.length < 4) return;
        [length, at] = [buffer.readUInt16BE(2), 4];
      } else if (length === 127) {
        if (buffer.length < 10) return;
        [length, at] = [Number(buffer.readBigUInt64BE(2)), 10];
      }
      if (buffer.length < at + length) return;
      const kind = buffer[0] & 15;
      const data = buffer.subarray(at, at + length);
      this.buffer = buffer.subarray(at + length);
      if (kind === 8) this.close();
      else if (kind === 9) this.write(10, data);
      else if (kind < 3) {
        this.parts.push(data);
        if (!(buffer[0] & 128)) continue;
        const text = Buffer.concat(this.parts).toString('utf8');
        this.parts = [];
        this.take(JSON.parse(text));
      }
    }
  }

  take(message) {
    // Who waits for an answer that came before shall see it first.
    if (message.id === undefined) return queueMicrotask(() => this.receive(message.method, message.params ?? {}));
    const waiting = this.waiting.get(message.id);
    this.waiting.delete(message.id);
    if (message.error) waiting?.reject(new Error(message.error.message));
    else waiting?.resolve(message.result);
  }

  /**
   * The program sends its next message only when the last one was acknowledged.
   * The system takes 40 ms for that, unless something goes there anyway. So the
   * head of the next message, which is always the same, goes ahead.
   */
  hurry() {
    if (this.closing || this.ahead === HEAD.length) return;
    this.socket.write(HEAD.subarray(this.ahead, ++this.ahead));
  }

  write(kind, data) {
    if (this.closing) return;
    const size = data.length;
    const short = kind === 1 && size < 65536;
    if (!short && this.ahead) this.write(1, Buffer.from('{"id":0,"method":"Runtime.getIsolateId"}'));
    const head = Buffer.alloc(short ? 4 : 10);
    HEAD.copy(head);
    if (short) {
      head.writeUInt16BE(size, 2);
    } else {
      head[0] = 128 | kind;
      head[1] = 255;
      head.writeBigUInt64BE(BigInt(size), 2);
    }
    const mask = crypto.randomBytes(4);
    const hidden = Buffer.from(data);
    for (let i = 0; i < size; i++) hidden[i] ^= mask[i & 3];
    this.socket.write(Buffer.concat([head.subarray(this.ahead), mask, hidden]));
    this.ahead = 0;
  }

  ask(method, params = {}) {
    if (this.closing || this.socket.destroyed) return Promise.reject(new Error('The program has ended'));
    const id = this.next++;
    const answer = new Promise((resolve, reject) => this.waiting.set(id, { resolve, reject }));
    // Not every answer is awaited.
    answer.catch(() => {});
    this.write(1, Buffer.from(JSON.stringify({ id, method, params })));
    return answer;
  }

  close() {
    this.write(8, Buffer.alloc(0));
    this.closing = true;
    this.socket.end();
  }
}

/** The inspector's side of a thread. Its messages travel through the program. */
class Thread {
  constructor(wire, session, receive, closed) {
    Object.assign(this, { wire, session, receive, closed, next: 1, waiting: new Map(), closing: false });
  }

  take(message) {
    Wire.prototype.take.call(this, message);
  }

  ask(method, params = {}) {
    if (this.closing) return Promise.reject(new Error('The program has ended'));
    const id = this.next++;
    const answer = new Promise((resolve, reject) => this.waiting.set(id, { resolve, reject }));
    answer.catch(() => {});
    this.wire.ask('NodeWorker.sendMessageToWorker', { sessionId: this.session, message: JSON.stringify({ id, method, params }) }).catch((error) => this.take({ id, error }));
    return answer;
  }

  close() {
    if (this.closing) return;
    this.wire.ask('NodeWorker.detach', { sessionId: this.session }).catch(() => {});
    this.gone();
  }

  gone() {
    if (this.closing) return;
    this.closing = true;
    for (const { reject } of this.waiting.values()) reject(new Error('The program has ended'));
    this.waiting.clear();
    this.closed();
  }
}

/** Tells messages of breakpoints from what the program itself says there. */
const MARK = 'anyos-breakpoint:';

const first = (text) => String(text ?? '').split('\n')[0];

/** A value in one line. */
function shown(value) {
  if (!value) return '';
  if (value.type === 'string') return JSON.stringify(value.value);
  if (value.type === 'undefined') return 'undefined';
  if (value.subtype === 'null') return 'null';
  if (value.type === 'function') {
    const text = first(value.description);
    return text.startsWith('class') ? text.replace(/\s*\{.*$/, '') : `ƒ ${/^(?:async\s+)?(?:function\s*\*?\s*)?([\w$]*)\s*\(/.exec(text)?.[1] ?? ''}()`;
  }
  if (value.type !== 'object') return String(value.unserializableValue ?? value.value ?? value.description);
  const { preview, description = 'Object' } = value;
  if (!preview || ['error', 'date', 'regexp', 'promise', 'proxy'].includes(value.subtype)) return first(description);
  const part = (p) => (!p ? '' : p.type === 'string' ? JSON.stringify(p.value) : p.type === 'function' ? 'ƒ' : p.type === 'accessor' ? '…' : p.value || p.description || p.type);
  const whole = (p) => (p.properties?.length || p.entries?.length || p.subtype ? p.description : p.type === 'string' ? JSON.stringify(p.description) : p.description);
  const list = value.subtype === 'array' || value.subtype === 'typedarray';
  const inside = preview.entries
    ? preview.entries.map((e) => (e.key ? `${whole(e.key)} => ${whole(e.value)}` : whole(e.value)))
    : preview.properties.map((p) => (list && /^\d+$/.test(p.name) ? part(p) : `${p.name}: ${part(p)}`));
  if (preview.overflow) inside.push('…');
  const name = description === 'Object' ? '' : `${description} `;
  return list ? `${name}[${inside.join(', ')}]` : `${name}{${inside.join(', ')}}`;
}

const failure = ({ exception, text }) => new Error(first(exception?.description ?? (exception && shown(exception)) ?? text));

/** One running program. The debug view calls it a thread. */
class Program {
  constructor(adapter, id, about) {
    Object.assign(this, { adapter, id, about });
    this.name = about.entry ? path.basename(about.entry) : `Node.js ${about.pid ?? ''}`.trim();
    if (about.worker) this.name = `${about.entry ? this.name : 'Worker'} (${about.worker})`;
    this.threads = new Map();
    this.scripts = new Map();
    this.set = new Map();
    this.paused = undefined;
    this.waits = false;
    this.walked = 0;
    this.step = undefined;
  }

  /** The line of a stop, for the same call of the same function. */
  line({ callFrames }) {
    const { file, url, line } = this.where(callFrames[0].location);
    return `${callFrames.length} ${callFrames[0].functionLocation?.lineNumber} ${file ?? url} ${line}`;
  }

  ask(method, params) {
    return this.wire.ask(method, params);
  }

  async open(stopAtStart) {
    const receive = (method, params) => this.event(method, params);
    const closed = () => {
      for (const thread of [...this.threads.values()]) thread.gone();
      this.adapter.left(this);
    };
    const { url, parent, session } = this.about;
    if (parent) parent.threads.set(session, (this.wire = new Thread(parent.wire, session, receive, closed)));
    else this.wire = await Wire.open(url, receive, closed);
    const quiet = ['^node:', '^internal/', 'node-attach\\.js$'];
    // The first ones need no answer to be in place before the others.
    this.ask('Runtime.enable');
    this.ask('NodeRuntime.notifyWhenWaitingForDisconnect', { enabled: true });
    this.ask('Debugger.enable');
    this.ask('Debugger.setAsyncCallStackDepth', { maxDepth: 8 });
    this.ask('Debugger.setBlackboxPatterns', { patterns: quiet });
    this.exceptions();
    if (!parent) this.ask('NodeWorker.enable', { waitForDebuggerOnStart: true });
    await Promise.all([...this.adapter.wanted.keys()].map((file) => this.place(file)));
    if (stopAtStart && this.about.entry) {
      const { breakpointId } = await this.ask('Debugger.setBreakpointByUrl', { url: pathToFileURL(this.about.entry).href, lineNumber: 0, columnNumber: 0 });
      this.entry = breakpointId;
    }
    await this.ask('Runtime.runIfWaitingForDebugger');
  }

  exceptions() {
    const { filters } = this.adapter;
    return this.ask('Debugger.setPauseOnExceptions', { state: filters.has('all') ? 'all' : filters.has('uncaught') ? 'uncaught' : 'none' });
  }

  event(method, params) {
    switch (method) {
      case 'Debugger.scriptParsed':
      case 'Debugger.scriptFailedToParse': {
        const file = params.url.startsWith('file:') ? fileURLToPath(params.url) : undefined;
        const script = { id: params.scriptId, url: params.url, file };
        if (file && params.sourceMapURL && !file.includes('/node_modules/')) script.map = SourceMap.of(file, params.sourceMapURL);
        this.scripts.set(params.scriptId, script);
        // What was translated only now may already run, but functions in it are called later.
        if (script.map) for (const wanted of this.adapter.wanted.keys()) this.map(script, wanted);
        break;
      }
      case 'Debugger.breakpointResolved': {
        const known = this.set.get(params.breakpointId);
        if (known) this.adapter.placed(known, this.where(params.location).line);
        break;
      }
      case 'Debugger.paused':
        this.stopped(params).catch((error) => this.adapter.write(`${error.message}\n`));
        break;
      case 'Debugger.resumed':
        this.paused = undefined;
        break;
      case 'NodeWorker.attachedToWorker': {
        const { workerId, url } = params.workerInfo;
        const entry = url?.startsWith('file:') ? fileURLToPath(url) : undefined;
        this.adapter.join({ parent: this, session: params.sessionId, worker: workerId, entry }).catch((error) => this.adapter.write(`${error.message}\n`));
        break;
      }
      case 'NodeWorker.receivedMessageFromWorker':
        this.threads.get(params.sessionId)?.take(JSON.parse(params.message));
        break;
      case 'NodeWorker.detachedFromWorker':
        this.threads.get(params.sessionId)?.gone();
        this.threads.delete(params.sessionId);
        break;
      case 'NodeRuntime.waitingForDisconnect':
        this.wire.close();
        break;
      case 'Runtime.consoleAPICalled':
        if (params.args[0]?.value === MARK) this.adapter.write(`${params.args[1]?.value}\n`);
        break;
      case 'Runtime.executionContextDestroyed':
        // Without this the program would wait for the debugger at its end.
        if (params.executionContextId === 1) this.wire.close();
        break;
    }
  }

  /** An exception that nobody caught has come to the end of the program. */
  async lost({ callFrameId }) {
    const { filters } = this.adapter;
    const { result } = await this.ask('Debugger.evaluateOnCallFrame', { callFrameId, expression: 'error', generatePreview: true });
    // It is known when the program already stopped where it was thrown.
    const about = result.description ?? shown(result);
    if (this.told === about || !(filters.has('all') || filters.has('uncaught'))) return void (await this.ask('Debugger.resume'));
    const answer = result.subtype === 'error'
      ? await this.ask('Runtime.getExceptionDetails', { errorObjectId: result.objectId }).catch(() => undefined)
      : undefined;
    const thrown = answer?.exceptionDetails;
    let trace = thrown?.stackTrace?.callFrames ?? [];
    const own = (call) => !(this.scripts.get(call.scriptId)?.url || 'node:').startsWith('node:');
    // Text that is no JavaScript has a place, but nothing was called there.
    if (!trace.some(own) && thrown && own(thrown)) trace = [thrown];
    this.step = undefined;
    this.pausing = false;
    this.paused = { callFrames: [], trace, outermost: trace.findLastIndex(own) };
    this.why = { reason: 'exception', text: result.subtype === 'error' ? first(about) : shown(result) };
    this.adapter.arrived(this);
  }

  async stopped(params) {
    const [top] = params.callFrames;
    if (this.scripts.get(top?.location.scriptId)?.file === FAILED) return this.lost(top);
    const hits = params.hitBreakpoints ?? [];
    const failed = params.reason === 'exception' || params.reason === 'promiseRejection';
    // Node.js stops every thread at its first line.
    const begins = this.about.parent && !this.begun && params.reason === 'Break on start';
    this.begun = true;
    if (begins && !hits.length) return void (await this.ask('Debugger.resume'));
    // V8 stops at every part of a line, the user wants to see the next one.
    if (this.step && !hits.length && !failed && this.line(params) === this.step.line && ++this.step.count < 100) {
      return void (await this.ask(this.step.method));
    }
    // Old versions also stop in Node.js itself, and an idle program mostly wakes
    // up there. The next line of the user is meant.
    const inside = params.callFrames.map((c) => (this.scripts.get(c.location.scriptId)?.url ?? '').startsWith('node:'));
    if (inside[0] && !failed && !hits.length && (this.pausing || this.step) && this.walked++ < FAR) {
      return void (await this.ask(this.pausing && !inside.includes(false) ? 'Debugger.stepInto' : 'Debugger.stepOut'));
    }
    this.walked = 0;
    this.pausing = false;
    this.paused = params;
    const atStart = this.entry && hits.includes(this.entry);
    if (atStart) {
      this.ask('Debugger.removeBreakpoint', { breakpointId: this.entry });
      this.entry = undefined;
    }
    const own = hits.some((id) => this.set.has(id));
    if (failed) this.told = params.data?.description ?? shown(params.data);
    this.why = failed
      ? { reason: 'exception', text: first(params.data?.description ?? shown(params.data)) }
      : { reason: own ? 'breakpoint' : atStart ? 'entry' : this.step ? 'step' : 'pause' };
    this.step = undefined;
    this.adapter.arrived(this);
  }

  /** Path and line as the user wrote them. */
  where({ scriptId, lineNumber, columnNumber = 0 }) {
    const script = this.scripts.get(scriptId);
    const from = script?.map?.original(lineNumber, columnNumber);
    if (from && fs.existsSync(from.path)) return { file: this.adapter.known(from.path), line: from.line, column: from.column };
    return { file: script?.file && this.adapter.known(script.file), url: script?.url, line: lineNumber, column: columnNumber };
  }

  // ── Breakpoints ──

  /** One file after the other: V8 refuses a second breakpoint at the same place. */
  place(file) {
    return (this.placing = (this.placing ?? Promise.resolve()).then(() => this.put(file)).catch(() => {}));
  }

  /** What stays the same is left alone. It would count from the beginning again. */
  async put(file) {
    const wanted = this.adapter.wanted.get(file) ?? [];
    const kept = new Set([...this.set.values()].filter((b) => wanted.includes(b)));
    for (const [id, b] of this.set) {
      if (b.file !== file || kept.has(b)) continue;
      this.set.delete(id);
      await this.ask('Debugger.removeBreakpoint', { breakpointId: id }).catch(() => {});
    }
    const real = this.adapter.real(file);
    const set = async (b, name, lineNumber, columnNumber) => {
      try {
        const { breakpointId, locations } = await this.ask('Debugger.setBreakpointByUrl', { url: pathToFileURL(name).href, lineNumber, columnNumber, condition: test(b, this.about.parent) });
        this.set.set(breakpointId, b);
        if (locations.length) this.adapter.placed(b, this.where(locations[0]).line);
      } catch (error) {
        b.problem = error.message;
      }
    };
    for (const b of wanted.filter((b) => !kept.has(b))) {
      await set(b, real, b.line, 0);
      for (const [script, map] of this.adapter.translations(real)) {
        const at = map.generated(real, b.line);
        if (at) await set(b, script, at.line, at.column);
      }
    }
    for (const script of this.scripts.values()) if (script.map) await this.map(script, file, kept);
  }

  /** Breakpoints of a source that was translated into this script. */
  async map(script, file, kept) {
    const real = this.adapter.real(file);
    for (const b of this.adapter.wanted.get(file) ?? []) {
      const at = !kept?.has(b) && script.map.generated(real, b.line);
      if (!at) continue;
      try {
        const { breakpointId } = await this.ask('Debugger.setBreakpoint', {
          location: { scriptId: script.id, lineNumber: at.line, columnNumber: at.column }, condition: test(b, this.about.parent),
        });
        this.set.set(breakpointId, b);
        this.adapter.placed(b, at.original);
      } catch {
        // Another line of the source got the same place.
      }
    }
  }
}

/**
 * What V8 checks at a breakpoint. It counts and writes messages there, too:
 * then it is never true, and steps go on undisturbed.
 */
function test({ id, condition, hits, message }, thread) {
  const parts = condition ? [`(${condition})`] : [];
  const first = Number(/\d+/.exec(hits ?? '')?.[0] ?? 0);
  if (first > 1) {
    const counts = "(globalThis[Symbol.for('anyos.breakpoints')] ??= {})";
    parts.push(`((${counts}[${id}] = (${counts}[${id}] ?? 0) + 1) >= ${first})`);
  }
  if (message) {
    const texts = message.split(/\{([^{}]+)\}/).map((part, i) =>
      i % 2 ? `(() => { try { return ${part}; } catch (e) { return '<' + e.message + '>'; } })()` : JSON.stringify(part));
    // An object is shown with its parts, text without quotes.
    const shown = `[${texts}].map((v) => typeof v === 'string' ? v : process.getBuiltinModule?.('util').inspect(v) ?? String(v)).join('')`;
    // What a thread prints reaches the output late, or never if the program ends.
    // The debugger hears of it at once.
    const direct = `((to, text) => to ? to.log('${MARK}', text) : console.log(text))(process.getBuiltinModule?.('inspector').console, ${shown})`;
    parts.push(`(${thread ? direct : `console.log(${shown})`}, false)`);
  }
  return parts.join(' && ') || undefined;
}

class NodeDebugger {
  constructor(root) {
    this.root = root;
    Object.assign(this, { programs: new Map(), wanted: new Map(), filters: new Set(['uncaught']), paths: new Map(), names: new Map() });
    Object.assign(this, { listeners: [], next: 1, numbers: 1, frames: new Map(), values: new Map(), shown: undefined });
    this.ready = new Promise((resolve) => (this.go = resolve));
  }

  // ── Debug Adapter Protocol ──

  onDidSendMessage(listener) {
    this.listeners.push(listener);
  }

  send(message) {
    for (const listener of this.listeners) listener({ seq: this.next++, ...message });
  }

  tell(event, body = {}) {
    this.send({ type: 'event', event, body });
  }

  write(output, category = 'stdout') {
    if (output) this.tell('output', { category, output });
  }

  handleMessage(message) {
    if (message.type === 'response') {
      this.asked?.(message);
      return;
    }
    const answer = (rest) => this.send({ type: 'response', request_seq: message.seq, command: message.command, ...rest });
    const run = this[`on_${message.command}`];
    if (!run) return answer({ success: false, message: `${message.command} is not supported` });
    Promise.resolve()
      .then(() => run.call(this, message.arguments ?? {}))
      .then(
        (body) => {
          answer({ success: true, body });
          if (message.command === 'initialize') this.tell('initialized');
        },
        (error) => answer({ success: false, message: error.message }),
      );
  }

  dispose() {
    this.finish('SIGKILL');
  }

  on_initialize() {
    return {
      supportsConfigurationDoneRequest: true,
      supportsConditionalBreakpoints: true,
      supportsHitConditionalBreakpoints: true,
      supportsLogPoints: true,
      supportsEvaluateForHovers: true,
      supportsSetVariable: true,
      supportsTerminateRequest: true,
      exceptionBreakpointFilters: [
        { filter: 'uncaught', label: 'Uncaught Exceptions', default: true },
        { filter: 'all', label: 'All Exceptions', default: false },
      ],
    };
  }

  on_configurationDone() {
    this.go();
  }

  on_setExceptionBreakpoints({ filters = [] }) {
    this.filters = new Set(filters);
    for (const program of this.programs.values()) program.exceptions();
  }

  /** Links lead to files whose real place the program names. */
  real(file) {
    if (!this.paths.has(file)) {
      let real = file;
      try {
        real = fs.realpathSync(file);
      } catch {
        // It is gone, then nothing stops there.
      }
      this.paths.set(file, real);
      this.names.set(real, file);
    }
    return this.paths.get(file);
  }

  /** Files of the project that were made from this one, with their maps. */
  translations(real) {
    if (/\.[cm]?js$/.test(real) || !this.root) return [];
    this.maps ??= this.find(this.root, 0, []);
    return this.maps.filter(([, map]) => map.sources.includes(real));
  }

  find(folder, depth, found) {
    let entries = [];
    try {
      entries = fs.readdirSync(folder, { withFileTypes: true });
    } catch {
      // Not readable, then its programs do not run either.
    }
    for (const entry of entries) {
      const file = path.join(folder, entry.name);
      if (entry.isDirectory()) {
        if (depth < 8 && entry.name !== 'node_modules' && !entry.name.startsWith('.')) this.find(file, depth + 1, found);
      } else if (/\.[cm]?js$/.test(entry.name) && fs.statSync(file).size < LARGE) {
        const address = /\/\/[#@] ?sourceMappingURL=(\S+)\s*$/.exec(fs.readFileSync(file, 'utf8'))?.[1];
        const map = address && SourceMap.of(file, address);
        if (map) found.push([file, map]);
      }
    }
    return found;
  }

  known(real) {
    return this.names.get(real) ?? real;
  }

  async on_setBreakpoints({ source, breakpoints = [] }) {
    this.real(source.path);
    const known = this.wanted.get(source.path) ?? [];
    const list = breakpoints.map((b) => {
      const one = { file: source.path, line: b.line - 1, condition: b.condition, hits: b.hitCondition, message: b.logMessage };
      return known.find((k) => Object.keys(one).every((key) => k[key] === one[key])) ?? { id: this.numbers++, ...one };
    });
    this.wanted.set(source.path, list);
    await Promise.all([...this.programs.values()].filter((p) => p.wire).map((p) => p.place(source.path).catch(() => {})));
    for (const b of list) b.told = true;
    return { breakpoints: list.map((b) => this.state(b)) };
  }

  state({ id, at, problem }) {
    return at === undefined ? { id, verified: false, message: problem } : { id, verified: true, line: at + 1 };
  }

  placed(breakpoint, line) {
    if (breakpoint.at === line) return;
    breakpoint.at = line;
    if (breakpoint.told) this.tell('breakpoint', { reason: 'changed', breakpoint: this.state(breakpoint) });
  }

  // ── Beginning and end ──

  async on_launch(about) {
    await this.ready;
    if (about.cwd) this.root = fs.realpathSync(about.cwd);
    const { program, args = [], runtimeExecutable = 'node', runtimeArgs = [], cwd, env = {}, noDebug, stopOnEntry } = about;
    const words = [...runtimeArgs, ...(program ? [program] : []), ...args].map(String);
    // Without the news of npm between the lines of the program.
    const all = { npm_config_update_notifier: 'false', ...env };
    if (!noDebug) {
      this.folder = fs.mkdtempSync(path.join(os.tmpdir(), 'anycode-node-'));
      this.stopAtStart = stopOnEntry;
      const before = env.NODE_OPTIONS ?? process.env.NODE_OPTIONS;
      // Not over HTTP, where every user of this computer could read the address.
      all.NODE_OPTIONS = `${before ? `${before} ` : ''}--require ${JSON.stringify(ATTACH)} --inspect-publish-uid=stderr`;
      all.ANYCODE_DEBUG = this.folder;
      this.timer = setInterval(() => this.look(), LOOK);
    }
    if (about.console && about.console !== 'internalConsole') return this.terminal(about.name, [runtimeExecutable, ...words], cwd, all);
    const child = spawn(runtimeExecutable, words, { cwd, env: { ...process.env, ...all }, stdio: ['ignore', 'pipe', 'pipe'], detached: true });
    this.child = child;
    // The program does not outlive its debugger.
    this.last = () => this.finish('SIGKILL');
    process.once('exit', this.last);
    for (const [stream, category] of [[child.stdout, 'stdout'], [child.stderr, 'stderr']]) {
      stream.setEncoding('utf8');
      stream.on('data', (text) => this.write(noDebug ? text : text.replace(CHATTER, ''), category));
    }
    const closed = new Promise((resolve) => child.once('close', resolve));
    await new Promise((resolve, reject) => {
      child.once('spawn', resolve);
      child.once('error', (error) => reject(error.code === 'ENOENT' ? new Error(`${runtimeExecutable} was not found`) : error));
    }).catch((error) => {
      this.finish();
      throw error;
    });
    child.once('exit', async (code, signal) => {
      // Its last words may still be on the way.
      await Promise.race([closed, wait(500)]);
      this.exited(code ?? 128 + (os.constants.signals[signal] ?? 0));
    });
  }

  async terminal(title, args, cwd, env) {
    const answer = await new Promise((resolve) => {
      this.asked = resolve;
      this.send({ type: 'request', command: 'runInTerminal', arguments: { kind: 'integrated', title, cwd, args, env } });
    });
    if (!answer.success) throw new Error(answer.message);
    this.shell = answer.body.processId;
    const alive = setInterval(() => {
      try {
        process.kill(this.shell, 0);
      } catch {
        clearInterval(alive);
        this.exited(undefined);
      }
    }, 200);
    this.alive = alive;
  }

  async on_attach({ port = 9229, address = '127.0.0.1' }) {
    await this.ready;
    const text = await new Promise((resolve, reject) => {
      const request = http.get({ host: address, port, path: '/json/list' }, async (answer) => {
        let all = '';
        for await (const part of answer.setEncoding('utf8')) all += part;
        resolve(all);
      });
      request.on('error', () => reject(new Error(`No program waits for a debugger on port ${port}`)));
    });
    const [target] = JSON.parse(text);
    if (!target) throw new Error(`No program waits for a debugger on port ${port}`);
    // Behind a forwarded port the program does not know its address.
    const { pathname } = new URL(target.webSocketDebuggerUrl);
    const entry = target.url?.startsWith('file:') ? fileURLToPath(target.url) : undefined;
    this.attached = true;
    await this.join({ url: `ws://${address}:${port}${pathname}`, entry });
  }

  /** Programs that started since the last look. */
  look() {
    let names;
    try {
      names = fs.readdirSync(this.folder);
    } catch {
      return;
    }
    for (const name of names) {
      if (!name.endsWith('.json')) continue;
      const file = path.join(this.folder, name);
      const about = JSON.parse(fs.readFileSync(file, 'utf8'));
      fs.unlinkSync(file);
      this.join(about).catch((error) => this.write(`${error.message}\n`));
    }
  }

  async join(about) {
    const program = new Program(this, this.numbers++, about);
    const stop = this.stopAtStart && !about.parent;
    if (stop) this.stopAtStart = false;
    this.programs.set(program.id, program);
    this.tell('thread', { reason: 'started', threadId: program.id });
    try {
      await program.open(stop);
    } catch (error) {
      // Very short programs may be through already.
      if (this.programs.delete(program.id)) throw error;
    }
  }

  left(program) {
    if (!this.programs.delete(program.id)) return;
    this.tell('thread', { reason: 'exited', threadId: program.id });
    if (this.shown === program) this.shown = undefined;
    this.later();
    if (this.attached && !program.about.parent) this.exited(undefined);
  }

  exited(exitCode) {
    if (this.over) return;
    this.over = true;
    process.off('exit', this.last ?? (() => {}));
    this.tidy();
    if (exitCode !== undefined) this.tell('exited', { exitCode });
    this.tell('terminated');
    this.ended?.();
  }

  tidy() {
    clearInterval(this.timer);
    clearInterval(this.alive);
    if (this.folder) fs.rmSync(this.folder, { recursive: true, force: true });
    for (const program of this.programs.values()) program.wire?.close();
  }

  /** Ends the program with all it has started. */
  finish(signal) {
    if (this.over && !this.child) return;
    this.tidy();
    const id = this.child?.pid ?? this.shell;
    if (!id || this.attached) return;
    for (const target of [-id, id]) {
      try {
        return process.kill(target, signal);
      } catch {
        // It has ended, or leads no group.
      }
    }
  }

  async on_terminate() {
    if (this.over) return;
    const over = new Promise((resolve) => (this.ended = resolve));
    this.finish('SIGTERM');
    await Promise.race([over, wait(800)]);
  }

  on_disconnect({ terminateDebuggee = !this.attached }) {
    if (terminateDebuggee) this.finish('SIGKILL');
    else this.tidy();
  }

  // ── Running ──

  /** The view shows one stopped program at a time. The others wait for it. */
  arrived(program) {
    program.waits = true;
    if (this.shown) return;
    this.shown = program;
    program.waits = false;
    this.frames.clear();
    this.values.clear();
    this.tell('stopped', { ...program.why, threadId: program.id, allThreadsStopped: false });
  }

  /** The program that started last, its threads aside. */
  newest() {
    return [...this.programs.values()].findLast((p) => !p.about.parent);
  }

  later() {
    // A step mostly ends at once, and its program should stay in view.
    clearTimeout(this.soon);
    this.soon = setTimeout(() => {
      const next = [...this.programs.values()].find((p) => p.waits && p.paused);
      if (next && !this.shown) this.arrived(next);
    }, 250);
  }

  async move(threadId, method, steps) {
    const program = this.programs.get(threadId) ?? this.shown;
    if (!program?.paused) throw new Error('Pause the program first');
    program.step = steps ? { method, line: program.line(program.paused), count: 0 } : undefined;
    program.waits = false;
    if (this.shown === program) this.shown = undefined;
    await program.ask(method);
    this.later();
  }

  async on_continue({ threadId }) {
    await this.move(threadId, 'Debugger.resume', false);
    return { allThreadsContinued: false };
  }

  on_next({ threadId }) {
    return this.move(threadId, 'Debugger.stepOver', true);
  }

  on_stepIn({ threadId }) {
    return this.move(threadId, 'Debugger.stepInto', true);
  }

  on_stepOut({ threadId }) {
    return this.move(threadId, 'Debugger.stepOut', true);
  }

  async on_pause({ threadId }) {
    const program = this.programs.get(threadId) ?? this.newest();
    if (!program) throw new Error('No Node.js program is running yet');
    program.pausing = true;
    await program.ask('Debugger.pause');
  }

  // ── What is shown ──

  on_threads() {
    // Only programs that stand still have something to show.
    const all = [...this.programs.values()];
    const still = all.filter((p) => p.paused);
    return { threads: (still.length ? still : all).map(({ id, name }) => ({ id, name })) };
  }

  on_stackTrace({ threadId }) {
    const program = this.programs.get(threadId);
    if (!program?.paused) return { stackFrames: [], totalFrames: 0 };
    const place = (location) => {
      const { file, url, line, column } = program.where(location);
      const own = !(url ?? '').startsWith('node:');
      return { own, line: line + 1, column: column + 1, source: file ? { name: path.basename(file), path: file } : { name: url ?? '' } };
    };
    const list = [];
    const add = (name, location, call) => {
      const { own, ...rest } = place(location);
      if (rest.source.path === ATTACH) return;
      const id = this.numbers++;
      this.frames.set(id, { program, call });
      const outside = !own || rest.source.path?.includes('/node_modules/');
      list.push({ id, name: name || '(anonymous)', ...rest, own, ...(outside ? { presentationHint: 'subtle' } : {}) });
    };
    for (const call of program.paused.callFrames) {
      // The text of a file outside of its functions.
      const { lineNumber, columnNumber } = call.functionLocation ?? {};
      const outermost = lineNumber === 0 && columnNumber === 0;
      add(call.functionName || (outermost ? '(module)' : ''), call.location, call);
    }
    const { trace = [], outermost } = program.paused;
    trace.forEach((call, i) => add(call.functionName || (i === outermost ? '(module)' : ''), call));
    for (let above = program.paused.asyncStackTrace; above; above = above.parent) {
      // A thread is told about calls in texts that only the other one has.
      const known = above.callFrames.filter((call) => program.scripts.has(call.scriptId));
      for (const call of known) add(`async ${call.functionName || '(anonymous)'}`, call);
    }
    // How Node.js itself came here helps nobody.
    const useful = list.filter((f) => f.own);
    const stackFrames = (useful.length ? useful : list).map(({ own, ...frame }) => frame);
    return { stackFrames, totalFrames: stackFrames.length };
  }

  reference(entry) {
    const id = this.numbers++;
    this.values.set(id, entry);
    return id;
  }

  on_scopes({ frameId }) {
    const { program, call } = this.frames.get(frameId) ?? {};
    if (!call) return { scopes: [] };
    const chain = [...call.scopeChain];
    const inner = [];
    while (chain.length && INNER.has(chain[0].type)) {
      inner.push(chain.shift());
      if (inner.at(-1).type === 'local') break;
    }
    // Outside of functions the names of the file are the nearest ones.
    if (!inner.some((s) => s.type === 'local') && chain[0]?.type === 'module') inner.push(chain.shift());
    const make = (name, list, more) => ({ name, expensive: false, variablesReference: this.reference({ program, call, list, ...more }) });
    const names = { closure: 'Closure', module: 'Module', script: 'Script', eval: 'Eval', block: 'Block' };
    return {
      scopes: [
        make('Locals', inner, { own: true }),
        ...chain.map((s) => ({ ...make(s.name && s.type === 'closure' ? `Closure (${s.name})` : names[s.type] ?? 'Global', [s]), expensive: s.type === 'global' })),
      ],
    };
  }

  /** How a value is shown, and how the program names it. */
  variable(program, name, value, evaluateName, more) {
    const parts = value.objectId && value.type !== 'symbol' && (value.type === 'object' || /^class/.test(value.description ?? ''));
    return {
      name,
      value: shown(value),
      type: value.className ?? value.type,
      evaluateName,
      variablesReference: parts ? this.reference({ program, value, evaluateName }) : 0,
      ...more,
    };
  }

  async properties(program, objectId) {
    const answer = await program.ask('Runtime.getProperties', { objectId, ownProperties: true, generatePreview: true });
    if (answer.exceptionDetails) throw failure(answer.exceptionDetails);
    return answer;
  }

  async on_variables({ variablesReference }) {
    const entry = this.values.get(variablesReference);
    if (!entry) return { variables: [] };
    return { variables: entry.list ? await this.names_of(entry) : await this.parts_of(entry) };
  }

  /** Variables of scopes. An inner name hides the same one further out. */
  async names_of({ program, call, list, own }) {
    const found = new Map();
    for (const scope of list) {
      const { result } = await this.properties(program, scope.object.objectId);
      // What Node.js gives to every file is no variable of the user.
      const file = MODULE.every((n) => result.some((p) => p.name === n));
      for (const p of result) {
        if (found.has(p.name) || (file && MODULE.includes(p.name)) || !(p.value || p.get)) continue;
        found.set(p.name, this.variable(program, p.name, p.value ?? { type: 'accessor', description: '(getter)' }, p.name));
      }
      if (file) own = false;
    }
    const variables = [...found.values()];
    const { this: self, returnValue } = call;
    if (own && self?.objectId && !['global', 'Object'].includes(self.className)) variables.push(this.variable(program, 'this', self, 'this'));
    if (own && returnValue && returnValue.type !== 'undefined') variables.push(this.variable(program, 'return', returnValue));
    return variables;
  }

  async parts_of(entry) {
    const { program, value, evaluateName } = entry;
    let { objectId } = value;
    const size = /\((\d+)\)$/.exec(value.description ?? '')?.[1];
    if (Number(size) > MANY && ['array', 'typedarray'].includes(value.subtype)) {
      const { result } = await program.ask('Runtime.callFunctionOn', { objectId, functionDeclaration: `function() { return this.slice(0, ${MANY}); }` });
      ({ objectId } = result);
    }
    const { result, internalProperties = [], privateProperties = [] } = await this.properties(program, objectId);
    const inside = (name) => {
      if (!evaluateName) return undefined;
      if (/^\d+$/.test(name)) return `${evaluateName}[${name}]`;
      return /^[A-Za-z_$][\w$]*$/.test(name) ? `${evaluateName}.${name}` : `${evaluateName}[${JSON.stringify(name)}]`;
    };
    const list = [];
    for (const p of [...result, ...privateProperties]) {
      if (!p.value && !p.get) continue;
      list.push(this.variable(program, p.name, p.value ?? { type: 'accessor', description: '(getter)' }, p.symbol || p.name.startsWith('#') ? undefined : inside(p.name)));
    }
    // Contents of maps and sets, the value of a promise.
    for (const p of internalProperties) {
      if (!p.value || !['[[Entries]]', '[[PromiseState]]', '[[PromiseResult]]'].includes(p.name)) continue;
      list.push(this.variable(program, p.name.slice(2, -2), p.value));
    }
    return list;
  }

  async evaluate(program, call, expression, { hover } = {}) {
    const more = { expression, objectGroup: 'anycode', includeCommandLineAPI: true, generatePreview: true, throwOnSideEffect: !!hover };
    const answer = call
      ? await program.ask('Debugger.evaluateOnCallFrame', { callFrameId: call.callFrameId, ...more })
      : await program.ask('Runtime.evaluate', { ...more, replMode: true });
    if (answer.exceptionDetails) throw failure(answer.exceptionDetails);
    return answer.result;
  }

  async on_evaluate({ expression, frameId, context }) {
    const frame = this.frames.get(frameId);
    const program = frame?.program ?? this.shown ?? this.newest();
    if (!program) throw new Error('No Node.js program is running yet');
    const value = await this.evaluate(program, frame?.call, expression, { hover: context === 'hover' });
    const { value: result, type, variablesReference } = this.variable(program, '', value, expression);
    return { result, type, variablesReference };
  }

  async on_setVariable({ variablesReference, name, value }) {
    const { program, value: container, list } = this.values.get(variablesReference) ?? {};
    const call = program?.paused?.callFrames && (list ? this.values.get(variablesReference).call : program.paused.callFrames[0]);
    if (!call) throw new Error('This value can no longer be changed');
    let now;
    if (list) {
      now = await this.evaluate(program, call, `${name} = (${value})`);
    } else {
      const wanted = await this.evaluate(program, call, `(${value})`);
      const argument = wanted.objectId ? { objectId: wanted.objectId } : wanted.unserializableValue ? { unserializableValue: wanted.unserializableValue } : { value: wanted.value };
      const answer = await program.ask('Runtime.callFunctionOn', {
        objectId: container.objectId, functionDeclaration: 'function(k, v) { "use strict"; this[k] = v; return this[k]; }', arguments: [{ value: name }, argument], generatePreview: true,
      });
      if (answer.exceptionDetails) throw failure(answer.exceptionDetails);
      now = answer.result;
    }
    const { value: text, type, variablesReference: reference } = this.variable(program, name, now);
    return { value: text, type, variablesReference: reference };
  }
}

module.exports = { NodeDebugger };
