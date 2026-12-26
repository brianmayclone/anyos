'use strict';
// node --test tests/anycode_debug_changes.js
// Stops at changed variables and at exceptions, with an adapter that only answers.
const assert = require('node:assert');
const { test } = require('node:test');
const { Debug, Session } = require('../apps/anycode/extension-host/debug.js');

function open(can, answers = {}) {
  const told = [];
  const host = { folders: [], extensions: [], connection: { notifications: new Map(), notify: (method, params) => told.push([method.replace('anycode/debug', ''), params]) } };
  const debug = new Debug(host);
  const asked = [];
  const session = Object.assign(Object.create(Session.prototype), {
    debug, host, configuration: { type: 'x' }, can, changes: [], placed: new Map(), state: 'stopped', stops: 1, send() {},
    request: async (command, args) => {
      asked.push([command, args]);
      return answers[command]?.(args) ?? {};
    },
  });
  debug.run = 1;
  debug.active = session;
  debug.sessions = [session];
  const variable = (name, container) => ({ name, path: name, type: 'int', value: '1', container, children: [] });
  debug.view = { threads: [], frames: [{ level: 0, id: 7, name: 'main', path: '', line: 1 }], frame: 0, locals: [variable('count', 5), variable('local', 5)], watches: [] };
  return { debug, session, told, asked, last: () => told.at(-1) };
}

const adapter = {
  dataBreakpointInfo: ({ name }) => (name === 'count' ? { dataId: 'id-count', accessTypes: ['read', 'write'] } : { dataId: null }),
  setDataBreakpoints: ({ breakpoints }) => ({ breakpoints: breakpoints.map((_, i) => ({ id: 40 + i, verified: true })) }),
};

test('a variable is watched, named at the stop and given up', async () => {
  const { debug, session, asked, last } = open({ supportsDataBreakpoints: true }, adapter);
  await debug.act({ run: 1, action: 'change', path: 'count' });
  assert.deepEqual(asked.at(-1), ['setDataBreakpoints', { breakpoints: [{ dataId: 'id-count', accessType: 'write' }] }]);
  assert.deepEqual(last()[1].changes, [{ id: 1, name: 'count' }]);
  assert.equal(last()[1].canWatch, true);
  session.reason = { reason: 'data breakpoint', hitBreakpointIds: [40] };
  debug.show();
  assert.equal(last()[1].touched, 'count');
  await debug.act({ run: 1, action: 'unchange', id: 1 });
  assert.deepEqual(asked.at(-1), ['setDataBreakpoints', { breakpoints: [] }]);
  assert.deepEqual(last()[1].changes, []);
});

test('what cannot be watched is refused', async () => {
  const { debug, last } = open({ supportsDataBreakpoints: true }, adapter);
  await debug.act({ run: 1, action: 'change', path: 'local' });
  assert.equal(last()[0], 'Refused');
});

test('every exception takes all filters of the debugger', async () => {
  const exceptionBreakpointFilters = [{ filter: 'caught' }, { filter: 'uncaught', default: true }];
  const { debug, asked } = open({ exceptionBreakpointFilters });
  await debug.act({ run: 1, action: 'exceptions', open: true });
  assert.deepEqual(asked.at(-1)[1].filters, ['caught', 'uncaught']);
  await debug.act({ run: 1, action: 'exceptions', open: false });
  assert.deepEqual(asked.at(-1)[1].filters, ['uncaught']);
});

test('the program goes on at another line, or says that it cannot', async () => {
  const answers = { gotoTargets: ({ line }) => ({ targets: line === 5 ? [{ id: 9 }] : [] }) };
  const { debug, session, asked, last } = open({ supportsGotoTargetsRequest: true }, answers);
  session.thread = 3;
  await debug.act({ run: 1, action: 'jump', path: '/p/a.py', line: 4 });
  assert.deepEqual(asked.at(-1), ['goto', { threadId: 3, targetId: 9 }]);
  await debug.act({ run: 1, action: 'jump', path: '/p/a.py', line: 7 });
  assert.equal(last()[0], 'CannotJump');
});

test('functions are breakpoints of their own', async () => {
  const answers = { setFunctionBreakpoints: ({ breakpoints }) => ({ breakpoints: breakpoints.map((b, i) => ({ id: i, verified: b.name === 'area' })) }) };
  const { debug, asked, last } = open({ supportsFunctionBreakpoints: true, supportsHitConditionalBreakpoints: true }, answers);
  await debug.setFunctions([{ name: 'area', condition: '', hits: 0 }, { name: 'nowhere', condition: 'x', hits: 2 }]);
  assert.deepEqual(asked.at(-1)[1].breakpoints[0], { name: 'area' });
  assert.deepEqual(last()[1].functions, [{ name: 'area', good: true }, { name: 'nowhere', good: false }]);
  assert.equal(last()[1].knowsFunctions, true);
  await debug.setFunctions([]);
  assert.deepEqual(asked.at(-1), ['setFunctionBreakpoints', { breakpoints: [] }]);
});

test('breakpoints wait until it is known what the debugger can do', async () => {
  const { debug, session, asked } = open({});
  debug.wanted = [{ path: '/p/a.js', line: 4, enabled: true, condition: '', hits: 18, message: 'i is {i}' }];
  const { request } = session;
  Object.assign(session, { configuration: { type: 'x', request: 'launch' }, counted: new Set(), open: async () => {} });
  let ready;
  session.request = async (command, args) => {
    if (command !== 'initialize') return request(command, args);
    await null;
    // The adapter reports both in one go.
    ready = session.event('initialized', {});
    return { supportsLogPoints: true, supportsHitConditionalBreakpoints: true };
  };
  await session.begin(false);
  await ready;
  const [, sent] = asked.find(([command]) => command === 'setBreakpoints');
  assert.deepEqual(sent.breakpoints, [{ line: 5, hitCondition: '>= 18', logMessage: 'i is {i}' }]);
});
