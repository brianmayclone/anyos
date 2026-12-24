// Settings of extensions: their defaults, those of the user and of the project.
'use strict';
const fs = require('node:fs');
const path = require('node:path');

/** Reads JSON with comments and commas at the end of lists. */
function parse(text) {
  let out = '';
  for (const m of text.matchAll(/"(?:\\.|[^"\\])*"|\/\/[^\n]*|\/\*[\s\S]*?\*\/|[^"/]+|\//g)) {
    if (!/^\/[/*]/.test(m[0])) out += m[0];
  }
  // Text is matched first, so that a comma in it stays.
  out = out.replace(/("(?:\\.|[^"\\])*")|,(\s*[}\]])/g, (_, string, end) => string ?? end);
  return JSON.parse(out.replace(/^\uFEFF/, '') || '{}');
}

function read(file) {
  try {
    const value = parse(fs.readFileSync(file, 'utf8'));
    return value && typeof value === 'object' && !Array.isArray(value) ? value : {};
  } catch (error) {
    if (error.code !== 'ENOENT') console.error(`${file}: ${error.message}`);
    return {};
  }
}

/** Where the settings stand in a text: their names, values and commas. */
function members(text) {
  const all = [];
  let depth = 0;
  let open;
  let now;
  let last;
  for (const m of text.matchAll(/"(?:\\.|[^"\\])*"|\/\/[^\n]*|\/\*[\s\S]*?\*\/|[{}[\],:]|\s+|[^\s"{}[\],:/]+|\//g)) {
    const [piece] = m;
    if (/^(\s|\/[/*])/.test(piece)) continue;
    const end = m.index + piece.length;
    if ('{['.includes(piece)) depth++;
    if (depth === 1 && !now && piece[0] === '"') now = { name: JSON.parse(piece), start: m.index };
    else if (depth === 1 && now && piece === ':' && now.from === undefined) now.from = -1;
    else if (depth === 1 && (piece === ',' || piece === '}')) {
      if (now) all.push({ ...now, end: last, comma: piece === ',' ? m.index : undefined });
      now = undefined;
    } else if (now?.from === -1) now.from = m.index;
    if (depth === 1 && piece === '{' && open === undefined) open = end;
    if ('}]'.includes(piece)) depth--;
    last = end;
  }
  return { open, all };
}

/** Changes one setting in the text of a file. Comments and the order stay. */
function change(text, name, value) {
  const wanted = parse(text);
  if (!isObject(wanted)) throw new Error('no settings');
  if (value === undefined) delete wanted[name];
  else wanted[name] = value;
  const { open, all } = members(text);
  const at = all.findIndex((m) => m.name === name);
  const written = value === undefined ? '' : JSON.stringify(value, null, 2).replace(/\n/g, '\n  ');
  const line = `\n  ${JSON.stringify(name)}: ${written}`;
  let next = text;
  if (at >= 0 && value !== undefined) next = text.slice(0, all[at].from) + written + text.slice(all[at].end);
  else if (at >= 0) {
    const { start, end, comma } = all[at];
    const before = text.slice(0, start).replace(/\n[ \t]*$/, '');
    const above = comma === undefined ? all[at - 1]?.comma : undefined;
    next = (above === undefined ? before : before.slice(0, above) + before.slice(above + 1)) + text.slice(comma === undefined ? end : comma + 1);
  } else if (value !== undefined && all.length) {
    const { end, comma } = all.at(-1);
    next = comma === undefined ? `${text.slice(0, end)},${line}${text.slice(end)}` : text.slice(0, comma + 1) + line + text.slice(comma + 1);
  } else if (value !== undefined && open !== undefined) {
    const rest = text.slice(open);
    next = text.slice(0, open) + line + (/^\s*\n/.test(rest) ? '' : '\n') + rest;
  }
  try {
    if (JSON.stringify(parse(next)) === JSON.stringify(wanted)) return next;
  } catch {
    // Written anew below.
  }
  return JSON.stringify(wanted, null, 2) + '\n';
}

const isObject = (v) => v !== null && typeof v === 'object' && !Array.isArray(v);
const UNSAFE = new Set(['__proto__', 'constructor', 'prototype']);

/** {"a.b": 1} becomes {a: {b: 1}}. */
function nest(flat) {
  const out = {};
  for (const [key, value] of Object.entries(flat)) {
    // Settings for one language keep their name in brackets.
    const parts = key.startsWith('[') ? [key] : key.split('.');
    if (parts.some((p) => UNSAFE.has(p))) continue;
    let at = out;
    for (const part of parts.slice(0, -1)) at = isObject(at[part]) ? at[part] : (at[part] = {});
    const last = parts.at(-1);
    at[last] = isObject(value) && isObject(at[last]) ? merge(at[last], value) : value;
  }
  return out;
}

function merge(a, b) {
  const out = { ...a };
  for (const [k, v] of Object.entries(b)) {
    if (!UNSAFE.has(k)) out[k] = isObject(v) && isObject(out[k]) ? merge(out[k], v) : v;
  }
  return out;
}

const walk = (tree, name) => (name ? name.split('.').reduce((at, p) => (isObject(at) ? at[p] : undefined), tree) : tree);
const copy = (v) => (v !== null && typeof v === 'object' ? structuredClone(v) : v);

class Settings {
  constructor(userFile, projectFile) {
    this.files = { user: userFile, project: projectFile };
    this.flat = { defaults: { ...COMMON }, user: {}, project: {} };
    this.load();
  }

  contribute(configuration) {
    for (const part of [configuration ?? []].flat()) {
      for (const [name, about] of Object.entries(part?.properties ?? {})) {
        this.flat.defaults[name] = about.default !== undefined ? about.default : EMPTY[[about.type].flat()[0]];
      }
    }
    this.trees = null;
  }

  override(defaults) {
    for (const [name, value] of Object.entries(defaults ?? {})) {
      const before = this.flat.defaults[name];
      this.flat.defaults[name] = isObject(value) && isObject(before) ? { ...before, ...value } : value;
    }
    this.trees = null;
  }

  /** Returns the names that changed. */
  load() {
    const before = { ...this.flat.user, ...this.flat.project };
    this.flat.user = read(this.files.user);
    this.flat.project = this.files.project ? read(this.files.project) : {};
    this.trees = null;
    const after = { ...this.flat.user, ...this.flat.project };
    const names = new Set([...Object.keys(before), ...Object.keys(after)]);
    return [...names].filter((n) => JSON.stringify(before[n]) !== JSON.stringify(after[n]));
  }

  tree(language) {
    this.trees ??= Object.fromEntries(Object.entries(this.flat).map(([k, v]) => [k, nest(v)]));
    const { defaults, user, project } = this.trees;
    let all = merge(merge(defaults, user), project);
    if (language) {
      for (const layer of [defaults, user, project]) {
        for (const [key, value] of Object.entries(layer)) {
          if (key.startsWith('[') && key.includes(`[${language}]`) && isObject(value)) all = merge(all, nest(value));
        }
      }
    }
    return all;
  }

  section(section, language, changed) {
    const settings = this;
    const full = (name) => [section, name].filter(Boolean).join('.');
    const own = walk(this.tree(language), section);
    const api = {
      get(name, fallback) {
        const value = walk(settings.tree(language), full(name));
        return value === undefined ? fallback : copy(value);
      },
      has: (name) => walk(settings.tree(language), full(name)) !== undefined,
      inspect(name) {
        settings.tree();
        const at = (layer) => copy(walk(settings.trees[layer], full(name)));
        const [defaultValue, globalValue, workspaceValue] = ['defaults', 'user', 'project'].map(at);
        if (defaultValue === undefined && globalValue === undefined && workspaceValue === undefined) return undefined;
        return { key: full(name), defaultValue, globalValue, workspaceValue };
      },
      async update(name, value, target) {
        const user = target === true || target === 1 || !settings.files.project;
        const file = user ? settings.files.user : settings.files.project;
        let text = '';
        try {
          text = fs.readFileSync(file, 'utf8');
        } catch (error) {
          if (error.code !== 'ENOENT') throw error;
        }
        let next;
        try {
          next = change(text, full(name), value);
        } catch (error) {
          // Writing it anew would lose what the user has set.
          throw new Error(`${file} has a mistake and was not changed: ${error.message}`);
        }
        if (next !== text) {
          fs.mkdirSync(path.dirname(file), { recursive: true });
          fs.writeFileSync(file, next);
        }
        changed(settings.load());
      },
    };
    // The values can also be read like fields.
    return Object.freeze({ ...(isObject(own) ? copy(own) : {}), ...api });
  }
}

const EMPTY = { boolean: false, string: '', number: 0, integer: 0, array: [], object: {}, null: null };
const COMMON = {
  'editor.tabSize': 4,
  'editor.insertSpaces': true,
  'editor.formatOnSave': false,
  'editor.fontSize': 14,
  'editor.fontFamily': 'monospace',
  'editor.wordWrap': 'off',
  'editor.codeActionsOnSave': {},
  'editor.quickSuggestions': { other: 'on', comments: 'off', strings: 'off' },
  'files.eol': '\n',
  'files.encoding': 'utf8',
  'files.exclude': { '**/.git': true },
  'files.watcherExclude': {},
  'files.associations': {},
  'files.trimTrailingWhitespace': false,
  'files.insertFinalNewline': false,
  'files.autoSave': 'off',
  'search.exclude': { '**/node_modules': true },
  'telemetry.telemetryLevel': 'off',
  'telemetry.enableTelemetry': false,
  'http.proxy': '',
  'http.proxyStrictSSL': true,
  'workbench.colorTheme': 'anyOS Studio',
  'terminal.integrated.env.linux': {},
  'terminal.integrated.defaultProfile.linux': 'bash',
  'git.enabled': true,
  'git.path': null,
};

module.exports = { Settings, change, parse };
