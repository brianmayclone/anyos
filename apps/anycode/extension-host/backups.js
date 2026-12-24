// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//
// Copies of changes in editors of extensions that are not saved yet. They are
// offered again if anyOS Studio or this service ended without asking.
'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const t = require('./types.js');

/** Time after the last change until a copy is made. */
const REST = 1200;
const BEAT = 5000;

class Backups {
  constructor(host) {
    this.host = host;
    this.folder = path.join(host.home, 'backups');
  }

  /** `one` is an open editor. It has changed, or was saved. */
  note(one) {
    clearTimeout(one.backupTimer);
    one.backupTimer = setTimeout(() => this.write(one).catch((error) => this.host.log(`backup: ${error.message}`)), REST);
  }

  async write(one) {
    const { editors } = this.host;
    if (one.page.gone) return;
    if (!editors.dirty(one)) return this.drop(one);
    const make = one.provider.backupCustomDocument;
    if (!one.text && typeof make !== 'function') return;
    const key = crypto.randomUUID();
    await fs.promises.mkdir(this.folder, { recursive: true, mode: 0o700 });
    const file = path.join(this.folder, key);
    let id = file;
    let made;
    if (one.text) {
      await fs.promises.writeFile(file, one.document.getText(), { mode: 0o600 });
    } else {
      const token = new t.CancellationTokenSource().token;
      made = await make.call(one.provider, one.document, { destination: t.Uri.file(file) }, token);
      id = made?.id ?? file;
    }
    const entry = { uri: one.uri.toString(), type: one.type, text: one.text, id, root: this.host.root ?? '', by: process.pid };
    const before = one.backup;
    // Saved or closed in the meantime.
    if (one.page.gone || !editors.dirty(one)) return this.forget({ key, made });
    await fs.promises.writeFile(`${file}.json`, JSON.stringify(entry), { mode: 0o600 });
    one.backup = { key, made };
    this.pulse();
    if (before) await this.forget(before);
  }

  async forget({ key, made }) {
    await fs.promises.rm(path.join(this.folder, `${key}.json`), { force: true });
    await made?.delete?.();
    await fs.promises.rm(path.join(this.folder, key), { recursive: true, force: true });
  }

  /** The changes are saved, or the user gave them up. */
  async drop(one) {
    clearTimeout(one.backupTimer);
    const { backup } = one;
    one.backup = undefined;
    if (!backup) return;
    this.pulse();
    await this.forget(backup);
  }

  /** anyOS Studio ends as it should, the user was asked before. */
  end() {
    fs.rmSync(path.join(this.folder, `${process.pid}.alive`), { force: true });
    for (const { backup } of this.host.editors.open.values()) {
      if (!backup) continue;
      for (const name of [`${backup.key}.json`, backup.key]) fs.rmSync(path.join(this.folder, name), { recursive: true, force: true });
    }
  }

  /** While there are copies, a fresh file shows that this service runs. */
  pulse() {
    this.beat ??= setInterval(() => this.pulse(), BEAT).unref();
    const file = path.join(this.folder, `${process.pid}.alive`);
    if ([...this.host.editors.open.values()].some((one) => one.backup)) return fs.writeFileSync(file, '');
    clearInterval(this.beat);
    this.beat = undefined;
    fs.rmSync(file, { force: true });
  }

  /** Another window with the same project may be at work. */
  alive(pid) {
    if (pid === process.pid) return false;
    try {
      process.kill(pid, 0);
      // The number may belong to another program after a restart.
      return Date.now() - fs.statSync(path.join(this.folder, `${pid}.alive`)).mtimeMs < 3 * BEAT;
    } catch {
      return false;
    }
  }

  async offer() {
    const names = await fs.promises.readdir(this.folder).catch(() => []);
    for (const name of names.filter((n) => n.endsWith('.alive'))) {
      if (!this.alive(Number.parseInt(name, 10)) && name !== `${process.pid}.alive`) await fs.promises.rm(path.join(this.folder, name), { force: true });
    }
    for (const name of names.filter((n) => n.endsWith('.json'))) {
      const key = name.slice(0, -5);
      let entry;
      try {
        entry = JSON.parse(await fs.promises.readFile(path.join(this.folder, name), 'utf8'));
      } catch {
        continue;
      }
      if (entry.root !== (this.host.root ?? '') || this.alive(entry.by)) continue;
      const uri = t.Uri.parse(entry.uri);
      const answer = await this.host.connection.request('window/showMessageRequest', {
        type: 2,
        // anyOS Studio translates its own texts.
        message: '{} has changes that were not saved.',
        values: [path.basename(uri.path)],
        actions: [{ title: 'Restore' }, { title: 'Discard Changes' }],
      });
      // Without an answer the question comes again next time.
      if (answer?.title === 'Discard Changes') await this.forget({ key });
      if (answer?.title === 'Restore') await this.host.editors.report(this.host.editors.restore(uri, entry, { key }));
    }
  }
}

module.exports = { Backups };
