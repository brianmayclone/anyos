// Copyright (c) 2024-2026 Mike Strathmann
// SPDX-License-Identifier: MIT
//
// Two texts side by side (`vscode.diff`). The page is made here. Extensions
// use it to propose changes; their buttons for that are above the texts.
'use strict';
const path = require('node:path');
const t = require('./types.js');
const { TextEditor } = require('./documents.js');

/** Unchanged lines around a change. */
const NEAR = 3;
/** Work for one comparison, and rows on one page. */
const MOST_WORK = 4_000_000;
const MOST_ROWS = 5000;

/** Pairs of equal lines, by the method of Myers. */
function common(a, b) {
  let start = 0;
  while (start < a.length && start < b.length && a[start] === b[start]) start++;
  let endA = a.length;
  let endB = b.length;
  while (endA > start && endB > start && a[endA - 1] === b[endB - 1]) {
    endA--;
    endB--;
  }
  const pairs = [];
  for (let i = 0; i < start; i++) pairs.push([i, i]);
  const n = endA - start;
  const m = endB - start;
  const inner = [];
  if (n && m) {
    const size = n + m;
    let line = new Int32Array(2 * size + 2);
    const steps = [];
    let work = 0;
    search: for (let d = 0; d <= size; d++) {
      work += d + 1;
      // Too different: all of it counts as changed.
      if (work > MOST_WORK / 100 && work * d > MOST_WORK) break;
      steps.push(line.slice(size - d, size + d + 2));
      for (let k = -d; k <= d; k += 2) {
        let x = k === -d || (k !== d && line[size + k - 1] < line[size + k + 1]) ? line[size + k + 1] : line[size + k - 1] + 1;
        while (x < n && x - k < m && a[start + x] === b[start + x - k]) x++;
        line[size + k] = x;
        if (x >= n && x - k >= m) {
          let at = [n, m];
          for (let e = d; e >= 0; e--) {
            const old = steps[e];
            const value = (i) => old[i + e] ?? 0;
            const diagonal = at[0] - at[1];
            const from = diagonal === -e || (diagonal !== e && value(diagonal - 1) < value(diagonal + 1)) ? diagonal + 1 : diagonal - 1;
            const px = e ? value(from) : 0;
            const py = e ? px - from : 0;
            while (at[0] > px && at[1] > py && at[0] > 0 && at[1] > 0 && a[start + at[0] - 1] === b[start + at[1] - 1]) {
              inner.push([start + at[0] - 1, start + at[1] - 1]);
              at = [at[0] - 1, at[1] - 1];
            }
            at = [px, py];
          }
          break search;
        }
      }
    }
  }
  pairs.push(...inner.reverse());
  for (let i = 0; endA + i < a.length; i++) pairs.push([endA + i, endB + i]);
  return pairs;
}

/** Rows of [line on the left, line on the right], -1 for none. */
function rows(a, b) {
  const all = [];
  let x = 0;
  let y = 0;
  for (const [i, j] of [...common(a, b), [a.length, b.length]]) {
    while (x < i || y < j) all.push([x < i ? x++ : -1, y < j ? y++ : -1, true]);
    if (i < a.length && j < b.length) all.push([x++, y++, false]);
  }
  return all;
}

