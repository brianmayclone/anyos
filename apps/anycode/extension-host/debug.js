// Debuggers of extensions. They speak the Debug Adapter Protocol. anyOS Studio only
// gets what its debug view shows, and says what the user wants to do.
'use strict';
const { spawn } = require('node:child_process');
const crypto = require('node:crypto');
const fs = require('node:fs');
const net = require('node:net');
const path = require('node:path');
const t = require('./types.js');
const { parse } = require('./settings.js');
const { NodeDebugger } = require('./node-debug.js');
const { written } = require('./csharp-names.js');
const { SYSTEM, interpreter } = require('./python.js');
const { JAVA, tidy, startTests } = require('./java.js');

// Comes with anyOS Studio. An extension for the same programs goes first.
const NODE = {
  type: 'anycode-node',
  label: 'Node.js',
  languages: ['javascript'],
  configurationAttributes: { launch: { properties: { program: {} } } },
};
// The free debugger that anyOS Studio installs with the .NET SDK.
const DOTNET = {
  type: 'anycode-dotnet',
  label: '.NET',
  languages: [],
  program: '/opt/dotnet/debugger/netcoredbg',
  args: ['--interpreter=vscode'],
  // It names no usual choice itself.
  exceptions: ['user-unhandled'],
  stopAtStart: 'stopAtEntry',
};
// Also free. It starts the program with the Python of the project.
const PYTHON = {
  type: 'anycode-python',
  label: 'Python',
  languages: ['python'],
  program: SYSTEM,
  args: ['-m', 'debugpy.adapter'],
  // Names between underscores and those of functions hide what matters.
  usual: { console: 'internalConsole', justMyCode: true, subProcess: false, variablePresentation: { special: 'hide', function: 'hide', class: 'hide', protected: 'inline' } },
  configurationAttributes: { launch: { properties: { program: {} } } },
};
const BUILTIN = new Map([[NODE.type, NODE], ['node', NODE], ['pwa-node', NODE], [DOTNET.type, DOTNET], ['coreclr', DOTNET],
  [PYTHON.type, PYTHON], ['python', PYTHON], ['debugpy', PYTHON], [JAVA.type, JAVA]]);

const MAX_FRAMES = 100;
const MAX_CHILDREN = 200;
// Adapters that listen on a port need a moment until they do.
const PATIENCE = 10000;

const wait = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
const none = () => new t.CancellationTokenSource().token;
const watchPath = (expression) => `watch ${expression}`;

/** Messages to and from one adapter. */
class Wire {
  constructor(input, output, receive) {
    this.output = output;
    this.receive = receive;
    this.buffer = Buffer.alloc(0);
    input.on('data', (data) => this.feed(data));
    output.on('error', () => {});
  }
  feed(data) {
    this.buffer = Buffer.concat([this.buffer, data]);
    for (;;) {
      const end = this.buffer.indexOf('\r\n\r\n');
      if (end < 0) return;
      const length = /content-length:\s*(\d+)/i.exec(this.buffer.toString('latin1', 0, end));
      const stop = end + 4 + Number(length?.[1] ?? 0);
      if (this.buffer.length < stop) return;
      const text = this.buffer.toString('utf8', end + 4, stop);
      this.buffer = this.buffer.subarray(stop);
      try {
        this.receive(JSON.parse(text));
      } catch (error) {
        console.error(error);
      }
    }
  }
  send(message) {
    const body = Buffer.from(JSON.stringify(message), 'utf8');
    this.output.write(Buffer.concat([Buffer.from(`Content-Length: ${body.length}\r\n\r\n`), body]));
  }
}

class Session {
  constructor(debug, configuration, parent) {
    this.debug = debug;
    this.host = debug.host;
    this.configuration = configuration;
    this.parent = parent;
    this.children = [];
    this.seq = 1;
    this.waiting = new Map();
    this.trackers = [];
    this.state = 'starting';
    this.can = {};
    this.stops = 0;
    this.placed = new Map();
    // Variables whose change stops the program.
    this.changes = [];
    this.terminals = [];
    this.stopped = new Set();
    // Breakpoints that have counted far enough, for a debugger that stops there only once.
    this.counted = new Set();
    const session = this;
    this.api = {
      id: crypto.randomUUID(),
      type: configuration.type,
      name: configuration.name,
      parentSession: parent?.api,
      workspaceFolder: this.host.folders[0],
      configuration,
      customRequest: (command, args) => session.request(command, args),
      getDebugProtocolBreakpoint: async () => undefined,
    };
  }

  // ── Connection ──

  async open() {
    const { type } = this.configuration;
    for (const factory of this.debug.of(this.debug.trackers, type)) {
      const tracker = await factory.createDebugAdapterTracker(this.api);
      if (tracker) this.trackers.push(tracker);
    }
    const own = this.executable();
    const factory = this.debug.of(this.debug.factories, type)[0];
    const adapter = (await factory?.createDebugAdapterDescriptor(this.api, own)) ?? own ?? this.builtin();
    if (!adapter) throw new Error(`No debugger for "${type}" was found`);
    this.tell('onWillStartSession');
    if (adapter instanceof t.DebugAdapterInlineImplementation) {
      const { implementation } = adapter;
      implementation.onDidSendMessage((message) => this.receive(message));
      this.send = (message) => implementation.handleMessage(message);
      this.shut = () => implementation.dispose?.();
    } else if (adapter instanceof t.DebugAdapterExecutable) {
      const { env, cwd } = adapter.options ?? {};
      const child = spawn(adapter.command, adapter.args ?? [], {
        cwd: cwd ?? this.host.root,
        env: { ...process.env, ...env },
        stdio: 'pipe',
      });
      let said = '';
      child.stderr.on('data', (data) => {
        said = (said + data).slice(-2000);
        this.host.log(String(data).trimEnd());
      });
      child.on('error', (error) => this.gone(error.message));
      // After the last output.
      child.on('close', (code) => {
        this.tell('onExit', code ?? undefined, undefined);
        // One that cannot even start says why.
        this.gone(code && this.state === 'starting' ? said.trim() || `The debugger ended with code ${code}` : undefined);
      });
      const wire = new Wire(child.stdout, child.stdin, (message) => this.receive(message));
      this.send = (message) => wire.send(message);
      this.shut = () => child.kill();
    } else {
      const socket = await this.connect(adapter);
      const wire = new Wire(socket, socket, (message) => this.receive(message));
      socket.on('close', () => this.gone());
      this.send = (message) => wire.send(message);
      this.shut = () => socket.destroy();
    }
  }

