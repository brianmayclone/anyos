// Finds, installs and removes extensions. Everything comes from the open
// catalogue open-vsx.org or from a file of the user.
//   node catalog.js <folder> search <words>
//   node catalog.js <folder> list
//   node catalog.js <folder> install <publisher.name>... | <file.vsix>
//   node catalog.js <folder> remove <publisher.name>
// Prints one line of JSON for each message.
'use strict';
const crypto = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const zlib = require('node:zlib');

const CATALOG = 'https://open-vsx.org';
const PLATFORM = process.arch === 'arm64' ? 'linux-arm64' : 'linux-x64';
const NAME = /^[A-Za-z0-9][\w-]*\.[A-Za-z0-9][\w.-]*$/;
const MOST = 1024 * 1024 * 1024;

const say = (message) => process.stdout.write(JSON.stringify(message) + '\n');

/** Lists a folder before it empties it. Not every system can do both at once. */
function clear(folder) {
  const kind = fs.lstatSync(folder, { throwIfNoEntry: false });
  if (!kind) return;
  if (!kind.isDirectory()) return fs.unlinkSync(folder);
  for (const name of fs.readdirSync(folder)) clear(path.join(folder, name));
  fs.rmdirSync(folder);
}

/** In pieces. Some versions of the environment refuse more than 256 MB at once. */
function write(file, data, mode) {
  const out = fs.openSync(file, 'w', mode);
  try {
    for (let at = 0; at < data.length; ) at += fs.writeSync(out, data, at, Math.min(data.length - at, 32 << 20));
  } finally {
    fs.closeSync(out);
  }
}

/** The folders of all installed extensions with what they say about themselves. */
function installed(home) {
  const base = path.join(home, 'extensions');
  let names;
  try {
    names = fs.readdirSync(base);
  } catch {
    return [];
  }
  return names
    .filter((n) => NAME.test(n))
    .sort()
    .flatMap((name) => {
      const folder = path.join(base, name);
      try {
        return [{ folder, manifest: JSON.parse(fs.readFileSync(path.join(folder, 'package.json'), 'utf8')) }];
      } catch {
        return [];
      }
    });
}

async function get(url) {
  if (!url.startsWith('https://')) throw new Error('Only secure addresses are used');
  const ask = () => fetch(url, { signal: AbortSignal.timeout(300000) });
  // Unpacking can take longer than a connection stays open.
  const answer = await ask().catch(ask);
  if (answer.status === 404) throw Object.assign(new Error('This extension does not exist in the catalogue'), { absent: true });
  if (!answer.ok) throw new Error(`The catalogue answered with ${answer.status}`);
  return answer;
}

async function download(url, progress) {
  const answer = await get(url);
  const total = Number(answer.headers.get('content-length')) || 0;
  const parts = [];
  let size = 0;
  for await (const part of answer.body) {
    parts.push(part);
    size += part.length;
    if (size > MOST) throw new Error('The file is too large');
    progress(size, Math.max(total, size));
  }
  return Buffer.concat(parts);
}

/** The files of a ZIP archive. */
function* entries(zip) {
  let end = zip.length - 22;
  while (end >= 0 && zip.readUInt32LE(end) !== 0x06054b50) end--;
  if (end < 0) throw new Error('This is not an extension file');
  let count = zip.readUInt16LE(end + 10);
  let at = zip.readUInt32LE(end + 16);
  if (count === 0xffff || at === 0xffffffff) {
    const locator = end - 20;
    if (locator < 0 || zip.readUInt32LE(locator) !== 0x07064b50) throw new Error('The archive is damaged');
    const record = Number(zip.readBigUInt64LE(locator + 8));
    count = Number(zip.readBigUInt64LE(record + 32));
    at = Number(zip.readBigUInt64LE(record + 48));
  }
  let total = 0;
  for (let i = 0; i < count; i++) {
    if (zip.readUInt32LE(at) !== 0x02014b50) throw new Error('The archive is damaged');
    const method = zip.readUInt16LE(at + 10);
    const checksum = zip.readUInt32LE(at + 16);
    const packed = zip.readUInt32LE(at + 20);
    const size = zip.readUInt32LE(at + 24);
    const lengths = [28, 30, 32].map((o) => zip.readUInt16LE(at + o));
    const mode = zip.readUInt8(at + 5) === 3 ? zip.readUInt32LE(at + 38) >>> 16 : 0;
    const start = zip.readUInt32LE(at + 42);
    const name = zip.toString('utf8', at + 46, at + 46 + lengths[0]);
    at += 46 + lengths[0] + lengths[1] + lengths[2];
    total += size;
    if (total > 4 * MOST) throw new Error('The extension is too large');
    yield {
      name,
      size,
      mode,
      read() {
        const data = start + 30 + zip.readUInt16LE(start + 26) + zip.readUInt16LE(start + 28);
        const raw = zip.subarray(data, data + packed);
        if (method !== 0 && method !== 8) throw new Error('The archive uses an unknown compression');
        const out = method === 8 ? zlib.inflateRawSync(raw, { maxOutputLength: size + 1 }) : raw;
        if (out.length !== size || zlib.crc32(out) !== checksum) throw new Error('The archive is damaged');
        return out;
      },
    };
  }
}

