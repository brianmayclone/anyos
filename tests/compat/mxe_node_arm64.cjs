// Run each probe in a fresh Node process. For the guest, place case0.macho
// from the ARM64 MXE tests alongside this file and use a writable /tmp.
'use strict';
const assert = require('node:assert/strict');
const { once } = require('node:events');

async function files() {
    const fs = require('node:fs/promises');
    const dir = await fs.mkdtemp('/tmp/mxe-node-');
    try {
        await fs.writeFile(dir + '/a', '42');
        await fs.rename(dir + '/a', dir + '/b');
        assert.equal(await fs.readFile(dir + '/b', 'utf8'), '42');
        await fs.unlink(dir + '/b');
    } finally {
        await fs.rmdir(dir);
    }
}

async function worker() {
    const { Worker } = require('node:worker_threads');
    const thread = new Worker("require('node:worker_threads').parentPort.postMessage(6 * 7)", { eval: true });
    const exit = once(thread, 'exit');
    const [value] = await once(thread, 'message');
    assert.equal(value, 42);
    assert.deepEqual(await exit, [0]);
}

async function child() {
    // The thin ARM64 Mach-O fixture returns 42 from main.
    const { spawn } = require('node:child_process');
    const proc = spawn(process.argv[3] || __dirname + '/case0.macho', [], { stdio: 'ignore' });
    assert.deepEqual(await once(proc, 'close'), [42, null]);
}

async function http() {
    const { createServer, get } = require('node:http');
    const host = '127.0.0.1';
    const server = createServer((request, response) => response.end('42'));
    server.listen(0, host);
    await once(server, 'listening');
    try {
        const request = get({ host, port: server.address().port, agent: false });
        const [response] = await once(request, 'response');
        assert.equal(response.statusCode, 200);
        let body = '';
        for await (const part of response) body += part;
        assert.equal(body, '42');
    } finally {
        server.close();
    }
}

const probes = { files, worker, child, http };
const name = process.argv[2];
assert(Object.hasOwn(probes, name), 'Select files, worker, child or http');
process.exitCode = 1;
probes[name]().then(() => {
    console.log('PASS ' + name);
    process.exitCode = 0;
}, error => console.error(error));