  async connect({ port, host, path: file }) {
    const end = Date.now() + PATIENCE;
    for (;;) {
      try {
        return await new Promise((resolve, reject) => {
          const socket = file ? net.connect(file) : net.connect(port, host ?? '127.0.0.1');
          socket.once('connect', () => resolve(socket));
          socket.once('error', reject);
        });
      } catch (error) {
        if (Date.now() > end || this.state === 'ended') throw error;
        await wait(100);
      }
    }
  }

  builtin() {
    const { about } = this;
    if (about === NODE) return new t.DebugAdapterInlineImplementation(new NodeDebugger(this.host.root));
    if (about === JAVA) return new t.DebugAdapterServer(this.configuration.server);
    return (about === DOTNET || about === PYTHON) && new t.DebugAdapterExecutable(about.program, about.args);
  }

  get about() {
    return this.debug.debugger(this.configuration.type)?.about ?? {};
  }

  /** The adapter that the extension names in its description. */
  executable() {
    const found = this.debug.debugger(this.configuration.type);
    if (!found?.extension) return undefined;
    const { extension, about } = found;
    const { program, runtime, args = [], runtimeArgs = [] } = { ...about, ...about.linux };
    if (!program && !runtime) return undefined;
    const inside = (name) => (name.startsWith('.') || !path.isAbsolute(name) ? path.join(extension.folder, name) : name);
    const words = [...(runtime && program ? [...runtimeArgs, inside(program)] : []), ...args];
    const command = !runtime ? inside(program) : runtime === 'node' ? process.execPath : runtime.startsWith('.') ? inside(runtime) : runtime;
    return new t.DebugAdapterExecutable(command, words);
  }

  tell(event, ...args) {
    for (const tracker of this.trackers) {
      try {
        tracker[event]?.(...args);
      } catch (error) {
        console.error(error);
      }
    }
  }

  request(command, args) {
    if (!this.send || this.state === 'ended') return Promise.reject(new Error('The debugger has ended'));
    const message = { seq: this.seq++, type: 'request', command, arguments: args };
    const answer = new Promise((resolve, reject) => this.waiting.set(message.seq, { resolve, reject }));
    this.tell('onWillReceiveMessage', message);
    this.send(message);
    return answer;
  }

  receive(message) {
    this.tell('onDidSendMessage', message);
    if (message.type === 'response') {
      const waiting = this.waiting.get(message.request_seq);
      this.waiting.delete(message.request_seq);
      if (!waiting) return;
      if (message.success) return waiting.resolve(message.body ?? {});
      const { format, variables = {} } = message.body?.error ?? {};
      const text = format?.replace(/\{(\w+)\}/g, (all, key) => variables[key] ?? all);
      waiting.reject(new Error(text || message.message || `${message.command} failed`));
    } else if (message.type === 'event') {
      Promise.resolve(this.event(message.event, message.body ?? {})).catch((error) => this.host.log(error.stack));
    } else if (message.type === 'request') {
      const answer = (rest) => {
        const reply = { seq: this.seq++, type: 'response', request_seq: message.seq, command: message.command, ...rest };
        this.tell('onWillReceiveMessage', reply);
        this.send(reply);
      };
      this.asked(message.command, message.arguments ?? {}).then(
        (body) => answer({ success: true, body }),
        (error) => answer({ success: false, message: error.message }),
      );
    }
  }

  async asked(command, args) {
    if (command === 'startDebugging') {
      const { request, configuration } = args;
      this.debug.launch({ ...configuration, request: request ?? configuration.request }, this).catch((error) => this.debug.write(`${error.message}\n`));
      return {};
    }
    if (command !== 'runInTerminal') throw new Error(`${command} is not supported`);
    const [program, ...rest] = args.args;
    const terminal = this.host.terminals.create(undefined, {
      name: args.title || this.configuration.name, shellPath: program, shellArgs: rest, cwd: args.cwd, env: args.env, stays: true,
    });
    this.terminals.push(terminal);
    terminal.show(true);
    const processId = await terminal.processId;
    if (!processId) throw new Error(`${program} did not start`);
    return { processId };
  }

  // ── Beginning and end ──

  async begin(stopAtStart) {
    await this.open();
    const { type, request } = this.configuration;
    this.asked = this.request('initialize', {
      clientID: 'anycode',
      clientName: 'anyOS Studio',
      adapterID: type,
      locale: this.host.locale,
      pathFormat: 'path',
      linesStartAt1: true,
      columnsStartAt1: true,
      supportsVariableType: true,
      supportsRunInTerminalRequest: true,
      supportsStartDebuggingRequest: true,
      supportsANSIStyling: false,
    }).then((can) => (this.can = can ?? {}));
    await this.asked;
    const own = this.about === PYTHON && this.host.root ? { python: [interpreter(this.host.root)], cwd: this.host.root } : {};
    if (this.configuration.tests) {
      const { port, child } = await startTests(this.configuration.tests, this.configuration.cwd, (text) => this.debug.write(text));
      const { shut } = this;
      this.shut = () => {
        child.kill();
        shut();
      };
      if (this.state === 'ended') return this.shut();
      Object.assign(own, { hostName: '127.0.0.1', port });
    }
    const configuration = { ...this.about.usual, ...own, ...this.configuration, ...(this.debug.plain ? { noDebug: true } : {}) };
    if (stopAtStart && request === 'launch') configuration[this.about.stopAtStart ?? 'stopOnEntry'] ??= true;
    // The answer may only come after the breakpoints are set.
    await this.request(request === 'attach' ? 'attach' : 'launch', configuration);
    if (this.state === 'starting') this.set('running');
  }