/** Puts an archive in its place, or leaves everything as it was. */
function unpack(home, zip, expected, progress = () => {}) {
  const files = [...entries(zip)].filter((e) => e.name.startsWith('extension/') && !e.name.endsWith('/'));
  const about = files.find((e) => e.name === 'extension/package.json');
  if (!about) throw new Error('This is not an extension file');
  const manifest = JSON.parse(about.read().toString('utf8'));
  const id = `${manifest.publisher}.${manifest.name}`;
  if (!NAME.test(id)) throw new Error('The extension has no valid name');
  if (expected && id.toLowerCase() !== expected.toLowerCase()) throw new Error(`The file contains another extension: ${id}`);
  const base = path.join(home, 'extensions');
  const fresh = path.join(base, `.new-${process.pid}`);
  const folder = path.join(base, id.toLowerCase());
  const old = path.join(base, `.old-${process.pid}`);
  clear(fresh);
  // Each file takes time of its own.
  const effort = (file) => file.size + 65536;
  const total = files.reduce((sum, file) => sum + effort(file), 0);
  const folders = new Set();
  let ready = 0;
  try {
    for (const file of files) {
      progress(ready, total);
      ready += effort(file);
      const name = file.name.slice('extension/'.length);
      if (name.includes('\\') || name.includes('\0') || name.split('/').some((p) => p === '..' || p === '.' || !p)) {
        throw new Error('The archive has files outside of its folder');
      }
      // Links could lead out of the folder, too. They are left out.
      if ((file.mode & 0o170000) === 0o120000) continue;
      const target = path.join(fresh, name);
      const parent = path.dirname(target);
      if (!folders.has(parent)) fs.mkdirSync(parent, { recursive: true });
      folders.add(parent);
      write(target, file.read(), file.mode & 0o111 ? 0o755 : 0o644);
    }
    if (fs.existsSync(folder)) fs.renameSync(folder, old);
    try {
      fs.renameSync(fresh, folder);
    } catch (error) {
      if (fs.existsSync(old)) fs.renameSync(old, folder);
      throw error;
    }
  } finally {
    clear(fresh);
    clear(old);
  }
  return manifest;
}

/** What the catalogue says about an extension. */
async function describe(name) {
  if (!NAME.test(name)) throw new Error('This is not the name of an extension');
  const [publisher, ...rest] = name.split('.');
  return (await get(`${CATALOG}/api/${publisher}/${rest.join('.')}`)).json();
}

