'use strict';
// Loaded first by every Node.js program of a debug session. It says where the
// debugger finds the program, and waits until the breakpoints are set.
const fs = require('node:fs');
const path = require('node:path');
const { isMainThread } = require('node:worker_threads');

const folder = process.env.ANYCODE_DEBUG;
const file = process.argv[1];
// They only start the program that is meant.
const starter = /^(npm|npx|yarn|yarnpkg|pnpm|pnpx|corepack)(-cli)?(\.[cm]?js)?$/;

// The folder is gone when the session has ended.
if (folder && isMainThread && !starter.test(path.basename(file ?? '')) && fs.existsSync(folder)) {
  const inspector = require('node:inspector');
  let entry;
  try {
    entry = file && require.resolve(path.resolve(file));
  } catch {
    // Not a file, or one that only the program itself can find.
  }
  try {
    if (!inspector.url()) inspector.open(0, '127.0.0.1');
    const about = path.join(folder, String(process.pid));
    fs.writeFileSync(`${about}.new`, JSON.stringify({ url: inspector.url(), entry, pid: process.pid }));
    fs.renameSync(`${about}.new`, `${about}.json`);
    inspector.waitForDebugger();
    require('./node-failed.js');
  } catch (error) {
    process.stderr.write(`The debugger cannot reach this program: ${error.message}\n`);
  }
}