  async event(name, body) {
    switch (name) {
      case 'initialized':
        // It may come together with the answer about what the debugger can do.
        await this.asked;
        await this.breakpoints();
        await this.functions();
        await this.exceptions();
        if (this.can.supportsConfigurationDoneRequest) await this.request('configurationDone', {});
        break;
      case 'capabilities':
        Object.assign(this.can, body.capabilities);
        break;
      case 'stopped':
        this.stops++;
        if (body.allThreadsStopped || body.threadId === undefined) this.stopped.add('all');
        if (body.threadId !== undefined) this.stopped.add(body.threadId);
        this.thread = body.threadId ?? this.thread;
        this.reason = body;
        this.state = 'stopped';
        await this.debug.arrive(this);
        break;
      case 'continued':
        this.went();
        break;
      case 'thread':
        if (body.reason === 'exited' && body.threadId === this.thread && this.state === 'stopped') this.went();
        break;
      case 'output':
        if (body.category !== 'telemetry' && body.output) this.debug.write(body.output);
        break;
      case 'breakpoint':
        for (const list of this.placed.values()) {
          const known = list.find((p) => p.id !== undefined && p.id === body.breakpoint.id);
          if (known) Object.assign(known, body.breakpoint);
        }
        for (const known of this.named ?? []) {
          if (known.id !== undefined && known.id === body.breakpoint.id) known.good = body.breakpoint.verified === true;
        }
        this.debug.show();
        break;
      case 'exited':
        this.code = body.exitCode;
        break;
      case 'terminated':
        // The adapter still runs, it wants to be told to go.
        await Promise.race([this.request('disconnect', { restart: false }).catch(() => {}), wait(1500)]);
        this.gone();
        break;
      default:
        this.debug.events.custom.fire({ session: this.api, event: name, body });
    }
  }

  went() {
    this.stops++;
    this.stopped.clear();
    this.reason = undefined;
    if (this.state !== 'ended') this.set('running');
  }

  set(state) {
    this.state = state;
    this.debug.show();
  }

  async stop() {
    if (this.state === 'ended') return;
    for (const child of this.children) await child.stop();
    const attached = this.configuration.request === 'attach' && !this.configuration.tests;
    const leave = () => this.request('disconnect', { restart: false, terminateDebuggee: !attached }).catch(() => {});
    if (!attached && this.can.supportsTerminateRequest) {
      await Promise.race([this.request('terminate', { restart: false }).catch(() => {}), wait(1000)]);
    }
    if (this.state !== 'ended') await Promise.race([leave(), wait(1500)]);
    this.gone();
  }

  gone(error) {
    if (this.state === 'ended') return;
    this.state = 'ended';
    for (const { reject } of this.waiting.values()) reject(new Error(error ?? 'The debugger has ended'));
    this.waiting.clear();
    this.tell('onWillStopSession');
    // Mostly they end by themselves right after the debugger.
    if (this.configuration.request !== 'attach') {
      setTimeout(() => this.terminals.forEach((terminal) => terminal.stop()), 2000);
    }
    try {
      this.shut?.();
    } catch (problem) {
      console.error(problem);
    }
    this.debug.ended(this, error);
  }

  // ── Breakpoints ──

  /** The debugger for Java forgets a breakpoint that has counted to its number. */
  once() {
    return this.about.type === 'anycode-java';
  }

  /** From now on the program stops here each time. */
  async stopAlways(file, line) {
    const b = this.once() && this.debug.wanted.find((w) => w.path === file && w.line === line && w.hits > 1);
    if (!b || this.counted.has(b)) return;
    this.counted.add(b);
    this.left = b;
    await this.breakpoints(new Set([file]));
    this.left = undefined;
    await this.breakpoints(new Set([file]));
  }

  /** Whether the debugger lacks something for this breakpoint. */
  missing(b) {
    if (this.once() && b.hits > 1 && b.message) return true;
    return (b.hits > 1 && !this.can.supportsHitConditionalBreakpoints) || (b.message && !this.can.supportsLogPoints);
  }

  async breakpoints(only) {
    const files = new Map([...this.placed.keys()].map((file) => [file, []]));
    for (const b of this.debug.wanted) {
      if (!files.has(b.path)) files.set(b.path, []);
      if (b.enabled) files.get(b.path).push(b);
    }
    await Promise.all(
      [...files].filter(([file]) => !only || only.has(file)).map(async ([file, list]) => {
        const source = { name: path.basename(file), path: file };
        // Without this check the program would stop each time.
        const able = list.filter((b) => !this.missing(b) && b !== this.left);
        const breakpoints = able.map((b) => ({
          line: b.line + 1,
          ...(b.condition ? { condition: b.condition } : {}),
          ...(b.hits > 1 && !this.counted.has(b) ? { hitCondition: this.once() ? `${b.hits}` : `>= ${b.hits}` } : {}),
          ...(b.message ? { logMessage: b.message } : {}),
        }));
        const unable = list.filter((b) => this.missing(b)).map((wanted) => ({ wanted, verified: false, message: 'The debugger cannot do this' }));
        try {
          const answer = await this.request('setBreakpoints', { source, breakpoints, lines: breakpoints.map((b) => b.line), sourceModified: false });
          this.placed.set(file, [...(answer.breakpoints ?? []).map((p, i) => ({ ...p, wanted: able[i] })), ...unable]);
        } catch (error) {
          this.placed.set(file, list.map((wanted) => ({ wanted, verified: false, message: error.message })));
        }
      }),
    );
    this.debug.show();
  }