async function install(home, wanted) {
  const done = new Set(installed(home).map(({ manifest: m }) => `${m.publisher}.${m.name}`.toLowerCase()));
  const queue = [...wanted];
  const asked = new Set(wanted.map((n) => n.toLowerCase()));
  const needed = new Set(asked);
  const known = new Map();
  // Others that one needs, or a collection brings along.
  const follow = (needs, pack) => {
    for (const other of needs) needed.add(other.toLowerCase());
    for (const other of [...needs, ...pack]) {
      const key = other.toLowerCase();
      if (key.startsWith('vscode.') || done.has(key) || asked.has(key) || !NAME.test(other)) continue;
      if (queue.length >= 40) break;
      asked.add(key);
      queue.push(other);
    }
  };
  // The catalogue names them before anything is loaded, so the progress
  // knows all steps from the start.
  for (let i = 0; i < queue.length; i++) {
    if (queue[i].endsWith('.vsix')) continue;
    try {
      const about = await describe(queue[i]);
      known.set(queue[i], about);
      const list = (all) => (Array.isArray(all) ? all : []).map((o) => `${o.namespace}.${o.extension}`);
      follow(list(about.dependencies), list(about.bundledExtensions));
    } catch (error) {
      // A collection may name some that only exist elsewhere.
      if (!error.absent || needed.has(queue[i].toLowerCase())) throw error;
      queue.splice(i--, 1);
    }
  }
  let shown = 0;
  for (let i = 0; i < queue.length; i++) {
    const name = queue[i];
    let manifest;
    if (name.endsWith('.vsix')) {
      manifest = unpack(home, fs.readFileSync(name));
    } else {
      let about;
      try {
        about = known.get(name) ?? (await describe(name));
      } catch (error) {
        if (error.absent && !needed.has(name.toLowerCase())) continue;
        throw error;
      }
      const file = about.downloads?.[PLATFORM] ?? about.downloads?.universal ?? about.files?.download;
      if (!file) throw new Error(`${about.displayName ?? name} is not available for Linux`);
      const sum = file.replace(/\.vsix$/, '.sha256');
      const expected = (await (await get(sum)).text()).trim().split(/\s/)[0].toLowerCase();
      // Loading is the first half, unpacking the second. The package itself
      // may ask for more steps, but the progress never goes back.
      const half = (from) => (now, total) => {
        const part = from + (Math.min(now, total) * 50) / Math.max(total, 1);
        const percent = Math.floor((i * 100 + part) / queue.length);
        if (percent > shown) say({ progress: [percent, 100] });
        shown = Math.max(shown, percent);
      };
      const data = await download(file, half(0));
      if (crypto.createHash('sha256').update(data).digest('hex') !== expected) {
        throw new Error('The download is damaged. Nothing was installed.');
      }
      manifest = unpack(home, data, name, half(50));
    }
    const id = `${manifest.publisher}.${manifest.name}`;
    if (manifest.contributes?.grammars || manifest.contributes?.themes) await engine(home);
    say({ installed: id, title: names(path.join(home, 'extensions', id.toLowerCase()), manifest)[0] });
    follow(manifest.extensionDependencies ?? [], manifest.extensionPack ?? []);
  }
}

