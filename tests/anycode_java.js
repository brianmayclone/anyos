// Checks what anyOS Studio makes of the output of Maven and Java:
//   node tests/anycode_java.js
'use strict';
const assert = require('node:assert');
const { filter, tidy } = require('../apps/anycode/extension-host/java.js');

let out = '';
let output = filter((text) => { out += text; });
output.hear('one\n[ERR');
output.hear('OR] Tests run: 1\n[ERROR] Failed to exe');
output.hear('cute goal x\n[ERROR] advice\n');
output.end();
assert.equal(out, 'one\n[ERROR] Tests run: 1\n');

out = '';
output = filter((text) => { out += text; });
output.hear('a\nb');
output.end();
assert.equal(out, 'a\nb');

assert.equal(tidy('ArrayList@10 size=2'), 'ArrayList size=2');
assert.equal(tidy('"me@10 home"'), '"me@10 home"');
console.log('ok');
