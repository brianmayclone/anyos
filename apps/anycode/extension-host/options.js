// The settings of extensions as a form. The other end is
// `ui/extension_settings.rs`.
'use strict';

const LONGEST = 600;

/** Names are written like camelCase words: "a.showLineNumber" is "Show Line Number". */
function titled(name) {
  const parts = name.split('.');
  return (parts.length > 1 ? parts.slice(1) : parts)
    .map((part) =>
      part
        .replace(/[-_]+/g, ' ')
        .replace(/([a-z\d])([A-Z])/g, '$1 $2')
        .replace(/([A-Z]+)([A-Z][a-z]{2,})/g, '$1 $2')
        .replace(/(^|\s)([a-z])/g, (_, gap, letter) => gap + letter.toUpperCase())
        .trim(),
    )
    .join(': ');
}

/** Descriptions can be Markdown. */
function plain(text) {
  const all = String(text ?? '')
    .replace(/<[^>\n]+>/g, '')
    .replace(/!?\[([^\]]*)\]\([^)]*\)/g, '$1')
    .replace(/`#([\w.\-]+)#`|#([\w\-]+(?:\.[\w\-]+)+)#/g, (_, a, b) => `"${titled(a ?? b)}"`)
    .replace(/\*\*|__|`+/g, '')
    .replace(/\s+/g, ' ')
    .trim();
  return all.length > LONGEST ? all.slice(0, LONGEST) + '…' : all;
}

const simple = (v) => ['string', 'number', 'boolean'].includes(typeof v) || v === null;

/** How a setting is shown. "file" stands for values that only the file can hold. */
function kindOf(about) {
  if (Array.isArray(about.enum) && about.enum.length && about.enum.every(simple)) return 'choice';
  const types = [about.type ?? []].flat().filter((x) => x !== 'null');
  if (types.length !== 1) return 'file';
  if (types[0] === 'boolean') return 'toggle';
  if (types[0] === 'string') return about.editPresentation === 'multilineText' ? 'area' : 'text';
  if (types[0] === 'number' || types[0] === 'integer') return 'number';
  if (types[0] === 'array' && about.items?.type === 'string' && !about.items.enum) return 'lines';
  return 'file';
}

/** The value for what the user wrote, or what is wrong with it. */
function understood(kind, about, text) {
  if (kind === 'lines') return { value: text.split('\n').map((l) => l.trim()).filter(Boolean) };
  if (kind === 'number') {
    const value = Number(text.trim().replace(',', '.'));
    const whole = [about.type].flat().includes('integer');
    if (!text.trim() || !Number.isFinite(value)) return { error: 'number' };
    if (whole && !Number.isInteger(value)) return { error: 'whole' };
    if (value < about.minimum) return { error: 'least', limit: about.minimum };
    if (value > about.maximum) return { error: 'most', limit: about.maximum };
    return { value };
  }
  if (text.length < about.minLength) return { error: 'short', limit: about.minLength };
  if (text.length > about.maxLength) return { error: 'long', limit: about.maxLength };
  if (about.pattern) {
    let good = true;
    try {
      good = new RegExp(about.pattern, 'u').test(text);
    } catch {
      // A pattern that is wrong itself forbids nothing.
    }
    if (!good) return { error: 'pattern', message: plain(about.patternErrorMessage) };
  }
  return { value: text };
}

class Options {
  constructor(host) {
    this.host = host;
    this.open = false;
  }

  listen(on) {
    on('anycode/settingsList', () => {
      this.open = true;
      this.host.connection.notify('anycode/settingsList', { extensions: this.list() });
    });
    on('anycode/settingsClose', () => (this.open = false));
    on('anycode/settingSet', (change) => this.set(change));
  }

  /** [name, what the extension says about it] of all settings. */
  parts(extension) {
    const parts = [extension.manifest.contributes?.configuration ?? []].flat();
    return parts.filter((p) => p?.properties && typeof p.properties === 'object');
  }

  about(name) {
    for (const extension of this.host.extensions) {
      for (const part of this.parts(extension)) if (Object.hasOwn(part.properties, name)) return part.properties[name];
    }
    return undefined;
  }

  list() {
    const order = (about) => (Number.isFinite(about.order) ? about.order : Infinity);
    const sorted = (all, of) =>
      all.map((x, i) => [x, i]).sort((a, b) => (order(of(a[0])) === order(of(b[0])) ? a[1] - b[1] : order(of(a[0])) - order(of(b[0])))).map((x) => x[0]);
    return this.host.extensions
      .map((extension) => ({
        id: extension.id,
        title: String(extension.manifest.displayName || extension.manifest.name),
        groups: sorted(this.parts(extension), (p) => p)
          .map((part) => ({
            title: String(part.title ?? ''),
            items: sorted(Object.entries(part.properties), (e) => e[1] ?? {})
              .filter(([, about]) => about && typeof about === 'object')
              .map(([name, about]) => this.item(name, about))
              // Old names are only of interest to those who use them.
              .filter((item) => item.changed || !item.old),
          }))
          .filter((group) => group.items.length),
      }))
      .filter((extension) => extension.groups.length)
      .sort((a, b) => a.title.localeCompare(b.title));
  }

  item(name, about) {
    const kind = kindOf(about);
    const known = this.host.settings.section('').inspect(name) ?? {};
    const value = known.globalValue !== undefined ? known.globalValue : known.defaultValue;
    const item = {
      key: name,
      title: titled(name),
      about: plain(about.markdownDescription ?? about.description),
      kind,
      changed: known.globalValue !== undefined,
      project: known.workspaceValue !== undefined,
      old: !!(about.deprecationMessage ?? about.markdownDeprecationMessage),
    };
    if (kind === 'toggle') item.on = value === true;
    else if (kind === 'choice') {
      item.at = about.enum.indexOf(value);
      item.choices = about.enum.map((v, i) => String(about.enumItemLabels?.[i] || (v === null ? '-' : v)));
      item.notes = about.enum.map((_, i) => plain(about.markdownEnumDescriptions?.[i] ?? about.enumDescriptions?.[i]));
    } else if (kind === 'lines') item.text = Array.isArray(value) ? value.join('\n') : '';
    else if (kind !== 'file') item.text = value === null || value === undefined ? '' : String(value);
    return item;
  }

  tell(name, more) {
    const about = this.about(name);
    if (about) this.host.connection.notify('anycode/settingState', { ...this.item(name, about), ...more });
  }

  /** `names` have changed, here or in the file. */
  changed(names) {
    if (this.open) for (const name of names) this.tell(name);
  }

  async set({ key, on, at, text, reset, edit }) {
    const about = this.about(key);
    if (!about) return;
    const kind = kindOf(about);
    let found;
    if (reset) found = { value: undefined };
    else if (edit) found = { value: this.host.settings.section('').inspect(key)?.globalValue ?? about.default ?? this.host.settings.section('').get(key) ?? null };
    else if (kind === 'toggle') found = { value: on === true };
    else if (kind === 'choice') found = at in about.enum ? { value: about.enum[at] } : {};
    else if (kind === 'file') return;
    else if (!text && [about.type].flat().includes('null')) found = { value: undefined };
    else found = understood(kind, about, String(text ?? ''));
    if (found.error) return this.tell(key, { error: found.error, limit: found.limit, message: found.message });
    if (!('value' in found)) return;
    try {
      await this.host.configuration('').update(key, found.value, true);
      // What was written may be what was there, and then nothing changes.
      this.tell(key);
      if (edit) this.host.connection.notify('anycode/settings', { file: true });
    } catch (error) {
      this.host.log(String(error?.message ?? error));
      this.tell(key, { error: 'file' });
    }
  }
}

module.exports = { Options, titled, plain, kindOf, understood };