const safe = (text) => text.replace(/[&<>"]/g, (c) => `&#${c.charCodeAt(0)};`);

/** The part of a line that differs is marked. */
function marked(line, other) {
  let from = 0;
  while (from < line.length && line[from] === other[from]) from++;
  let end = 0;
  while (end < line.length - from && end < other.length - from && line[line.length - 1 - end] === other[other.length - 1 - end]) end++;
  const to = line.length - end;
  if (from + end < 2 || from >= to) return safe(line);
  return `${safe(line.slice(0, from))}<b>${safe(line.slice(from, to))}</b>${safe(line.slice(to))}`;
}

function table(left, right) {
  const a = left.split(/\r?\n/);
  const b = right.split(/\r?\n/);
  const all = rows(a, b);
  const shown = new Uint8Array(all.length);
  all.forEach((r, i) => {
    if (r[2]) shown.fill(1, Math.max(0, i - NEAR), i + NEAR + 1);
  });
  const out = [];
  let hidden = 0;
  const gap = () => {
    if (hidden) out.push(`<tr class="gap"><td></td><td>⋯ ${hidden}</td><td></td><td></td></tr>`);
    hidden = 0;
  };
  for (const [i, [x, y, changed]] of all.entries()) {
    if (!shown[i] || out.length >= MOST_ROWS) {
      hidden++;
      continue;
    }
    gap();
    const pair = changed && x >= 0 && y >= 0;
    const side = (n, lines, other, kind) =>
      n < 0
        ? '<td class="none"></td><td class="none"></td>'
        : `<td class="n">${n + 1}</td><td${changed ? ` class="${kind}"` : ''}>${pair ? marked(lines[n], other) : safe(lines[n])}</td>`;
    out.push(`<tr>${side(x, a, b[y], 'old')}${side(y, b, a[x], 'new')}</tr>`);
  }
  gap();
  return { html: out.join(''), changes: all.filter((r) => r[2]).length };
}

const STYLE = `
body { padding: 0; }
header { display: flex; align-items: center; gap: 8px; padding: 8px 12px; border-bottom: 1px solid var(--vscode-panel-border); }
header span { flex: 1; color: var(--vscode-descriptionForeground); }
button { border: 0; border-radius: 6px; padding: 5px 12px; font: inherit; cursor: pointer;
  color: var(--vscode-button-secondaryForeground); background: var(--vscode-button-secondaryBackground); }
button.first { color: var(--vscode-button-foreground); background: var(--vscode-button-background); }
table { width: 100%; table-layout: fixed; border-collapse: collapse; font-family: var(--vscode-editor-font-family);
  font-size: var(--vscode-editor-font-size); line-height: 1.5; }
td { padding: 0 8px; vertical-align: top; white-space: pre-wrap; overflow-wrap: anywhere; }
col.n { width: 52px; }
.n { text-align: right; color: var(--vscode-editorLineNumber-foreground); }
.old { background: rgba(248, 81, 73, .16); } .old b { font-weight: normal; background: rgba(248, 81, 73, .38); }
.new { background: rgba(63, 185, 80, .16); } .new b { font-weight: normal; background: rgba(63, 185, 80, .38); }
.none { background: rgba(128, 128, 128, .08); }
.gap td { padding: 3px 8px; color: var(--vscode-descriptionForeground); background: rgba(128, 128, 128, .08); }`;

class Compare {
  constructor(host) {
    this.host = host;
    this.open = new Map();
  }

  async show(left, right, title, options = {}) {
    const { host } = this;
    [left, right] = [left, right].map((u) => (typeof u === 'string' ? t.Uri.parse(u) : u));
    for (const one of this.open.values()) {
      if (one.left.toString() === left.toString() && one.right.toString() === right.toString()) {
        await this.draw(one);
        one.api.reveal(undefined, !!options.background);
        return;
      }
    }
    const label = title || `${path.basename(left.path)} ↔ ${path.basename(right.path)}`;
    // Fails before a tab is there if a side cannot be read.
    await Promise.all([this.text(left), this.text(right)]);
    // There is one group of tabs: a comparison is only seen in front.
    const place = { viewColumn: 1, preserveFocus: !!options.background };
    const { page, api } = host.webviews.make({ id: 'anycode.compare', name: 'anyOS Studio', folder: __dirname, manifest: {} }, 'anycode.compare', label, place, { enableScripts: true, localResourceRoots: [] });
    const one = { left, right, page, api, document: await host.open(right) };
    this.open.set(page.id, one);
    page.received.event(({ run }) => {
      const button = one.buttons?.[run];
      if (button) host.report(host.execute(button.command, right, { groupId: 0 }));
    });
    const redraw = () => this.later(one);
    const mine = (uri) => [left, right].some((u) => u.toString() === uri.toString());
    const heard = [
      host.events.change.event(({ document }) => mine(document.uri) && redraw()),
    ];
    page.disposed.event(() => {
      for (const h of heard) h.dispose();
      clearTimeout(one.timer);
      this.open.delete(page.id);
      host.seen();
      host.events.tabs.fire({ opened: [], closed: [this.tab(one)], changed: [] });
    });
    page.changed.event(() => host.seen());
    await this.draw(one);
    host.seen();
    host.events.tabs.fire({ opened: [this.tab(one)], closed: [], changed: [] });
  }

  async text(uri) {
    const known = this.host.documents.get(uri.toString());
    if (known) return known.getText();
    try {
      return (await this.host.open(uri)).getText();
    } catch (error) {
      // A new file has nothing on its left side.
      if (error?.code === 'ENOENT' || error?.code === 'FileNotFound') return '';
      throw error;
    }
  }

  /** A file is different now. */
  touched(uri) {
    const name = uri.toString();
    for (const one of this.open.values()) if (one.left.toString() === name || one.right.toString() === name) this.later(one);
  }

  /** Editors for the right sides that can be seen. */
  editors() {
    return [...this.open.values()].filter((one) => one.page.visible).map((one) => new TextEditor(this.host, one.document));
  }

  /** The buttons may be others now. */
  refresh() {
    for (const one of this.open.values()) this.later(one);
  }

  later(one) {
    clearTimeout(one.timer);
    one.timer = setTimeout(() => this.host.report(this.draw(one)), 120);
  }

  async draw(one) {
    const [left, right] = await Promise.all([this.text(one.left), this.text(one.right)]);
    if (one.page.gone) return;
    one.buttons = this.host.views.titleButtons(one.right);
    const { html, changes } = table(left, right);
    const buttons = one.buttons.map((b, i) => `<button class="${i ? '' : 'first'}" data-run="${i}">${safe(b.title)}</button>`).join('');
    one.api.webview.html = `<!DOCTYPE html><html><head><meta charset="utf-8"><style>${STYLE}</style></head><body>
<header><span>${safe(decodeURIComponent(one.right.path))}${changes ? '' : ' ='}</span>${buttons}</header>
<table><colgroup><col class="n"><col><col class="n"><col></colgroup><tbody>${html}</tbody></table>
<script>const api = acquireVsCodeApi(); document.querySelectorAll('button').forEach((b) => b.addEventListener('click', () => api.postMessage({ run: Number(b.dataset.run) })));</script></body></html>`;
  }

  tab(one) {
    const { host } = this;
    return {
      label: one.api.title,
      input: new t.TabInputTextDiff(one.left, one.right),
      isActive: one.page.active,
      isDirty: false,
      isPinned: false,
      isPreview: false,
      get group() {
        return host.tabGroup?.();
      },
      page: one.page,
    };
  }

  tabs() {
    return [...this.open.values()].map((one) => this.tab(one));
  }
}

module.exports = { Compare, rows };
