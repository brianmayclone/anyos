'use strict';
// What Python programs of a project run with.
const fs = require('node:fs');
const path = require('node:path');

const SYSTEM = '/usr/bin/python3';

/** The Python of the project's own environment, or that of the system. */
function interpreter(root) {
  const own = path.join(root, '.venv');
  return fs.existsSync(path.join(own, 'pyvenv.cfg')) ? path.join(own, 'bin/python') : SYSTEM;
}

module.exports = { SYSTEM, interpreter };
