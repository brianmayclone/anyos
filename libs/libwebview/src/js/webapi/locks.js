// https://w3c.github.io/web-locks/
// The list of locks is in locks.rs and counts for all pages of the origin.
// Another page cannot wake this one, so it looks from time to time while it
// waits for a lock, and less often while it holds one that may be stolen.
(function (w) {
  'use strict';
  var native = w.__locks, later = w.setTimeout.bind(w), stop = w.clearTimeout.bind(w), DOMException = w.DOMException;
  if (!w.isSecureContext) { delete w.navigator.locks; delete w.LockManager; delete w.Lock; return; }
  var client = w.crypto.randomUUID(), waiting = new Set(), held = new Set(), timer = 0, pause = 0;
  var FIRST = 50, LONGEST = 500, HOLDING = 1000, KEY = {}, facts = new WeakMap();
  function fail(name, message) { throw new DOMException("Failed to execute 'request' on 'LockManager': " + message, name); }
  function mode(entry) { return entry.exclusive ? 'exclusive' : 'shared'; }

  class Lock {
    constructor(key, entry) { if (key !== KEY) throw new TypeError('Illegal constructor'); facts.set(this, entry); }
    get name() { return facts.get(this).name; }
    get mode() { return mode(facts.get(this)); }
  }

  function look() {
    timer = 0;
    var news = false;
    held.forEach(function (entry) {
      if (native('state', entry.id) !== 'stolen') return;
      news = true; held.delete(entry); native('end', entry.id);
      entry.reject(new DOMException('Lock broken by another request with the \'steal\' option.', 'AbortError'));
    });
    waiting.forEach(function (entry) {
      if (native('state', entry.id) === 'waiting') return;
      news = true; waiting.delete(entry); held.add(entry); run(entry, new Lock(KEY, entry));
    });
    pause = news ? 0 : pause;
    plan();
  }
  function plan(soon) {
    if (soon) pause = 0;
    if (timer) { if (!soon) return; stop(timer); timer = 0; }
    if (!waiting.size && !held.size) return;
    pause = soon ? 0 : Math.min(LONGEST, pause * 2 || FIRST);
    timer = later(look, soon ? 0 : waiting.size ? pause : HOLDING);
  }
  function run(entry, lock) {
    if (entry.signal) entry.signal.removeEventListener('abort', entry.abort);
    var result;
    try { result = Promise.resolve(entry.callback.call(undefined, lock)); } catch (error) { result = Promise.reject(error); }
    function end(settle) {
      return function (value) {
        if (held.delete(entry)) { native('end', entry.id); plan(true); }
        settle(value);
      };
    }
    result.then(end(entry.resolve), end(entry.reject));
  }

  class LockManager {
    constructor(key) { if (key !== KEY) throw new TypeError('Illegal constructor'); }
    async request(name, options, callback) {
      if (arguments.length < 2) throw new TypeError("Failed to execute 'request' on 'LockManager': 2 arguments required, but only " + arguments.length + ' present.');
      name = String(name);
      if (arguments.length === 2) { callback = options; options = undefined; }
      if (typeof callback !== 'function') throw new TypeError("Failed to execute 'request' on 'LockManager': The callback is not a function.");
      options = options === undefined || options === null ? {} : options;
      var wanted = options.mode === undefined ? 'exclusive' : String(options.mode), signal = options.signal;
      var available = !!options.ifAvailable, steal = !!options.steal;
      if (wanted !== 'exclusive' && wanted !== 'shared') throw new TypeError("Failed to execute 'request' on 'LockManager': '" + wanted + "' is not a valid enum value of type LockMode.");
      if (signal !== undefined && !(signal instanceof w.AbortSignal)) throw new TypeError("Failed to execute 'request' on 'LockManager': member signal is not of type AbortSignal.");
      if (!native('allowed')) fail('SecurityError', 'The origin of this document has no locks.');
      if (name[0] === '-') fail('NotSupportedError', "Names cannot start with '-'.");
      if (steal && available) fail('NotSupportedError', "The 'steal' and 'ifAvailable' options cannot be used together.");
      if (steal && wanted !== 'exclusive') fail('NotSupportedError', "The 'steal' option may only be used with 'exclusive' locks.");
      if (signal && (steal || available)) fail('NotSupportedError', "The 'signal' option cannot be used with 'steal' or 'ifAvailable'.");
      if (signal && signal.aborted) throw signal.reason;
      return new Promise(function (resolve, reject) {
        var entry = { name: name, exclusive: wanted === 'exclusive', callback: callback, signal: signal, resolve: resolve, reject: reject };
        entry.id = native('request', name, client, entry.exclusive, steal ? 'steal' : available ? 'available' : 'wait');
        if (entry.id === null) { later(function () { run(entry, null); }, 0); return; }
        waiting.add(entry);
        if (signal) {
          entry.abort = function () {
            if (!waiting.delete(entry)) return;
            native('end', entry.id); reject(signal.reason); plan(true);
          };
          signal.addEventListener('abort', entry.abort, { once: true });
        }
        plan(true);
      });
    }
    async query() {
      if (!native('allowed')) fail('SecurityError', 'The origin of this document has no locks.');
      var state = { held: [], pending: [] };
      native('list').forEach(function (one) {
        state[one[0] ? 'held' : 'pending'].push({ name: one[1], mode: one[2] ? 'exclusive' : 'shared', clientId: one[3] });
      });
      return state;
    }
  }
  [Lock, LockManager].forEach(function (type) {
    Object.defineProperty(type.prototype, Symbol.toStringTag, { value: type.name, configurable: true });
    Object.defineProperty(w, type.name, { value: type, writable: true, enumerable: false, configurable: true });
  });
  Object.defineProperty(w.navigator, 'locks', { value: new LockManager(KEY), writable: false, enumerable: true, configurable: true });
})(globalThis);