  async functions() {
    const list = this.debug.functions;
    if (!this.can.supportsFunctionBreakpoints || (!list.length && !this.named?.length)) return;
    const breakpoints = list.map((b) => ({
      name: b.name,
      ...(b.condition ? { condition: b.condition } : {}),
      ...(b.hits > 1 ? { hitCondition: this.once() ? `${b.hits}` : `>= ${b.hits}` } : {}),
    }));
    const answer = await this.request('setFunctionBreakpoints', { breakpoints }).catch(() => ({}));
    this.named = list.map((b, i) => ({ name: b.name, id: answer.breakpoints?.[i]?.id, good: answer.breakpoints?.[i]?.verified === true }));
    this.debug.show();
  }

  async exceptions() {
    const filters = (this.can.exceptionBreakpointFilters ?? [])
      .filter((f) => this.debug.everyException || f.default || this.about.exceptions?.includes(f.filter))
      .map((f) => f.filter);
    if (this.can.exceptionBreakpointFilters?.length) await this.request('setExceptionBreakpoints', { filters }).catch(() => {});
  }

  /** Sends all of them, the protocol has no other way. False if the new one is refused. */
  async watchChanges(list) {
    const { breakpoints = [] } = await this.request('setDataBreakpoints', {
      breakpoints: list.map(({ dataId, accessType }) => ({ dataId, accessType })),
    });
    list.forEach((c, i) => (c.real = breakpoints[i]?.id));
    if (breakpoints.at(-1)?.verified === false && list.length > this.changes.length) {
      await this.watchChanges(this.changes);
      return false;
    }
    this.changes = list;
    return true;
  }

  /** The variable that this stop is about, if the debugger lets us know. */
  touched() {
    if (this.reason?.reason !== 'data breakpoint') return undefined;
    const hit = this.reason.hitBreakpointIds ?? [];
    return (this.changes.find((c) => hit.includes(c.real)) ?? (this.changes.length === 1 ? this.changes[0] : undefined))?.name;
  }
}

/** All sessions of the project and what is shown of them. */
class Debug {
  constructor(host) {
    this.host = host;
    this.sessions = [];
    this.wanted = [];
    this.functions = [];
    this.watched = [];
    this.opened = new Set();
    this.factories = [];
    this.trackers = [];
    this.providers = [];
    this.before = new Map();
    this.view = this.empty();
    this.events = Object.fromEntries(['started', 'ended', 'active', 'custom', 'breakpoints'].map((n) => [n, new t.EventEmitter()]));
    const { connection } = host;
    connection.notifications.set('anycode/debugStart', (params) => this.start(params));
    connection.notifications.set('anycode/debugDo', (params) => this.act(params));
    connection.notifications.set('anycode/debugBreakpoints', async ({ breakpoints, functions }) => {
      await this.setBreakpoints(breakpoints);
      await this.setFunctions(functions);
    });
  }

  empty() {
    return { threads: [], frames: [], frame: 0, locals: [], watches: [] };
  }

  of(list, type) {
    return list.filter((e) => e.type === type || e.type === '*').map((e) => e.what);
  }

  register(list, type, what) {
    const entry = { type, what };
    list.push(entry);
    return new t.Disposable(() => list.splice(list.indexOf(entry) >>> 0, 1));
  }

  debugger(type) {
    for (const extension of this.host.extensions) {
      const about = (extension.manifest.contributes?.debuggers ?? []).find((d) => d.type === type);
      if (about) return { extension, about };
    }
    return BUILTIN.has(type) ? { about: BUILTIN.get(type) } : undefined;
  }

  /** Messages name the start they belong to, so that none reaches a later one. */
  tell(what, params) {
    this.host.connection.notify(`anycode/debug${what}`, { run: this.run, ...params });
  }

