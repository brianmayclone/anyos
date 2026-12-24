// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//
// Editors that extensions bring for certain files. Each one is a page of
// `webviews.js` that belongs to a file.
//
// For files with bytes the extension keeps the contents and reports changes.
// For text the contents are a document. anyOS Studio keeps it while the file is
// also open as text; otherwise it is kept here, with undo and saving.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const t = require('./types.js');
const { TextDocument, readText } = require('./documents.js');

const MOST_STEPS = 200;

const token = () => new t.CancellationTokenSource().token;

/** A text that no tab of anyOS Studio shows. */
class Text {
  constructor(document) {
    this.document = document;
    this.users = 0;
    /** anyOS Studio has it open and looks after it. */
    this.shared = false;
    this.saved = document.getText();
    this.past = [];
    this.future = [];
  }
}

class Editors {
  constructor(host) {
    this.host = host;
    this.providers = new Map();
    /** By the id of the page. */
    this.open = new Map();
    this.texts = new Map();
  }

  listen(on) {
    on('anycode/editorOpen', ({ uri, editor }) => this.report(this.show(t.Uri.parse(uri), editor)));
    on('anycode/pageUndo', ({ id, redo }) => this.report(this.step(id, !!redo)));
    on('anycode/pageSaveAs', async ({ id, to }) => {
      const done = await this.report(this.saveAs(id, t.Uri.parse(to)));
      this.host.connection.notify('anycode/pageSaved', { id, done: !!done });
    });
    on('anycode/pageSave', async ({ id }) => {
      const done = await this.report(this.save(id));
      this.host.connection.notify('anycode/pageSaved', { id, done: !!done });
    });
  }

  /** The user hears of errors. */
  report(work) {
    return work.catch((error) => {
      this.host.log(String(error?.stack ?? error));
      this.host.connection.notify('window/showMessage', { type: 1, message: String(error?.message ?? error) });
      return undefined;
    });
  }

  /** What the user can choose from. */
  offered() {
    const all = [];
    for (const extension of this.host.extensions) {
      if (!this.host.allowed(extension)) continue;
      for (const { viewType, displayName, selector, priority } of extension.manifest.contributes?.customEditors ?? []) {
        const patterns = (selector ?? []).map((s) => s.filenamePattern).filter((p) => typeof p === 'string');
        if (viewType && patterns.length) {
          all.push({ id: viewType, name: displayName ?? viewType, by: extension.name, patterns, chosen: priority === 'option' ? [] : patterns });
        }
      }
    }
    const wishes = this.host.settings.section('workbench').get('editorAssociations');
    for (const [pattern, id] of Object.entries(wishes ?? {})) {
      for (const editor of all) editor.chosen = editor.chosen.filter((p) => p !== pattern);
      const wanted = all.find((e) => e.id === id);
      if (wanted) wanted.chosen = [...wanted.chosen, pattern];
    }
    return all;
  }

  tell() {
    this.host.connection.notify('anycode/editors', { editors: this.offered() });
  }

  register(extension, type, provider, options = {}) {
    if (this.providers.has(type)) throw new Error(`The editor ${type} has a provider already`);
    const heard = provider.onDidChangeCustomDocument?.((event) => this.edited(provider, event));
    this.providers.set(type, { extension, provider, options });
    return new t.Disposable(() => {
      heard?.dispose();
      this.providers.delete(type);
    });
  }

  /** Opens a file with the changes of a backup. */
  async restore(uri, { type, text, id }, backup) {
    const one = await this.show(uri, type, text ? undefined : id);
    if (!one) return;
    one.backup = backup;
    this.host.backups.pulse();
    if (text) {
      const held = this.own(uri.toString());
      const lost = await fs.promises.readFile(id, 'utf8');
      if (held) this.change(held, lost);
    }
    this.mark(one);
  }