/** What the grammars of extensions run in. */
const ENGINE = [
  ['vscode-textmate', '9.4.1', 'af75054e838d6157ee7b51a5318ffe3f0247bdde5e5c52db51571e4984c53e75'],
  ['vscode-oniguruma', '2.0.1', '3b42911fd9609f2cc3b9c6dd52236b3da73780e633aa7dc381267006b7e7da21'],
];
async function engine(home) {
  for (const [name, version, expected] of ENGINE) {
    const folder = path.join(home, 'engine', name);
    try {
      if (JSON.parse(fs.readFileSync(path.join(folder, 'package.json'), 'utf8')).version === version) continue;
    } catch {
      // Not there yet.
    }
    const file = await download(`https://registry.npmjs.org/${name}/-/${name}-${version}.tgz`, () => {});
    if (crypto.createHash('sha256').update(file).digest('hex') !== expected) {
      throw new Error('The download is damaged. Nothing was installed.');
    }
    const fresh = `${folder}.new`;
    clear(fresh);
    const tar = zlib.gunzipSync(file);
    for (let at = 0; at + 512 <= tar.length && tar[at]; ) {
      const field = (from, size) => tar.toString('utf8', at + from, at + from + size).replace(/\0.*$/s, '');
      const [entry, size, kind] = [field(0, 100), parseInt(field(124, 12), 8), field(156, 1)];
      const inside = entry.replace(/^package\//, '');
      // The checksum above fixes the content. This only keeps to files.
      if ((kind === '0' || kind === '') && !inside.split('/').includes('..')) {
        const target = path.join(fresh, inside);
        fs.mkdirSync(path.dirname(target), { recursive: true });
        fs.writeFileSync(target, tar.subarray(at + 512, at + 512 + size));
      }
      at += 512 + Math.ceil(size / 512) * 512;
    }
    clear(folder);
    fs.renameSync(fresh, folder);
  }
}

/** Pictures of the results. They stay for the next time. */
async function pictures(home, found) {
  const folder = path.join(home, 'icons');
  fs.mkdirSync(folder, { recursive: true });
  const load = async (e) => {
    const address = e.files?.icon;
    const id = `${e.namespace}.${e.name}`;
    if (!address?.startsWith('https://') || !NAME.test(id)) return;
    const file = path.join(folder, `${id}-${String(e.version).replace(/[^\w.-]/g, '')}`);
    if (!fs.existsSync(file)) {
      const answer = await fetch(address, { signal: AbortSignal.timeout(6000) });
      const data = Buffer.from(await answer.arrayBuffer());
      if (!answer.ok || data.length > 1024 * 1024) return;
      fs.writeFileSync(`${file}.new`, data);
      fs.renameSync(`${file}.new`, file);
    }
    say({ picture: id, file });
  };
  const queue = [...found];
  const work = async () => {
    for (let e = queue.shift(); e; e = queue.shift()) await load(e).catch(() => {});
  };
  await Promise.all(Array.from({ length: 6 }, work));
}

async function search(home, words) {
  const query = new URLSearchParams({ size: '40', sortBy: words ? 'relevance' : 'downloadCount', sortOrder: 'desc' });
  if (words) query.set('query', words);
  const { extensions = [] } = await (await get(`${CATALOG}/api/-/search?${query}`)).json();
  if (words) {
    // The catalogue looks at the words only. What many use moves up.
    const rank = new Map(extensions.map((e, i) => [e, i - 3 * Math.log10((e.downloadCount ?? 0) + 1)]));
    extensions.sort((a, b) => rank.get(a) - rank.get(b));
  }
  for (const e of extensions) {
    say({
      id: `${e.namespace}.${e.name}`,
      title: e.displayName || e.name,
      publisher: e.namespace,
      version: e.version,
      about: (e.description ?? '').slice(0, 200),
      downloads: e.downloadCount ?? 0,
      verified: !!e.verified,
      deprecated: !!e.deprecated,
    });
  }
  say({ shown: true });
  await pictures(home, extensions);
}

/** Title and description. Some keep their texts in a file of their own. */
function names(folder, { name, displayName = name, description = '' }) {
  try {
    const texts = JSON.parse(fs.readFileSync(path.join(folder, 'package.nls.json'), 'utf8'));
    return [displayName, description].map((s) => s.replace(/^%(.+)%$/, (all, key) => texts[key]?.message ?? texts[key] ?? all));
  } catch {
    return [displayName, description];
  }
}

function list(home) {
  for (const { folder, manifest: m } of installed(home)) {
    const [title, about] = names(folder, m);
    const id = `${m.publisher}.${m.name}`;
    say({ id, title, publisher: m.publisher, version: m.version, about: about.slice(0, 200), icon: m.icon ? path.join(folder, m.icon) : '' });
  }
}

function remove(home, name) {
  if (!NAME.test(name)) throw new Error('This is not the name of an extension');
  const found = installed(home).find(({ manifest: m }) => `${m.publisher}.${m.name}`.toLowerCase() === name.toLowerCase());
  if (!found) throw new Error('This extension is not installed');
  clear(found.folder);
  say({ removed: name });
}

async function main([home, what, ...rest]) {
  if (what === 'search') await search(home, decodeURIComponent(rest.join(' ')));
  else if (what === 'list') list(home);
  else if (what === 'install') await install(home, rest);
  else if (what === 'remove') remove(home, rest[0]);
  else throw new Error('Unknown request');
}

if (require.main === module) {
  main(process.argv.slice(2)).then(
    () => say({ done: true }),
    (error) => {
      const network = error.cause?.code || error.name === 'TimeoutError';
      const full = error.code === 'ENOSPC';
      say({ failed: full ? 'space' : network ? 'network' : 'other', message: error.message });
      process.exitCode = 1;
    },
  );
}

module.exports = { installed, entries, unpack };
