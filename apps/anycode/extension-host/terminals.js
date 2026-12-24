'use strict';
// Terminals of extensions. anyOS Studio shows them and runs their programs; an
// extension may also be the program itself (a Pseudoterminal).
const fs = require('fs');
const os = require('os');
const path = require('path');
const t = require('./types');

const word = (value) => `'${String(value).replace(/'/g, `'\\''`)}'`;

/** A script that starts the program, as a command of anyOS Studio has little room. */
function script(host, options, file) {
  const lines = ['echo $$ > "$0.pid"'];
  const cwd = options.cwd?.fsPath ?? options.cwd ?? host.root;
  if (cwd) lines.push(`cd ${word(cwd)}`);
  if (options.strictEnv) {
    for (const name of Object.keys(process.env)) if (/^[A-Za-z_]\w*$/.test(name)) lines.push(`unset ${name}`);
  }
  lines.push('export TERM=xterm-256color COLORTERM=truecolor');
  for (const [name, value] of Object.entries(options.env ?? {})) {
    if (!/^[A-Za-z_]\w*$/.test(name)) continue;
    lines.push(value === null || value === undefined ? `unset ${name}` : `export ${name}=${word(value)}`);
  }
  const args = options.shellPath ? [options.shellArgs ?? []].flat() : [options.shellArgs ?? '-i'].flat();
  lines.push(`exec ${[options.shellPath ?? '/bin/bash', ...args].map(word).join(' ')}`);
  fs.writeFileSync(file, `${lines.join('\n')}\n`, { mode: 0o700 });
}

class Terminals {
  constructor(host) {
    this.host = host;
    this.next = 1;
    this.open = new Map();
    this.opened = new t.EventEmitter();
    this.closed = new t.EventEmitter();
    this.activeChanged = new t.EventEmitter();
    this.stateChanged = new t.EventEmitter();
    this.active = undefined;
    this.folder = undefined;
  }

  listen(on) {
    on('anycode/terminalInput', ({ id, text }) => {
      const entry = this.open.get(id);
      if (!entry) return;
      this.touched(entry);
      entry.pty?.handleInput?.(text);
    });
    on('anycode/terminalSize', ({ id, columns, rows }) => {
      const entry = this.open.get(id);
      if (!entry?.pty) return;
      const size = { columns, rows };
      if (entry.started) {
        entry.pty.setDimensions?.(size);
      } else {
        entry.started = true;
        entry.pty.open(size);
      }
    });
    on('anycode/terminalActive', ({ id }) => {
      const active = this.open.get(id)?.terminal;
      if (active === this.active) return;
      this.active = active;
      this.activeChanged.fire(active);
    });
    on('anycode/terminalClosed', ({ id, code, reason }) => this.end(id, code, reason));
  }

  all() {
    return [...this.open.values()].map((entry) => entry.terminal);
  }

  touched(entry) {
    if (entry.terminal.state.isInteractedWith) return;
    entry.terminal.state = { ...entry.terminal.state, isInteractedWith: true };
    this.stateChanged.fire(entry.terminal);
  }

  tell(method, fields) {
    this.host.connection.notify(`anycode/terminal${method}`, fields);
  }

  create(extension, options = {}) {
    const id = this.next++;
    const name = String(options.name || (options.shellPath && path.basename(options.shellPath)) || extension?.name);
    const entry = { id, pty: options.pty, listeners: [] };
    let file;
    if (!entry.pty) {
      this.folder ??= fs.mkdtempSync(path.join(os.tmpdir(), 'anycode-'));
      file = path.join(this.folder, `${id}.sh`);
      script(this.host, options, file);
    }
    const alive = () => this.open.has(id);
    this.open.set(id, entry);
    entry.terminal = {
      name,
      processId: file ? this.pid(entry, `${file}.pid`, alive) : Promise.resolve(undefined),
      creationOptions: Object.freeze({ ...options }),
      exitStatus: undefined,
      state: { isInteractedWith: false, shell: undefined },
      shellIntegration: undefined,
      sendText: (text, enter = true) => {
        if (!alive()) return;
        this.touched(entry);
        const data = String(text).replace(/\r?\n/g, '\r') + (enter ? '\r' : '');
        if (entry.pty) entry.pty.handleInput?.(data);
        else this.tell('Text', { id, text: data });
      },
      show: (keepFocus) => alive() && this.tell('Show', { id, focus: !keepFocus }),
      hide() {},
      // Ends the program and leaves its last output readable.
      stop: () => {
        if (!alive() || !entry.pid) return;
        for (const target of [-entry.pid, entry.pid]) {
          try {
            return process.kill(target);
          } catch {
            // It leads no group, or has ended by itself.
          }
        }
      },
      dispose: () => {
        if (!alive()) return;
        this.tell('Close', { id });
        this.end(id, undefined, 4);
      },
    };
    if (entry.pty) {
      const { pty, listeners } = entry;
      listeners.push(pty.onDidWrite((text) => this.tell('Data', { id, text: String(text) })));
      const ended = pty.onDidClose?.((code) => {
        // The last words stay readable when something went wrong.
        if (!code) this.tell('Close', { id });
        this.end(id, typeof code === 'number' ? code : undefined, 2);
      });
      const renamed = pty.onDidChangeName?.((next) => {
        entry.terminal.name = String(next);
        this.tell('Name', { id, name: String(next) });
      });
      listeners.push(ended, renamed);
    }
    this.tell('Open', { id, name, script: file ?? '', hidden: options.hideFromUser === true, stays: options.stays === true });
    queueMicrotask(() => alive() && this.opened.fire(entry.terminal));
    return entry.terminal;
  }

  async pid(entry, file, alive) {
    for (let i = 0; i < 100 && alive(); i++) {
      const number = Number(await fs.promises.readFile(file, 'utf8').catch(() => ''));
      if (number) return (entry.pid = number);
      await new Promise((resolve) => setTimeout(resolve, 100));
    }
    return undefined;
  }

  end(id, code, reason) {
    const entry = this.open.get(id);
    if (!entry) return;
    this.open.delete(id);
    for (const listener of entry.listeners) listener?.dispose?.();
    if (reason !== 2) entry.pty?.close();
    entry.terminal.exitStatus = { code, reason };
    if (this.active === entry.terminal) {
      this.active = undefined;
      this.activeChanged.fire(undefined);
    }
    this.closed.fire(entry.terminal);
  }

  dispose() {
    for (const { pty } of this.open.values()) pty?.close();
    if (this.folder) fs.rmSync(this.folder, { recursive: true, force: true });
  }
}

module.exports = { Terminals };