  async show(uri, type, backupId) {
    for (const [, one] of this.open) {
      if (one.type === type && one.uri.toString() === uri.toString()) return one.api.reveal();
    }
    await this.host.activate(`onCustomEditor:${type}`);
    const found = this.providers.get(type);
    if (!found) throw new Error(`No extension offers the editor ${type}`);
    const { provider, extension, options } = found;
    const text = typeof provider.resolveCustomTextEditor === 'function';
    const document = text ? await this.take(uri) : await provider.openCustomDocument(uri, { backupId }, token());
    const { page, api } = this.host.webviews.make(extension, type, path.basename(uri.path), {}, options.webviewOptions ?? {}, {
      file: uri.toString(),
    });
    const one = { uri, type, page, api, provider, document, text, steps: [], at: 0, savedAt: backupId ? -1 : 0, told: false, work: Promise.resolve() };
    this.open.set(page.id, one);
    page.disposed.event(() => this.closed(page.id));
    // Nobody reports changes from outside, so look again.
    if (text) page.changed.event(() => page.visible && this.reread(uri));
    this.host.events.tabs.fire({ opened: [this.tab(one)], closed: [], changed: [] });
    if (text) this.mark(one);
    try {
      if (text) await provider.resolveCustomTextEditor(document, api, token());
      else await provider.resolveCustomEditor(document, api, token());
    } catch (error) {
      page.close();
      throw error;
    }
    return one;
  }

  closed(id) {
    const one = this.open.get(id);
    this.open.delete(id);
    this.host.backups.drop(one).catch(() => {});
    this.host.events.tabs.fire({ opened: [], closed: [this.tab(one)], changed: [] });
    if (!one.text) {
      one.document.dispose?.();
      return;
    }
    const name = one.uri.toString();
    const held = this.texts.get(name);
    if (!held || --held.users > 0) return;
    this.texts.delete(name);
    if (held.shared) return;
    held.document.isClosed = true;
    this.host.events.close.fire(held.document);
  }

  tab(one) {
    const editors = this;
    return {
      label: path.basename(one.uri.path),
      input: new t.TabInputCustom(one.uri, one.type),
      isActive: one.page.active,
      isDirty: this.dirty(one),
      isPinned: false,
      isPreview: false,
      get group() {
        return editors.host.tabGroup?.();
      },
      page: one.page,
    };
  }

  tabs() {
    return [...this.open.values()].map((one) => this.tab(one));
  }

  // ── Changes ──

  dirty(one) {
    if (!one.text) return one.at !== one.savedAt;
    const held = this.texts.get(one.uri.toString());
    // The tab with the text shows it already.
    return !!held && !held.shared && held.document.isDirty;
  }

  mark(one) {
    const dirty = this.dirty(one);
    if (dirty || one.backup) this.host.backups.note(one);
    if (dirty === one.told) return;
    one.told = dirty;
    one.page.tell('Dirty', { dirty });
  }

  edited(provider, event) {
    for (const one of this.open.values()) {
      if (one.provider !== provider || one.document !== event.document) continue;
      if (typeof event.undo === 'function') {
        if (one.savedAt > one.at) one.savedAt = -1;
        one.steps.length = one.at;
        one.steps.push(event);
        one.at++;
      } else {
        // It cannot be taken back, only saved.
        one.savedAt = -1;
      }
      this.mark(one);
    }
  }

  /** One after the other, as the extension may take its time. */
  queue(one, work) {
    const next = one.work.then(work);
    one.work = next.catch(() => {});
    return next;
  }

  async step(id, redo) {
    const one = this.open.get(id);
    if (!one) return undefined;
    return this.queue(one, async () => {
      if (one.text) {
        const held = this.texts.get(one.uri.toString());
        const from = redo ? held?.future : held?.past;
        if (!held || held.shared || !from.length) return;
        (redo ? held.past : held.future).push(held.document.getText());
        this.replace(held, from.pop());
        return;
      }
      if (redo ? one.at >= one.steps.length : one.at === 0) return;
      const event = one.steps[redo ? one.at : one.at - 1];
      await (redo ? event.redo() : event.undo());
      one.at += redo ? 1 : -1;
      this.mark(one);
    });
  }

  async save(id) {
    const one = this.open.get(id);
    if (!one) return false;
    return this.queue(one, async () => {
      if (one.text) return this.host.save(one.document);
      if (!this.dirty(one)) return true;
      if (typeof one.provider.saveCustomDocument !== 'function') return false;
      const { at } = one;
      await one.provider.saveCustomDocument(one.document, token());
      one.savedAt = at;
      this.mark(one);
      this.host.fileEvent('changed', one.uri);
      return true;
    });
  }

