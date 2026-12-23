// File patterns: *, **, ?, [a-z] and {one,two}.
'use strict';
const fs = require('node:fs');
const path = require('node:path');

const known = new Map();

function compile(pattern) {
  if (known.has(pattern)) return known.get(pattern);
  let out = '';
  let groups = 0;
  for (let i = 0; i < pattern.length; i++) {
    const c = pattern[i];
    if (c === '*' && pattern[i + 1] === '*') {
      const folder = pattern[i + 2] === '/';
      out += folder ? '(?:[^/]+/)*' : '.*';
      i += folder ? 2 : 1;
    } else if (c === '*') out += '[^/]*';
    else if (c === '?') out += '[^/]';
    else if (c === '[' && pattern.indexOf(']', i) > 0) {
      const end = pattern.indexOf(']', i + 1);
      out += '[' + pattern.slice(i + 1, end).replace(/^!/, '^').replace(/\\/g, '\\\\') + ']';
      i = end;
    } else if (c === '{') {
      out += '(?:';
      groups++;
    } else if (c === '}' && groups) {
      out += ')';
      groups--;
    } else if (c === ',' && groups) out += '|';
    else out += c.replace(/[.+^$()|\\[\]{}]/, '\\$&');
  }
  let result;
  try {
    result = new RegExp(`^${out}$`);
  } catch {
    result = /$^/;
  }
  known.set(pattern, result);
  return result;
}

/** Whether a pattern of the interface fits a file, given as text or with its base folder. */
function matches(pattern, file) {
  if (typeof pattern === 'object') {
    const name = path.posix.relative(pattern.baseUri?.fsPath ?? pattern.base, file);
    return !name.startsWith('..') && compile(pattern.pattern).test(name);
  }
  return compile(pattern).test(file) || (!pattern.startsWith('/') && compile('**/' + pattern).test(file.replace(/^\//, '')));
}

const SKIPPED = new Set(['.git', '.hg', '.svn', 'node_modules', 'target']);

/** Files below a folder. Large folders with foreign contents are left out. */
async function find(folder, pattern, exclude, limit = 20000, token) {
  const wanted = compile(pattern);
  const unwanted = exclude ? compile(exclude) : null;
  const out = [];
  const folders = [''];
  // Ask for such a folder by name to look into it.
  const skip = (name) => SKIPPED.has(name) && !pattern.includes(name);
  while (folders.length && out.length < limit && !token?.isCancellationRequested) {
    const below = folders.pop();
    let entries;
    try {
      entries = await fs.promises.readdir(path.join(folder, below), { withFileTypes: true });
    } catch {
      continue;
    }
    for (const entry of entries) {
      const name = below ? `${below}/${entry.name}` : entry.name;
      if (unwanted?.test(name)) continue;
      if (entry.isDirectory()) {
        if (!skip(entry.name)) folders.push(name);
      } else if (wanted.test(name) && out.length < limit) {
        out.push(path.join(folder, name));
      }
    }
  }
  return out;
}

module.exports = { compile, matches, find };
