// Exercise the test page's event bookkeeping without Android or a network.
import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { fileURLToPath } from 'node:url';
import { runInNewContext } from 'node:vm';

function page() {
    const dir = mkdtempSync(join(tmpdir(), 'axe-events-'));
    try {
        // Only the two pure Java methods of the activity are needed here.
        const base = join(dir, 'Broker.java');
        writeFileSync(base, `package org.anyos.test.webview;
            abstract class Broker {
                protected abstract String expected();
                protected abstract String document();
                public static void main(String[] args) {
                    ModuleCache page = new ModuleCache();
                    System.out.println(page.expected());
                    System.out.print(page.document());
                }
            }`);
        const source = fileURLToPath(new URL('ModuleCache.java', import.meta.url));
        execFileSync('javac', ['-proc:none', '-d', dir, base, source]);
        return execFileSync('java', ['-cp', dir, 'org.anyos.test.webview.Broker'], { encoding: 'utf8' });
    } finally {
        rmSync(dir, { recursive: true, force: true });
    }
}

const [expected, html] = page().split(/\r?\n/, 2);
assert.equal(expected, '1/1/1/1/42');
const init = html.match(/<script>(.*?)<\/script>/s)[1];
const scripts = [...html.matchAll(/<script type='module' src='cache\/main.js' onload='([^']+)' onerror='([^']+)'/g)];
assert.equal(scripts.length, 2);

function check(order, result, denied = []) {
    const paragraph = { textContent: 'Pending' };
    const context = { document: { querySelector(selector) {
        assert.equal(selector, 'p');
        return paragraph;
    } } };
    context.window = context;
    runInNewContext(init, context);
    if (!denied.length) Object.assign(context, { runs: 1, parts: 1, result: 42 });
    for (const index of order) {
        runInNewContext(scripts[index][denied.includes(index) ? 2 : 1], context);
    }
    assert.equal(paragraph.textContent, result, JSON.stringify({ order, denied }));
}

check([0, 1], expected);
check([1, 0], expected);
check([0], 'Pending');
check([1], 'Pending');
check([0, 1], 'Rejected', [0, 1]);
check([1, 0], 'Rejected', [0, 1]);
check([0, 1], '1/-1/0/0/0', [1]);
check([1, 0], '-1/1/0/0/0', [0]);
for (const order of [[0, 0, 1], [1, 1, 0], [0, 1, 0], [1, 0, 1]]) {
    check(order, 'Duplicate');
    check(order, 'Duplicate', [0, 1]);
}
console.log('PASS ModuleCache event order, missing events and duplicate events');