  write(text) {
    // The console shows no colours.
    this.tell('Output', { text: text.replace(/\x1b\[[\d;?]*[A-Za-z]/g, '') });
  }

  get root() {
    return this.sessions.find((s) => !s.parent);
  }

  // ── What can be started ──

  saved() {
    // What a project brings may name any program.
    if (!this.host.trusted || !this.host.root) return [];
    try {
      const all = parse(fs.readFileSync(path.join(this.host.root, '.vscode/launch.json'), 'utf8'));
      const known = (all.configurations ?? []).filter((c) => c?.type && c.name && this.debugger(c.type));
      this.inputs = all.inputs ?? [];
      return known;
    } catch (error) {
      if (error.code !== 'ENOENT') this.host.log(`launch.json: ${error.message}`);
      return [];
    }
  }

  /** Debuggers for the language of the open file. */
  fitting() {
    const language = this.host.editor?.document.languageId;
    const found = [];
    for (const { manifest } of this.host.extensions) {
      for (const d of manifest.contributes?.debuggers ?? []) {
        if (language && d.languages?.includes(language) && !/deprecated/i.test(d.deprecated ?? '')) found.push(d);
      }
    }
    found.push(...[NODE, PYTHON].filter((d) => d.languages.includes(language)));
    return found;
  }

  choices() {
    const list = this.saved().map((c) => ({ name: c.name, saved: true }));
    const [first] = this.fitting();
    const file = this.host.editor?.document;
    if (first && file?.uri.scheme === 'file') list.push({ name: path.basename(file.fileName), detail: first.label ?? first.type });
    return list;
  }

  /** Tells anyOS Studio when something else can be started. */
  tellChoices() {
    const choices = this.choices();
    const text = JSON.stringify(choices);
    if (text === this.offered) return;
    this.offered = text;
    this.host.connection.notify('anycode/debugChoices', { choices });
  }

  async start({ run, name, configuration, breakpoints, functions, watches, stopAtStart, plain, everyException }) {
    this.everyException = everyException === true;
    // The last one may still be ending.
    await this.root?.stop();
    this.run = run;
    this.plain = plain;
    this.wanted = breakpoints ?? [];
    this.functions = functions ?? [];
    this.watched = watches ?? [];
    let error;
    try {
      if (await (configuration ? this.launch(configuration, undefined, stopAtStart) : this.begin(name, stopAtStart))) return;
    } catch (problem) {
      error = problem.message;
    }
    if (!this.root && this.run === run) this.tell('Ended', { error });
  }

  begin(name, stopAtStart) {
    const saved = this.saved();
    const chosen = saved.find((c) => c.name === name);
    if (chosen) return this.launch({ ...chosen }, undefined, stopAtStart);
    const [about] = this.fitting();
    if (!about) throw new Error('No debugger fits the open file');
    // Without this, some ask at every start what is meant.
    const direct = about.configurationAttributes?.launch?.properties?.program;
    const { fileName } = this.host.editor.document;
    const own = direct && { type: about.type, request: 'launch', name: path.basename(fileName), program: fileName };
    return this.launch(own, undefined, stopAtStart, about.type);
  }

  /** An extension starts a debugger. anyOS Studio gives its breakpoints first. */
  async request(what, options) {
    const configuration = typeof what === 'string' ? this.saved().find((c) => c.name === what) : what;
    if (!configuration) return false;
    const parent = options?.parentSession ?? options;
    const above = this.sessions.find((s) => s.api === parent);
    if (!above) {
      if (this.root) return false;
      const known = await this.host.connection.request('anycode/debugWanted', {});
      if (!known) return false;
      this.run = known.run;
      this.plain = options?.noDebug;
      this.wanted = known.breakpoints ?? [];
      this.functions = known.functions ?? [];
      this.watched = known.watches ?? [];
    }
    const good = await this.launch({ ...configuration }, above).catch((error) => {
      this.host.log(error.message);
      return false;
    });
    if (!above && !this.root) this.tell('Ended', {});
    return good;
  }

  /** Extensions complete a configuration before it is used. */
  async resolve(configuration, type) {
    const folder = this.host.folders[0];
    await this.host.activate('onDebug');
    await this.host.activate(`onDebugResolve:${type}`);
    await this.host.activate(`onDebugAdapterProtocolTracker:${type}`);
    const found = this.debugger(type);
    if (found?.extension && found.extension.state !== 'active') await this.host.start(found.extension);
    let now = configuration ?? {};
    const pass = async (method) => {
      // The kind of debugger may change on the way.
      const seen = new Set();
      for (let kind = now.type ?? type; !seen.has(kind); kind = now.type ?? type) {
        seen.add(kind);
        for (const provider of this.of(this.providers, kind)) {
          if (!provider[method]) continue;
          now = await provider[method](folder, now, none());
          if (!now) return false;
        }
      }
      return true;
    };
    if (!(await pass('resolveDebugConfiguration'))) return undefined;
    if (!now.type) {
      const provider = this.of(this.providers, type).find((p) => p.provideDebugConfigurations);
      const [first] = (await provider?.provideDebugConfigurations(folder, none())) ?? [];
      now = first ?? {
        type, request: 'launch', name: 'anyOS Studio', program: '${file}',
        ...found?.about.initialConfigurations?.find((c) => c.request === 'launch'),
      };
    }
    now = await this.replace(now);
    if (now === undefined) return undefined;
    if (!(await pass('resolveDebugConfigurationWithSubstitutedVariables'))) return undefined;
    return now;
  }

  /** Fills in names such as ${file}. */
  async replace(value) {
    if (Array.isArray(value)) return Promise.all(value.map((v) => this.replace(v)));
    if (value && typeof value === 'object') {
      const entries = await Promise.all(Object.entries(value).map(async ([k, v]) => [k, await this.replace(v)]));
      return Object.fromEntries(entries);
    }
    if (typeof value !== 'string') return value;
    const { host } = this;
    const file = host.editor?.document.fileName ?? '';
    const root = host.root ?? '';
    const simple = {
      workspaceFolder: root, workspaceRoot: root, cwd: root, file,
      workspaceFolderBasename: path.basename(root),
      relativeFile: path.relative(root, file),
      fileBasename: path.basename(file),
      fileBasenameNoExtension: path.basename(file, path.extname(file)),
      fileDirname: path.dirname(file),
      fileExtname: path.extname(file),
      relativeFileDirname: path.relative(root, path.dirname(file)),
      userHome: process.env.HOME ?? '',
      pathSeparator: '/', '/': '/',
      lineNumber: String((host.editor?.selection.active.line ?? 0) + 1),
      selectedText: host.editor?.document.getText(host.editor.selection) ?? '',
    };
    let out = '';
    let at = 0;
    for (const match of value.matchAll(/\$\{([^}]+)\}/g)) {
      out += value.slice(at, match.index);
      at = match.index + match[0].length;
      const [kind, ...rest] = match[1].split(':');
      const name = rest.join(':');
      if (kind in simple) out += simple[kind];
      else if (kind === 'env') out += process.env[name] ?? '';
      else if (kind === 'config') out += host.settings.section('').get(name) ?? '';
      else if (kind === 'command' || kind === 'input') {
        const answer = kind === 'command' ? await this.command(name) : await this.input(name);
        if (answer === undefined || answer === null) throw new t.CancellationError();
        out += answer;
      } else out += match[0];
    }
    return out + value.slice(at);
  }

  async command(name) {
    for (const { manifest } of this.host.extensions) {
      for (const d of manifest.contributes?.debuggers ?? []) {
        if (d.variables?.[name]) return this.host.execute(d.variables[name]);
      }
    }
    return this.host.execute(name);
  }

  async input(id) {
    const about = (this.inputs ?? []).find((i) => i.id === id);
    if (!about) throw new Error(`launch.json has no input "${id}"`);
    const { connection } = this.host;
    if (about.type === 'command') return this.host.execute(about.command, about.args);
    if (about.type === 'pickString') {
      const options = about.options.map((o) => (typeof o === 'string' ? { label: o, value: o } : o));
      const chosen = await connection.request('anycode/pick', {
        title: about.description ?? id,
        items: options.map((o) => ({ label: o.label, picked: o.value === about.default })),
      });
      return chosen?.length ? options[chosen[0]].value : undefined;
    }
    return connection.request('anycode/input', { title: id, prompt: about.description ?? id, value: about.default ?? '', password: !!about.password });
  }

