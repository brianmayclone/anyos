// What the debugger of Java needs beyond the protocol. It lives in the language
// server, which anyOS Studio starts and asks for a port.
'use strict';
const { spawn } = require('node:child_process');
const net = require('node:net');
const path = require('node:path');

// Java tells it when the tests wait for a debugger.
const WAITS = /^Listening for transport dt_socket at address: \d+\s*$/m;
// Behind it Maven and Gradle repeat the mistakes and explain themselves.
const ADVICE = /^(?:\[ERROR\] Failed to execute goal |FAILURE: )/m;
// Nobody wants to step through the library or what runs the tests.
const FOREIGN = ['java.*', 'javax.*', 'jdk.*', 'sun.*', 'com.sun.*', 'org.junit.*', 'org.apache.maven.*', 'org.gradle.*'];

const JAVA = {
  type: 'anycode-java',
  label: 'Java',
  languages: [],
  exceptions: ['uncaught'],
  usual: { console: 'internalConsole', shortenCommandLine: 'none', stepFilters: { skipClasses: FOREIGN, skipSynthetics: true } },
};

/** "ArrayList@10 size=2" without the number, which says nothing. */
const tidy = (value) => value.replace(/^("(?:[^"\\]|\\.)*"|[\w$.<>,[\]]+)@\d+/, '$1');

const freePort = () => new Promise((resolve, reject) => {
  const server = net.createServer();
  server.once('error', reject);
  server.listen(0, '127.0.0.1', () => {
    const { port } = server.address();
    server.close(() => resolve(port));
  });
});

/** Passes on whole lines up to the advice of the build. `end` gives the rest. */
function filter(said) {
  let rest = '';
  let over = false;
  const pass = (text) => {
    const at = text.search(ADVICE);
    over ||= at >= 0;
    const good = at >= 0 ? text.slice(0, at) : text;
    if (good) said(good);
  };
  return {
    hear(text) {
      if (over) return;
      rest += text;
      const end = rest.lastIndexOf('\n') + 1;
      const lines = rest.slice(0, end);
      rest = rest.slice(end);
      if (lines) pass(lines);
    },
    end() {
      if (!over && rest) pass(rest);
      rest = '';
    },
  };
}

/**
 * Starts tests that wait for a debugger. `said` gets their output. Gives the
 * port to attach to and the process.
 */
async function startTests(choice, folder, said) {
  const port = await freePort();
  const child = spawn('/bin/sh', [path.join(__dirname, 'java-tool.sh'), 'debug', String(port), `-Dtest=${choice}`], { cwd: folder, stdio: ['ignore', 'pipe', 'pipe'] });
  let start = '';
  const output = filter(said);
  await new Promise((resolve, reject) => {
    const hear = (data) => {
      let text = String(data);
      if (start !== undefined) {
        start += text;
        if (!WAITS.test(start)) return;
        text = start.replace(WAITS, '').trimStart();
        start = undefined;
        resolve();
      }
      output.hear(text);
    };
    child.stdout.on('data', hear);
    child.stderr.on('data', hear);
    child.on('error', reject);
    child.on('close', () => {
      if (start === undefined) return output.end();
      // The compiler has found a mistake, for example.
      output.hear(start);
      output.end();
      reject(new Error('The tests did not start'));
    });
  });
  return { port, child };
}

module.exports = { JAVA, tidy, filter, startTests };
