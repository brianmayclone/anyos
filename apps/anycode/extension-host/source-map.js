'use strict';
// Which line of the written source belongs to a line that runs.
const fs = require('node:fs');
const path = require('node:path');
const { fileURLToPath } = require('node:url');

const DIGITS = new Map([...'ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/'].map((c, i) => [c, i]));

/** Entries [line, column, source, original line, original column], in the order of the running text. */
function decode(text) {
  const entries = [];
  let [source, line, column] = [0, 0, 0];
  text.split(';').forEach((row, at) => {
    let own = 0;
    for (const part of row.split(',')) {
      const values = [];
      let [value, shift] = [0, 0];
      for (const c of part) {
        const digit = DIGITS.get(c);
        if (digit === undefined) return;
        value += (digit & 31) * 2 ** shift;
        shift += 5;
        if (digit & 32) continue;
        values.push(value % 2 ? -Math.floor(value / 2) : value / 2);
        [value, shift] = [0, 0];
      }
      if (!values.length) continue;
      own += values[0];
      if (values.length < 4) continue;
      source += values[1];
      line += values[2];
      column += values[3];
      entries.push([at, own, source, line, column]);
    }
  });
  return entries;
}

class SourceMap {
  constructor(text, folder) {
    const map = JSON.parse(text.replace(/^\)\]\}'[^\n]*\n/, ''));
    this.entries = decode(map.mappings ?? '');
    this.entries.sort((a, b) => a[0] - b[0] || a[1] - b[1]);
    this.sources = (map.sources ?? []).map((name) => {
      const whole = `${map.sourceRoot ? `${map.sourceRoot.replace(/\/$/, '')}/` : ''}${name}`;
      if (whole.startsWith('file:')) return fileURLToPath(whole);
      return /^[a-z][a-z\d+.-]+:/i.test(whole) ? undefined : path.resolve(folder, whole);
    });
  }

  /** The map a script names, undefined without a usable one. */
  static of(script, address) {
    try {
      const data = /^data:[^,]*?(;base64)?,(.*)$/s.exec(address);
      if (data) return new SourceMap(data[1] ? Buffer.from(data[2], 'base64').toString() : decodeURIComponent(data[2]), path.dirname(script));
      const file = address.startsWith('file:') ? fileURLToPath(address) : path.resolve(path.dirname(script), decodeURIComponent(address));
      return new SourceMap(fs.readFileSync(file, 'utf8'), path.dirname(file));
    } catch {
      return undefined;
    }
  }

  /** File and line in the source for a place in the running text. */
  original(line, column) {
    let [low, high] = [0, this.entries.length];
    while (low < high) {
      const middle = (low + high) >> 1;
      const e = this.entries[middle];
      if (e[0] < line || (e[0] === line && e[1] <= column)) low = middle + 1;
      else high = middle;
    }
    // The start of a line may come before its first entry.
    const near = [this.entries[low - 1], this.entries[low]].find((e) => e?.[0] === line);
    return near && this.sources[near[2]] ? { path: this.sources[near[2]], line: near[3], column: near[4] } : undefined;
  }

  /** The place in the running text for a line of a source, or for the next line that has one. */
  generated(file, line) {
    const source = this.sources.indexOf(file);
    let best;
    if (source < 0) return undefined;
    for (const e of this.entries) {
      if (e[2] === source && e[3] >= line && (!best || e[3] < best[3])) best = e;
    }
    return best && { line: best[0], column: best[1], original: best[3] };
  }
}

module.exports = { SourceMap };