  async launch(configuration, parent, stopAtStart, type = configuration?.type) {
    let session;
    try {
      const ready = await this.resolve(configuration, type);
      if (!ready || this.givenUp === this.run) return false;
      ready.name ??= ready.type;
      session = new Session(this, ready, parent);
      parent?.children.push(session);
      this.sessions.push(session);
      if (!parent) {
        this.opened.clear();
        this.before.clear();
        this.active = session;
        this.tell('Began', { name: ready.name, attached: ready.request === 'attach' && !ready.tests });
      }
      this.show();
      await session.begin(stopAtStart);
      this.events.started.fire(session.api);
      return true;
    } catch (error) {
      const known = session?.state === 'ended';
      session?.gone(error.message);
      if (error instanceof t.CancellationError) return false;
      if (!session) throw error;
      if (!known && !parent) this.host.log(`${session.configuration.type}: ${error.message}`);
      return false;
    }
  }

  ended(session, error) {
    this.sessions = this.sessions.filter((s) => s !== session);
    this.events.ended.fire(session.api);
    for (const child of session.children) child.stop();
    // JavaScript runs in a child. Without it nothing is left to look at.
    if (session.parent && !session.parent.children.some((c) => c.state !== 'ended') && session.parent.state !== 'ended') {
      session.parent.code ??= session.code;
      setTimeout(() => session.parent.children.every((c) => c.state === 'ended') && session.parent.stop(), 1000);
    }
    if (!session.parent) {
      this.active = undefined;
      this.view = this.empty();
      this.last = undefined;
      this.tell('Ended', { code: session.code, error });
      this.tellChoices();
      return;
    }
    if (this.active === session) this.active = this.sessions.find((s) => s.state === 'stopped') ?? this.root;
    this.show();
  }

  // ── What the user does ──

  async act({ run: number, action, id, path: place, line, text, open }) {
    if (number !== this.run) return;
    const session = this.active;
    // It may not have come up yet.
    if (action === 'stop') this.givenUp = number;
    if (action === 'exceptions') {
      this.everyException = open;
      await Promise.all(this.sessions.filter((s) => s.send && s.state !== 'starting').map((s) => s.exceptions()));
      return;
    }
    if (!session) return;
    const thread = { threadId: session.thread };
    const run = async (command, args = thread) => {
      if (session.state !== 'stopped') return;
      this.remember();
      // The next stop may come together with the answer.
      const { reason, stopped } = session;
      session.stopped = new Set();
      session.went();
      const { stops } = session;
      try {
        await session.request(command, args);
      } catch (error) {
        if (session.stops === stops && session.state === 'running') {
          Object.assign(session, { reason, stopped });
          session.set('stopped');
        }
        throw error;
      }
    };
    try {
      switch (action) {
        case 'continue': return await run('continue');
        case 'next': return await run('next');
        case 'in': return await run('stepIn');
        case 'out': return await run('stepOut');
        case 'pause': return await this.pause();
        case 'stop': return await this.root?.stop();
        case 'to': return await this.runTo(session, place, line, run);
        case 'jump': return await this.jump(session, place, line);
        case 'thread': {
          const found = this.view.threads.find((x) => x.id === id);
          if (found) {
            this.active = found.session;
            found.session.thread = found.real;
            await this.arrive(found.session);
          }
          return;
        }
        case 'frame':
          this.view.frame = id;
          return await this.look(session);
        case 'open': return await this.expand(place, open);
        case 'watch':
          if (!this.watched.includes(text)) this.watched.push(text);
          return await this.look(session);
        case 'unwatch':
          this.watched = this.watched.filter((w) => w !== text);
          return await this.look(session);
        case 'assign': return await this.assign(session, place, text);
        case 'change': return await this.stopOnChange(session, place);
        case 'unchange':
          await session.watchChanges(session.changes.filter((c) => c.id !== id));
          return this.show();
        case 'peek': {
          const answer = await this.evaluate(session, text, 'hover').catch(() => undefined);
          return this.tell('Value', { name: text, value: answer?.result ?? null });
        }
        case 'command': {
          const answer = await this.evaluate(session, text, 'repl');
          if (answer.result) this.write(`${answer.result}\n`);
          if (session.state === 'stopped') await this.look(session);
          return;
        }
      }
    } catch (error) {
      if (session.state !== 'ended') this.write(`${error.message}\n`);
    }
  }

  async stopOnChange(session, place) {
    const variable = this.find(place);
    if (!variable || session.state !== 'stopped' || !session.can.supportsDataBreakpoints) return;
    const frameId = this.view.frames.find((f) => f.level === this.view.frame)?.id;
    const args = variable.container
      ? { variablesReference: variable.container, name: variable.name }
      : { name: variable.expression ?? variable.name, frameId };
    const about = await session.request('dataBreakpointInfo', args).catch(() => undefined);
    const accessType = about?.accessTypes?.includes('write') ? 'write' : about?.accessTypes?.[0];
    if (!about?.dataId) return this.tell('Refused', {});
    if (session.changes.some((c) => c.dataId === about.dataId)) return;
    this.changeCount = (this.changeCount ?? 0) + 1;
    const next = { id: this.changeCount, name: variable.name, dataId: about.dataId, accessType };
    if (!(await session.watchChanges([...session.changes, next]).catch(() => false))) return this.tell('Refused', {});
    this.show();
  }

  async pause() {
    const session = this.sessions.findLast((s) => s.state === 'running');
    if (!session) return;
    const { threads = [] } = await session.request('threads').catch(() => ({}));
    await session.request('pause', { threadId: threads[0]?.id ?? session.thread ?? 0 });
  }

