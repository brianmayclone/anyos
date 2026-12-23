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
        const all = read(file);
        if (value === undefined) delete all[full(name)];
        else all[full(name)] = value;
        await fs.promises.mkdir(path.dirname(file), { recursive: true });
        await fs.promises.writeFile(file, JSON.stringify(all, null, 2) + '\n');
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
  'workbench.colorTheme': 'anyCode',
  'terminal.integrated.env.linux': {},
  'terminal.integrated.defaultProfile.linux': 'bash',
  'git.enabled': true,
  'git.path': null,
};

module.exports = { Settings, parse };
