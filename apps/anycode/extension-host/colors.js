// Colour themes and grammars of extensions. The grammars run in two libraries
// under the MIT licence that catalog.js loads together with the first
// extension that needs them.
'use strict';
const fs = require('node:fs');
const path = require('node:path');
const { parse } = require('./settings.js');

/** What anyOS Studio uses without a theme, as rules for the grammars. */
const OWN = {
  dark: { text: '#e6e6e6', keyword: '#c9a3ff', type: '#75d4cb', builtin: '#ffcc83', string: '#aede91', comment: '#86a395', number: '#ffac7f', operator: '#92c7f5' },
  light: { text: '#1d1d1f', keyword: '#7d329c', type: '#086f83', builtin: '#965315', string: '#9b401f', comment: '#4f785b', number: '#2255b8', operator: '#4a5e75' },
};
/** One scope that stands for each kind of the simple colouring. */
const KINDS = {
  keyword: ['keyword.control', 'keyword', 'storage.type', 'storage'],
  type: ['entity.name.type', 'support.type', 'support.class', 'entity.name.class'],
  builtin: ['support.function', 'entity.name.function'],
  string: ['string.quoted.double', 'string'],
  comment: ['comment.line', 'comment'],
  number: ['constant.numeric', 'constant'],
  operator: ['keyword.operator', 'punctuation'],
};
const PLACES = {
  background: ['editor.background'],
  text: ['editor.foreground', 'foreground'],
  selection: ['editor.selectionBackground'],
  line: ['editor.lineHighlightBackground'],
  numbers: ['editorLineNumber.foreground'],
};
/** Larger files keep the simple colouring. */
const MOST_LINES = 20000;
const LONGEST = 4000;

/** #rgb, #rgba, #rrggbb or #rrggbbaa as 0xAARRGGBB. */
function argb(color) {
  let hex = /^#([0-9a-f]{3,8})$/i.exec(color ?? '')?.[1];
  if (!hex) return 0;
  if (hex.length < 6) hex = [...hex].map((c) => c + c).join('');
  const alpha = hex.length === 8 ? hex.slice(6) : 'ff';
  return parseInt(alpha + hex.slice(0, 6), 16) || 0;
}

/** Colours over the background. The editor draws without transparency. */
function solid(color, below) {
  const top = argb(color);
  const alpha = top >>> 24;
  if (!top || alpha === 255) return top;
  const mix = (shift) => Math.round((((top >>> shift) & 255) * alpha + ((below >>> shift) & 255) * (255 - alpha)) / 255);
  return (0xff000000 | (mix(16) << 16) | (mix(8) << 8) | mix(0)) >>> 0;
}

function own(dark) {
  const c = OWN[dark ? 'dark' : 'light'];
  const rule = (scope, foreground) => ({ scope, settings: { foreground } });
  return [
    { settings: { foreground: c.text } },
    rule(['keyword', 'storage', 'constant.language', 'entity.name.tag', 'variable.language'], c.keyword),
    rule(['entity.name.type', 'entity.name.class', 'support.type', 'support.class', 'entity.name.namespace', 'entity.other.attribute-name'], c.type),
    rule(['entity.name.function', 'support.function', 'entity.name.section', 'markup.heading'], c.builtin),
    rule(['string', 'markup.inline.raw'], c.string),
    rule(['comment', 'punctuation.definition.comment'], c.comment),
    rule(['constant.numeric', 'constant.character', 'markup.underline.link'], c.number),
    rule(['keyword.operator', 'punctuation.accessor'], c.operator),
  ];
}

class Colors {
  constructor(host) {
    this.host = host;
    this.states = new Map();
    this.theme = null;
    this.busy = false;
  }

  get themes() {
    return this.host.extensions.flatMap((e) =>
      (e.manifest.contributes?.themes ?? []).map((theme) => ({
        name: theme.id ?? theme.label,
        label: theme.label ?? theme.id,
        from: e.name,
        dark: !['vs', 'hc-light'].includes(theme.uiTheme),
        file: path.join(e.folder, theme.path ?? ''),
      })),
    );
  }

  get grammars() {
    return this.host.extensions.flatMap((e) =>
      (e.manifest.contributes?.grammars ?? [])
        .filter((g) => g.scopeName && g.path)
        .map((g) => ({ ...g, file: path.join(e.folder, g.path) })),
    );
  }

  start() {
    try {
      const engine = path.join(this.host.home, 'engine');
      this.textmate = require(path.join(engine, 'vscode-textmate', 'release', 'main.js'));
      const oniguruma = require(path.join(engine, 'vscode-oniguruma', 'release', 'main.js'));
      const wasm = fs.readFileSync(path.join(engine, 'vscode-oniguruma', 'release', 'onig.wasm'));
      this.onig = oniguruma.loadWASM(wasm).then(() => ({
        createOnigScanner: (sources) => new oniguruma.OnigScanner(sources),
        createOnigString: (text) => new oniguruma.OnigString(text),
      }));
    } catch (error) {
      if (this.grammars.length) this.host.log(`Grammars are not used: ${error.message}`);
      this.textmate = null;
    }
    this.choose();
  }