  async runTo(session, file, line, run) {
    if (session.state !== 'stopped') return;
    const kept = this.wanted;
    const there = kept.some((b) => b.path === file && b.line === line && b.enabled && !b.condition && !(b.hits > 1) && !b.message);
    if (there) return run('continue');
    this.wanted = [...kept.filter((b) => !(b.path === file && b.line === line)), { path: file, line, enabled: true, condition: '' }];
    await session.breakpoints(new Set([file]));
    this.wanted = kept;
    // Taken away again at the next stop.
    this.temporary = file;
    await run('continue');
  }

  /** The program goes on at another line later. */
  async jump(session, file, line) {
    if (session.state !== 'stopped') return;
    const source = { name: path.basename(file), path: file };
    const { targets = [] } = session.can.supportsGotoTargetsRequest
      ? await session.request('gotoTargets', { source, line: line + 1 }).catch(() => ({}))
      : {};
    // The adapter reports a new stop at the line.
    const done = targets.length && (await session.request('goto', { threadId: session.thread, targetId: targets[0].id }).then(() => true, () => false));
    if (!done) this.tell('CannotJump', {});
  }

  async setFunctions(list = []) {
    if (JSON.stringify(list) === JSON.stringify(this.functions)) return;
    this.functions = list;
    await Promise.all(this.sessions.filter((s) => s.send && s.state !== 'starting').map((s) => s.functions()));
  }

  async setBreakpoints(list) {
    const key = (b) => JSON.stringify([b.path, b.line, b.enabled, b.condition, b.hits, b.message]);
    const old = new Set(this.wanted.map(key));
    const now = new Set(list.map(key));
    const files = new Set([...this.wanted.filter((b) => !now.has(key(b))), ...list.filter((b) => !old.has(key(b)))].map((b) => b.path));
    this.wanted = list;
    this.events.breakpoints.fire({ added: [], removed: [], changed: [] });
    if (files.size) await Promise.all(this.sessions.filter((s) => s.send && s.state !== 'starting').map((s) => s.breakpoints(files)));
  }

  evaluate(session, expression, context) {
    const frameId = this.view.frames.find((f) => f.level === this.view.frame)?.id;
    return session.request('evaluate', { expression, context, ...(session.state === 'stopped' ? { frameId } : {}) });
  }

  // ── What is shown ──

  /** Shown when everything about the stop is known. */
  async arrive(session) {
    const stop = session.stops;
    this.active = session;
    this.view = this.empty();
    session.arriving = stop;
    try {
      await this.gather(session, stop);
    } catch (error) {
      // The program may have ended meanwhile.
      console.error(error);
    }
    if (session.arriving !== stop) return;
    session.arriving = undefined;
    this.show();
  }

  async gather(session, stop) {
    this.events.active.fire(session.api);
    if (this.temporary) {
      const file = this.temporary;
      this.temporary = undefined;
      await session.breakpoints(new Set([file]));
    }
    const threads = [];
    for (const s of this.sessions) {
      if (s.state === 'ended' || s.state === 'starting') continue;
      const known = (await s.request('threads').catch(() => ({}))).threads ?? [];
      for (const x of known) threads.push({ session: s, real: x.id, name: x.name });
    }
    if (session.stops !== stop) return;
    // The sessions count their threads each for itself.
    threads.forEach((x, i) => (x.id = i + 1));
    session.thread ??= threads.find((x) => x.session === session)?.real;
    const { stackFrames = [] } = await session.request('stackTrace', { threadId: session.thread, startFrame: 0, levels: MAX_FRAMES });
    if (stackFrames.length) await session.stopAlways(stackFrames[0].source?.path, stackFrames[0].line - 1);
    let details, about, kind;
    if (session.reason?.reason === 'exception' && session.can.supportsExceptionInfoRequest) {
      ({ details, description: about, exceptionId: kind } = await session.request('exceptionInfo', { threadId: session.thread }).catch(() => ({})));
    }
    if (session.stops !== stop) return;
    // What went wrong comes first, there is little room.
    if (details?.typeName && details.message) {
      session.reason.text = `${details.typeName}: ${details.message}`;
      this.write(`${session.reason.text}\n`);
    } else if (about || kind) {
      // Java puts it in quotes and names the whole package in front of it.
      session.reason.text = (about || kind).replace(/^"([^]*)"$/, '$1').split('\n')[0].replace(/^(?:[a-z]\w*\.)+(?=[A-Z])/, '');
      this.write(`${session.reason.text}\n`);
    }
    this.view.threads = threads;
    this.view.frames = stackFrames.map((f, level) => ({
      level,
      id: f.id,
      name: /\.cs$/.test(f.source?.path) ? written(f.name) : f.name,
      path: f.source?.path && !f.source.sourceReference && path.isAbsolute(f.source.path) ? f.source.path : '',
      line: Math.max(0, f.line - 1),
      quiet: f.presentationHint === 'subtle' || f.source?.presentationHint === 'deemphasize',
    }));
    // The first line of the own program says more than one in a library.
    const best = this.view.frames.find((f) => f.path && !f.quiet);
    this.view.frame = this.view.frames[0]?.quiet || !this.view.frames[0]?.path ? (best?.level ?? 0) : 0;
    await this.look(session);
  }

  async look(session) {
    const stop = session.stops;
    const { view } = this;
    if (session.state !== 'stopped') return this.show();
    const frame = view.frames.find((f) => f.level === view.frame);
    if (!frame) return this.show();
    const { scopes = [] } = await session.request('scopes', { frameId: frame.id });
    const locals = [];
    for (const [i, scope] of scopes.entries()) {
      if (scope.expensive) continue;
      if (i === 0) {
        locals.push(...(await this.children(session, scope.variablesReference, '')));
      } else {
        // Outer scopes are often large, so they stay closed.
        locals.push(await this.fill(session, { name: scope.name, value: '', variablesReference: scope.variablesReference }, `scope ${scope.name}`));
      }
    }
    const watches = [];
    for (const name of this.watched) {
      try {
        const answer = await this.evaluate(session, name, 'watch');
        watches.push(await this.fill(session, { ...answer, name, value: answer.result }, watchPath(name)));
      } catch {
        watches.push({ name, path: watchPath(name), type: '', value: '', missing: true, parts: false, children: [] });
      }
    }
    if (session.stops !== stop || view !== this.view || view.frames.find((f) => f.level === view.frame) !== frame) return;
    Object.assign(view, { locals, watches });
    this.show();
  }

