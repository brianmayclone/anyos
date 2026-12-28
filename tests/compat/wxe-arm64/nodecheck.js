// SPDX-License-Identifier: MIT
// Staged next to node.exe in the disposable ARM64 WXE guest by real.py.
'use strict';

function check(ok, message) {
    if (!ok) throw new Error(message);
}

function files(prefix) {
    const fs = require('node:fs');
    check(/^[0-9a-f]{4}$/.test(prefix), 'expected a fixture prefix');
    const data = fs.readFileSync(prefix + 'in.bin');
    const path = prefix + 'out.bin';
    check(data.length > 4096, 'short input');
    data.reverse();
    fs.writeFileSync(path, data, {flag: 'wx'});
    check(fs.readFileSync(path).equals(data), 'file round trip');
    const expected = require('node:path').resolve(path);
    check(fs.realpathSync(path) === expected, 'realpath mismatch');
    check(fs.realpathSync.native(path) === expected, 'native realpath mismatch');
}

function cryptoCheck() {
    const crypto = require('node:crypto');
    const digest = crypto.createHash('sha256').update('abc').digest('hex');
    check(digest === 'ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad',
          'SHA-256 known answer');
    const a = crypto.randomBytes(32);
    const b = crypto.randomBytes(32);
    const valid = bytes => Buffer.isBuffer(bytes) && bytes.length === 32 && bytes.some(x => x !== 0);
    check(valid(a) && valid(b) && !a.equals(b), 'randomBytes returned empty or repeated data');
}

async function timer() {
    const start = process.hrtime.bigint();
    await new Promise(resolve => setTimeout(resolve, 30));
    check(process.hrtime.bigint() - start >= 25000000n, 'timer fired early');
}

async function worker() {
    const threads = require('node:worker_threads');
    const source = `
        const {parentPort, threadId, workerData} = require('node:worker_threads');
        parentPort.postMessage([threadId, workerData * 6]);
    `;
    await new Promise((resolve, reject) => {
        const w = new threads.Worker(source, {eval: true, workerData: 7});
        let answer;
        w.once('message', value => { answer = value; });
        w.once('error', reject);
        w.once('exit', code => {
            if (code === 0 && answer && answer[0] > 0 && answer[1] === 42) resolve();
            else reject(new Error('worker exit ' + code + ', answer ' + answer));
        });
    });
}

async function child(stdio) {
    const {spawn} = require('node:child_process');
    const mode = stdio === 'pipe' ? 'exchange' : 'echo';
    const proc = spawn(process.execPath, [__filename, mode, '42'], {stdio});
    const closed = require('node:events').once(proc, 'close');
    let output = '', errors = '';
    if (stdio === 'pipe') {
        proc.stdout.setEncoding('utf8').on('data', chunk => { output += chunk; });
        proc.stderr.setEncoding('utf8').on('data', chunk => { errors += chunk; });
        proc.stdin.end('input-42');
    }
    const [code, signal] = await closed;
    check(proc.pid > 0 && proc.pid !== process.pid, 'expected a child process');
    check(code === 42 && proc.exitCode === 42 && signal === null, 'unexpected child exit ' + code + ' ' + signal + ' ' + errors);
    if (stdio === 'pipe') {
        check(output === 'stdout:input-42', 'child stdout mismatch: ' + JSON.stringify(output));
        check(errors === 'stderr:42', 'child stderr mismatch: ' + JSON.stringify(errors));
    }
}

async function execute() {
    const {execFile} = require('node:child_process');
    await new Promise((resolve, reject) => {
        const proc = execFile(process.execPath, [__filename, 'echo', '0'], (err, stdout, stderr) => {
            if (err) reject(err);
            else if (proc.exitCode !== 0 || stderr || stdout.trim() !== 'WXE-CHILD 0')
                reject(new Error('execFile result mismatch'));
            else resolve();
        });
        proc.stdin.end();
    });
}

async function loopback() {
    const http = require('node:http');
    const host = '127.0.0.1';
    const payload = Buffer.from([0, 0xff, 13, 10, 0x1a, 42]);
    let requests = 0;
    const server = http.createServer((req, res) => {
        ++requests;
        if (req.method !== 'GET' || req.url !== '/probe' || req.socket.remoteAddress !== host) {
            res.writeHead(400).end();
            return;
        }
        res.writeHead(200, {'Content-Length': payload.length, Connection: 'close'});
        res.end(payload);
    });
    try {
        await new Promise((resolve, reject) => {
            server.once('error', reject);
            server.listen(0, host, resolve);
        });
        await new Promise((resolve, reject) => {
            const options = {host, port: server.address().port, path: '/probe', agent: false};
            http.get(options, res => {
                const chunks = [];
                res.on('data', chunk => chunks.push(chunk));
                res.once('error', reject);
                res.once('end', () => {
                    if (requests === 1 && res.statusCode === 200 && Buffer.concat(chunks).equals(payload))
                        resolve();
                    else reject(new Error('loopback HTTP response mismatch'));
                });
            }).once('error', reject);
        });
    } finally {
        if (server.listening) await new Promise(resolve => server.close(resolve));
    }
}

async function main(feature, argument) {
    switch (feature) {
    case 'fs': files(argument); break;
    case 'crypto': cryptoCheck(); break;
    case 'timer': await timer(); break;
    case 'worker': await worker(); break;
    case 'child': await child('pipe'); break;
    case 'inherit': await child('inherit'); break;
    case 'exec': {
        const exec = require('node:util').promisify(require('node:child_process').exec);
        const {stdout, stderr} = await exec('echo WXE-EXEC-42', {shell: require('node:path').resolve('cmd.exe')});
        check(stdout.trim() === 'WXE-EXEC-42' && !stderr, 'exec result mismatch');
        break;
    }
    case 'execfile': await execute(); break;
    case 'exchange': {
        let input = '';
        for await (const chunk of process.stdin) input += chunk;
        check(input === 'input-42', 'child stdin mismatch');
        process.stdout.write('stdout:' + input);
        process.stderr.write('stderr:' + argument);
        process.exitCode = Number(argument);
        return;
    }
    case 'echo':
        console.log('WXE-CHILD ' + argument);
        process.exitCode = Number(argument);
        return;
    case 'interfaces': {
        const interfaces = require('node:os').networkInterfaces();
        const {isIP} = require('node:net');
        for (const [name, addresses] of Object.entries(interfaces)) {
            check(name.length && Array.isArray(addresses), 'invalid network interface');
            for (const entry of addresses) {
                const version = isIP(entry.address);
                check(version && version === isIP(entry.netmask) &&
                      entry.family === 'IPv' + version, 'invalid address or mask');
            }
        }
        console.log('WXE-INTERFACES ' + Object.keys(interfaces).length);
        break;
    }
    case 'http': await loopback(); break;
    default: throw new Error('unknown Node.js probe');
    }
    console.log('WXE-NODE-OK ' + feature);
}

main(process.argv[2], process.argv[3]).catch(error => {
    console.error(error);
    process.exitCode = 1;
});