  /** Reads a theme with all that it builds on. */
  read(file, depth = 0) {
    if (depth > 8) throw new Error('The theme includes itself');
    const data = parse(fs.readFileSync(file, 'utf8'));
    const below = data.include ? this.read(path.join(path.dirname(file), data.include), depth + 1) : { colors: {}, rules: [] };
    let rules = data.tokenColors ?? [];
    if (typeof rules === 'string') rules = this.plist(path.join(path.dirname(file), rules));
    return { colors: { ...below.colors, ...data.colors }, rules: [...below.rules, ...rules] };
  }

  plist(file) {
    const text = fs.readFileSync(file, 'utf8');
    if (!text.trimStart().startsWith('<')) return parse(text).settings ?? [];
    return this.textmate?.parseRawGrammar(text, `${file}.plist`).settings ?? [];
  }

  /** Uses the theme of the settings. */
  choose() {
    const wanted = this.host.settings.section('workbench').get('colorTheme');
    const found = this.themes.find((x) => x.name === wanted || x.label === wanted);
    this.theme = null;
    if (found) {
      try {
        const { colors, rules } = this.read(found.file);
        this.theme = { dark: found.dark, colors, rules };
      } catch (error) {
        this.host.log(`${found.label}: ${error.message}`);
      }
    }
    const before = this.host.shownDark;
    this.host.shownDark = this.theme?.dark ?? this.host.dark;
    if (before !== undefined) this.host.events.theme.fire({ kind: this.host.shownDark ? 2 : 1 });
    this.host.connection.notify('anycode/theme', this.palette());
    this.registry?.dispose();
    this.registry = this.textmate && this.grammars.length ? this.open() : null;
    this.states.clear();
    for (const document of this.host.documents.values()) this.opened(document);
  }

  /** Colours for the editor itself and for files without a grammar. */
  palette() {
    if (!this.theme) return { editor: null, kinds: null, colors: null };
    const { colors, rules, dark } = this.theme;
    const first = rules.find((r) => !r.scope && r.settings);
    const c = { ...colors };
    c['editor.background'] ??= first?.settings.background ?? (dark ? '#1e1e1e' : '#ffffff');
    c['editor.foreground'] ??= first?.settings.foreground ?? c.foreground ?? OWN[dark ? 'dark' : 'light'].text;
    const below = argb(c['editor.background']);
    const editor = {};
    for (const [place, names] of Object.entries(PLACES)) {
      editor[place] = solid(names.map((n) => c[n]).find(Boolean), below);
    }
    // Some themes leave these to the editor. They have to suit the background.
    const between = (part) => solid(`${this.hex(editor.text)}${part}`, below);
    editor.line ||= between('12');
    editor.selection ||= between('40');
    editor.numbers ||= between('80');
    const kinds = {};
    for (const [kind, scopes] of Object.entries(KINDS)) {
      kinds[kind] = scopes.map((s) => solid(this.color(rules, s), below)).find(Boolean) || editor.text;
    }
    return { editor, kinds, colors: c, dark };
  }

  hex(color) {
    return `#${(color & 0xffffff).toString(16).padStart(6, '0')}`;
  }

  /** The last of the most exact rules wins. */
  color(rules, wanted) {
    let best = -1;
    let color;
    for (const { scope, settings } of rules) {
      if (!settings?.foreground) continue;
      for (const one of [scope ?? []].flat().flatMap((s) => s.split(',')).map((s) => s.trim())) {
        if ((wanted === one || wanted.startsWith(`${one}.`)) && one.length >= best) {
          best = one.length;
          color = settings.foreground;
        }
      }
    }
    return color;
  }

  open() {
    const { textmate, grammars } = this;
    const text = this.theme && (this.theme.colors['editor.foreground'] ?? this.theme.colors.foreground);
    const settings = this.theme ? [...(text ? [{ settings: { foreground: text } }] : []), ...this.theme.rules] : own(this.host.dark);
    return new textmate.Registry({
      theme: { name: 'anyOS Studio', settings },
      onigLib: this.onig,
      loadGrammar: async (scope) => {
        const found = grammars.find((g) => g.scopeName === scope);
        return found ? textmate.parseRawGrammar(await fs.promises.readFile(found.file, 'utf8'), found.file) : null;
      },
      getInjections: (scope) => grammars.filter((g) => g.injectTo?.includes(scope)).map((g) => g.scopeName),
    });
  }

  async opened(document) {
    if (!this.registry || document.uri.scheme !== 'file' || document.lineCount > MOST_LINES) return;
    const known = this.grammars.find((g) => g.language === document.languageId);
    if (!known) return;
    const { registry } = this;
    const state = { document, rows: [], shown: [], dirty: 0 };
    this.states.set(document, state);
    try {
      state.grammar = await registry.loadGrammar(known.scopeName);
    } catch (error) {
      this.host.log(`${path.basename(known.file)}: ${error.message}`);
    }
    if (this.registry !== registry || !state.grammar) return void this.states.delete(document);
    this.run();
  }