  /** Writes the contents to another file, which is opened then. */
  async saveAs(id, to) {
    const one = this.open.get(id);
    if (!one) return false;
    await this.queue(one, async () => {
      if (one.text) await fs.promises.writeFile(to.fsPath, one.document.getText());
      else if (typeof one.provider.saveCustomDocumentAs === 'function') await one.provider.saveCustomDocumentAs(one.document, to, token());
      else throw new Error('This editor cannot save under another name');
    });
    this.host.fileEvent('created', to);
    one.page.close();
    await this.show(to, one.type);
    return true;
  }

  // ── Texts ──

  async take(uri) {
    const name = uri.toString();
    let held = this.texts.get(name);
    if (!held) {
      const known = this.host.documents.get(name);
      const document = known ?? new TextDocument(this.host, uri, 'plaintext', 1, await readText(uri));
      // Somebody else may have asked for it in the meantime.
      held = this.texts.get(name) ?? new Text(document);
      held.shared = this.host.documents.has(name);
      if (!this.texts.has(name)) {
        this.texts.set(name, held);
        if (!known) {
          document.languageId = this.host.languages.of(uri, document.getText());
          this.host.events.open.fire(document);
        }
      }
    }
    held.users++;
    return held.document;
  }

  /** Texts that only pages show. */
  documents() {
    return [...this.texts.values()].filter((held) => !held.shared).map((held) => held.document);
  }

  /** The text, if it is kept here. */
  own(name) {
    const held = this.texts.get(name);
    return held && !held.shared ? held : undefined;
  }

  replace(held, text) {
    const { document } = held;
    const changes = document.update(document.version + 1, text);
    document.isDirty = text !== held.saved;
    if (changes.length) this.host.events.change.fire({ document, contentChanges: changes, reason: undefined });
    for (const one of this.open.values()) if (one.document === document) this.mark(one);
  }

  /** `edits` as they go to anyOS Studio. */
  apply(held, edits) {
    const { document } = held;
    const before = document.getText();
    const places = edits
      .map(({ range, newText }, i) => ({ from: document.offsetAt(range.start), to: document.offsetAt(range.end), newText, i }))
      .sort((a, b) => a.from - b.from || a.to - b.to || a.i - b.i);
    let text = '';
    let at = 0;
    for (const { from, to, newText } of places) {
      if (from < at) return false;
      text += before.slice(at, from) + newText;
      at = to;
    }
    text += before.slice(at);
    if (text !== before) this.change(held, text);
    return true;
  }

  /** A change that can be taken back. */
  change(held, text) {
    held.past.push(held.document.getText());
    if (held.past.length > MOST_STEPS) held.past.shift();
    held.future = [];
    this.replace(held, text);
  }

  async write(held) {
    const { document } = held;
    const text = document.getText();
    await fs.promises.writeFile(document.uri.fsPath, text);
    held.saved = text;
    document.isDirty = document.getText() !== text;
    for (const one of this.open.values()) if (one.document === document) this.mark(one);
    this.host.events.save.fire(document);
    this.host.fileEvent('changed', document.uri);
    return true;
  }

  /** The file has changed on the disk. */
  async reread(uri) {
    const held = this.own(uri.toString());
    if (!held || held.document.isDirty) return;
    const text = await readText(uri).catch(() => undefined);
    if (text === undefined || held.document.isDirty || held.shared || text === held.document.getText()) return;
    held.saved = text;
    this.replace(held, text);
  }

  /** anyOS Studio opens the text in a tab. Returns the document if it is here. */
  share(name, version, text) {
    const held = this.texts.get(name);
    if (!held || held.shared) return undefined;
    const { document } = held;
    const mine = document.isDirty ? document.getText() : undefined;
    held.shared = true;
    const changes = document.update(version, text);
    document.isDirty = false;
    for (const one of this.open.values()) if (one.document === document) this.mark(one);
    if (changes.length) this.host.events.change.fire({ document, contentChanges: changes, reason: undefined });
    if (mine !== undefined) {
      // What was not saved goes on in the tab.
      setImmediate(() => {
        const edit = new t.WorkspaceEdit();
        edit.replace(document.uri, new t.Range(0, 0, document.lineCount, 0), mine);
        this.report(this.host.applyEdit(edit));
      });
    }
    return document;
  }

  /** The tab with the text is closed. True if the document stays. */
  release(name) {
    const held = this.texts.get(name);
    if (!held) return false;
    held.shared = false;
    held.past = [];
    held.future = [];
    held.document.isDirty = false;
    this.reread(held.document.uri);
    return true;
  }
}

module.exports = { Editors };