  async children(session, reference, parent) {
    if (!reference) return [];
    const { variables = [] } = await session.request('variables', { variablesReference: reference, start: undefined }).catch(() => ({}));
    const shown = variables.slice(0, MAX_CHILDREN).filter((v) => !v.presentationHint?.attributes?.includes('hidden'));
    const seen = new Map();
    const list = [];
    for (const v of shown) {
      const count = seen.get(v.name) ?? 0;
      seen.set(v.name, count + 1);
      const name = count ? `${v.name}#${count}` : v.name;
      list.push(await this.fill(session, v, parent ? `${parent}/${name}` : name, reference));
    }
    return list;
  }

  async fill(session, v, place, container) {
    if (v.presentationHint?.lazy && v.variablesReference) {
      // The real value has to be asked for.
      const { variables } = await session.request('variables', { variablesReference: v.variablesReference }).catch(() => ({}));
      if (variables?.length === 1) v = { ...variables[0], name: v.name, evaluateName: v.evaluateName };
    }
    if (session.about === JAVA) v = { ...v, value: tidy(String(v.value ?? '')) };
    const reference = v.variablesReference ?? 0;
    const open = this.opened.has(place);
    const known = this.before.get(this.key(place));
    return {
      name: v.name,
      path: place,
      type: v.type ?? '',
      value: String(v.value ?? '').replace(/\s*\n\s*/g, ' ').slice(0, 400),
      changed: known !== undefined && known !== v.value,
      missing: false,
      parts: reference > 0,
      open,
      reference,
      container,
      expression: v.evaluateName,
      raw: v.value,
      children: open ? await this.children(session, reference, place) : [],
    };
  }

  key(place) {
    return `${this.view.frames.find((f) => f.level === this.view.frame)?.name ?? ''} ${place}`;
  }

  every(list, call) {
    for (const v of list) {
      call(v);
      this.every(v.children, call);
    }
  }

  find(place) {
    let found;
    for (const list of [this.view.locals, this.view.watches]) this.every(list, (v) => v.path === place && (found ??= v));
    return found;
  }

  /** Keeps the values to mark what the next step changes. */
  remember() {
    this.before.clear();
    for (const list of [this.view.locals, this.view.watches]) this.every(list, (v) => this.before.set(this.key(v.path), v.raw));
  }

  async expand(place, open) {
    if (open) this.opened.add(place);
    else this.opened.delete(place);
    const variable = this.find(place);
    const session = this.active;
    if (!variable || session?.state !== 'stopped') return;
    variable.open = open;
    if (open && !variable.children.length) {
      const children = await this.children(session, variable.reference, place);
      if (this.find(place) !== variable) return;
      variable.children = children;
      this.show();
    }
  }

  async assign(session, place, value) {
    const variable = this.find(place);
    if (!variable || session.state !== 'stopped') return;
    this.remember();
    const frameId = this.view.frames.find((f) => f.level === this.view.frame)?.id;
    let answer;
    if (session.can.supportsSetVariable && variable.container) {
      answer = await session.request('setVariable', { variablesReference: variable.container, name: variable.name, value });
    } else if (session.can.supportsSetExpression) {
      answer = await session.request('setExpression', { expression: variable.expression ?? variable.name, value, frameId });
    } else {
      throw new Error('This debugger cannot change values');
    }
    await this.look(session);
    // Some still name the old value when they are asked right after.
    const now = this.find(place);
    if (now && answer?.value !== undefined && now.raw !== answer.value) {
      Object.assign(now, { value: String(answer.value), raw: answer.value, changed: true });
      this.show();
    }
  }

  placed() {
    return this.wanted.filter((b) => b.enabled).map((b) => {
      const all = this.sessions.flatMap((s) => s.placed.get(b.path) ?? []).filter((p) => p.wanted?.line === b.line);
      const good = all.find((p) => p.verified);
      return { path: b.path, line: b.line, at: good ? (good.line ?? b.line + 1) - 1 : undefined, message: good ? undefined : all.find((p) => p.message)?.message };
    });
  }

  show() {
    const { active, view } = this;
    if (!active || (active.arriving !== undefined && active.state === 'stopped')) return;
    const state = active.state === 'ended' ? 'running' : active.state;
    const lean = (v) => ({
      name: v.name, path: v.path, type: v.type, value: v.value, changed: v.changed, missing: v.missing,
      parts: v.parts, open: v.open, expression: v.expression, children: v.children.map(lean),
    });
    const stopped = state === 'stopped';
    const next = {
      state,
      stop: active.stops,
      reason: stopped ? active.reason?.reason : undefined,
      text: stopped ? (active.reason?.text ?? active.reason?.description) : undefined,
      placed: this.placed(),
      functions: this.functions.map(({ name }) => ({ name, good: this.sessions.some((s) => s.named?.some((n) => n.name === name && n.good)) })),
      knowsFunctions: active.can.supportsFunctionBreakpoints === true,
      changes: active.changes.map(({ id, name }) => ({ id, name })),
      canWatch: active.can.supportsDataBreakpoints === true,
      touched: stopped ? active.touched() : undefined,
      threads: stopped ? view.threads.map(({ id, name }) => ({ id, name })) : [],
      thread: view.threads.find((x) => x.session === active && x.real === active.thread)?.id ?? 0,
      frames: stopped ? view.frames.map(({ level, name, path: file, line }) => ({ level, name, path: file, line })) : [],
      frame: view.frame,
      locals: stopped ? view.locals.map(lean) : [],
      watches: stopped ? view.watches.map(lean) : [],
    };
    const text = JSON.stringify(next);
    if (text === this.last) return;
    this.last = text;
    this.tell('', next);
  }
}

module.exports = { Debug, Session };