  changed(document, [change]) {
    const state = this.states.get(document);
    if (!state || !change) return;
    const { start, end } = change.range;
    const fresh = change.text.split(/\r\n|\r|\n/).length;
    // Rows below keep their colours and are checked against the new ones.
    state.rows.splice(start.line, end.line - start.line + 1, ...Array(fresh).fill(null));
    state.dirty = Math.min(state.dirty, start.line);
    state.until = Math.max(start.line + fresh, state.until ?? 0);
    this.run();
  }

  closed(document) {
    this.states.delete(document);
  }

  /** Works in short steps so that questions of anyOS Studio are answered. */
  run() {
    if (this.busy) return;
    this.busy = true;
    setImmediate(async () => {
      try {
        let more = false;
        // What the user looks at comes first.
        const all = [...this.states.values()].sort((a) => (a.document === this.host.editor?.document ? -1 : 1));
        for (const state of all) {
          if (!state.grammar) continue;
          this.step(state);
          await this.show(state);
          if (state.dirty < state.document.lineCount || state.again) {
            more = true;
            break;
          }
        }
        this.busy = false;
        if (more) this.run();
      } catch (error) {
        this.busy = false;
        this.host.log(error.message);
      }
    });
  }

  step(state) {
    const { document, grammar, rows } = state;
    const { INITIAL } = this.textmate;
    const end = performance.now() + 25;
    const count = document.lineCount;
    const lines = document.text.split(/\r\n|\r|\n/);
    while (state.dirty < count && performance.now() < end) {
      const at = state.dirty++;
      const before = at ? rows[at - 1].stack : INITIAL;
      const line = lines[at];
      let stack = before;
      let colors = [];
      if (line.length <= LONGEST) {
        const result = grammar.tokenizeLine2(line, before, 200);
        stack = result.ruleStack;
        colors = this.colors(line, result.tokens);
      }
      const old = rows[at];
      const same = old && old.stack.equals(stack) && String(old.colors) === String(colors);
      if (!same) rows[at] = { stack, colors };
      // From here on nothing has changed.
      if (old && at >= (state.until ?? count) && old.stack.equals(stack) && rows.length === count) {
        state.dirty = count;
      }
    }
    if (state.dirty >= count) state.until = 0;
  }

  /** Pairs of an end, counted in bytes, and a colour. */
  colors(line, tokens) {
    const map = (this.map ??= new Map()).get(this.registry) ?? this.registry.getColorMap().map((c) => argb(c));
    if (!this.map.has(this.registry)) this.map = new Map([[this.registry, map]]);
    const plain = /^[\x00-\x7f]*$/.test(line);
    const out = [];
    let bytes = 0;
    for (let i = 0; i < tokens.length; i += 2) {
      const from = tokens[i];
      const to = tokens[i + 2] ?? line.length;
      bytes += plain ? to - from : Buffer.byteLength(line.slice(from, to));
      const color = map[(tokens[i + 1] & 0xff8000) >>> 15] ?? 0;
      if (out.length && out.at(-1) === color) out[out.length - 2] = bytes;
      else out.push(bytes, color);
    }
    return out;
  }

  /** Sends the rows between the first and the last that differ. */
  async show(state) {
    const { document, shown } = state;
    const rows = state.rows.slice(0, state.dirty >= document.lineCount ? undefined : state.dirty);
    if (rows.includes(null)) return;
    let first = 0;
    while (first < rows.length && first < shown.length && rows[first] === shown[first]) first++;
    let tail = 0;
    const most = Math.min(rows.length, shown.length) - first;
    while (tail < most && rows[rows.length - 1 - tail] === shown[shown.length - 1 - tail]) tail++;
    // The first message replaces whatever the editor had before.
    const gone = shown.length ? shown.length - first - tail : 0xffffffff;
    const lines = rows.slice(first, rows.length - tail).map((r) => r.colors);
    state.again = false;
    if (!lines.length && (!gone || !shown.length)) return;
    const { version } = document;
    const taken = await this.host.connection.request('anycode/colors', { uri: document.uri.toString(), version, first, gone, lines });
    if (taken) state.shown = rows;
    // The user typed meanwhile. The next text brings the rest.
    else state.again = document.version !== version;
  }

  /** Lets the user choose. */
  async pick() {
    const { themes, host } = this;
    const now = host.settings.section('workbench').get('colorTheme');
    const items = [
      { label: 'anyOS Studio', detail: '', picked: !this.theme },
      ...themes.map((x) => ({ label: x.label, detail: x.from === x.label ? '' : x.from, picked: x.name === now || x.label === now })),
    ];
    const [chosen] = (await host.connection.request('anycode/pick', { title: 'theme', many: false, items })) ?? [];
    if (chosen === undefined) return;
    const names = (changed) => host.settingsChanged(changed);
    await host.settings.section('workbench', undefined, names).update('colorTheme', chosen ? themes[chosen - 1].name : undefined, true);
  }
}

module.exports = { Colors };
