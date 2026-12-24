'use strict';
// node --test tests/anycode_csharp_names.js
// The names on the left are those of the C# compiler of .NET 10.
const assert = require('node:assert');
const { test } = require('node:test');
const { written } = require('../apps/anycode/extension-host/csharp-names.js');

test('functions are shown as they were written', () => {
  for (const [name, shown] of [
    ['Program.<Main>$()', 'Program.Main'],
    ['Program.<<Main>$>g__Local|0_1()', 'Program.Local'],
    ['Program.<<Main>$>d__0.MoveNext()', 'Program.Main'],
    ['Program.<>c.<<Main>$>b__0_2()', 'Program.Main (lambda)'],
    ['Program.<>c__DisplayClass0_0.<<Main>$>b__3()', 'Program.Main (lambda)'],
    ['Program.<<<Main>$>g__Later|0_4>d.MoveNext()', 'Program.Later'],
    ['Shop.Box.<Go>g__In|0_0()', 'Shop.Box.In'],
    ['Shop.Box.<Load>d__3.MoveNext()', 'Shop.Box.Load'],
    ['MyProgram.Average.Of()', 'MyProgram.Average.Of()'],
    ['System.Collections.Generic.List<int>.Add()', 'System.Collections.Generic.List<int>.Add()'],
    ['[Native Frames]', '[Native Frames]'],
  ]) {
    assert.equal(written(name), shown);
  }
});
