// https://w3c.github.io/IndexedDB/
// Each page has the content in memory. A file that all pages of the origin share
// gets every finished transaction, see journal.rs.
(function (w) {
  'use strict';
  var clone = w.structuredClone, journal = w.__journal || function () { return null; }, kept = !!journal('kept'), HANDLERS = Symbol('handlers'), SECRET = {};
  var databases = new Map();
  function define(name, value) { Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  function fail(name, message) { return new DOMException(message, name); }

  // Tasks, in order. Promises that a handler settles run before the next one.
  var channel = new MessageChannel(), tasks = [];
  channel.port1.onmessage = function () { tasks.shift()(); };
  function later(task) { tasks.push(task); channel.port2.postMessage(0); }

  // Keys (2.4). Inside, a key is [rank, value].
  function toKey(value, seen) {
    if (typeof value === 'number') return value === value ? [1, value] : null;
    if (typeof value === 'string') return [3, value];
    if (value instanceof Date) { value = value.getTime(); return value === value ? [2, value] : null; }
    if (value instanceof ArrayBuffer) return [4, new Uint8Array(value.slice(0))];
    if (ArrayBuffer.isView(value)) return [4, new Uint8Array(value.buffer, value.byteOffset, value.byteLength).slice()];
    if (!Array.isArray(value)) return null;
    seen = seen || [];
    if (seen.indexOf(value) >= 0) return null;
    seen.push(value);
    var parts = [];
    for (var i = 0; i < value.length; i++) {
      var part = Object.prototype.hasOwnProperty.call(value, i) ? toKey(value[i], seen) : null;
      if (!part) return null;
      parts.push(part);
    }
    seen.pop();
    return [5, parts];
  }
  function fromKey(key) {
    if (!key) return undefined;
    if (key[0] === 2) return new Date(key[1]);
    if (key[0] === 4) return key[1].slice().buffer;
    return key[0] === 5 ? key[1].map(fromKey) : key[1];
  }
  function compare(a, b) {
    if (a[0] !== b[0]) return a[0] < b[0] ? -1 : 1;
    var x = a[1], y = b[1];
    if (a[0] < 4) return x < y ? -1 : x > y ? 1 : 0;
    for (var i = 0; i < x.length && i < y.length; i++) {
      var order = a[0] === 5 ? compare(x[i], y[i]) : x[i] - y[i];
      if (order) return order < 0 ? -1 : 1;
    }
    return x.length < y.length ? -1 : x.length > y.length ? 1 : 0;
  }
  function needKey(value) {
    var key = toKey(value);
    if (!key) throw fail('DataError', 'The parameter is not a valid key.');
    return key;
  }

  // Key paths (2.5)
  var NAME = /^(?:[$_\p{ID_Start}][$\u200c\u200d\p{ID_Continue}]*)(?:\.[$_\p{ID_Start}][$\u200c\u200d\p{ID_Continue}]*)*$/u;
  function toPath(path) {
    var good = function (part) { return part === '' || NAME.test(part); };
    if (Array.isArray(path)) { path = path.map(String); if (path.length && path.every(good)) return path; }
    else { path = String(path); if (good(path)) return path; }
    throw new DOMException('The keyPath argument contains an invalid key path.', 'SyntaxError');
  }
  function pick(value, path) {
    if (Array.isArray(path)) {
      var all = [];
      for (var i = 0; i < path.length; i++) { var part = pick(value, path[i]); if (part === undefined) return undefined; all.push(part); }
      return all;
    }
    if (path === '') return value;
    var names = path.split('.');
    for (var n = 0; n < names.length; n++) {
      if (value === null || value === undefined) return undefined;
      var own = typeof value === 'string' && names[n] === 'length' || Object.prototype.hasOwnProperty.call(Object(value), names[n])
        || value instanceof Blob && /^(size|type|name|lastModified)$/.test(names[n]);
      if (!own) return undefined;
      value = value[names[n]];
    }
    return value;
  }
  function holds(value, path) {
    // Whether a generated key can be put there.
    var names = path.split('.');
    for (var i = 0; i < names.length; i++) {
      if (value === null || typeof value !== 'object') return false;
      if (!Object.prototype.hasOwnProperty.call(value, names[i])) return true;
      value = value[names[i]];
    }
    return true;
  }
  function inject(value, path, key) {
    var names = path.split('.'), last = names.pop();
    names.forEach(function (name) { if (!Object.prototype.hasOwnProperty.call(value, name)) value[name] = {}; value = value[name]; });
    value[last] = fromKey(key);
  }

  // Lists of records, sorted by key and then by the key in the store.
  function find(list, key, primary, after) {
    var low = 0, high = list.length;
    while (low < high) {
      var middle = (low + high) >> 1, order = compare(list[middle].key, key);
      if (!order && primary) order = compare(list[middle].primary, primary);
      if (order < 0 || after && !order) low = middle + 1; else high = middle;
    }
    return low;
  }
  // The part of a list in a range: [first, end).
  function part(list, range) {
    var first = 0, end = list.length;
    if (range && range[0]) first = find(list, range[0], null, range[2]);
    if (range && range[1]) end = find(list, range[1], null, !range[3]);
    return [first, Math.max(first, end)];
  }
  function indexKeys(index, value) {
    var found;
    try { found = pick(value, index.path); } catch (e) { return []; }
    if (index.multi && Array.isArray(found)) {
      var keys = [];
      found.forEach(function (one) { one = toKey(one); if (one && !keys.some(function (key) { return !compare(key, one); })) keys.push(one); });
      return keys;
    }
    found = found === undefined ? null : toKey(found);
    return found ? [found] : [];
  }
  // Records from the file are only read when they are needed.
  function content(record) {
    if (record.raw) { record.value = journal('unpack', record.raw); record.raw = null; }
    return record.value;
  }
  function insert(list, at, record, undo) {
    list.splice(at, 0, record);
    undo.push(function () { var at = list.indexOf(record); if (at >= 0) list.splice(at, 1); });
  }
  function remove(store, at, undo) {
    var record = store.records.splice(at, 1)[0];
    record.gone = true;
    undo.push(function () { store.records.splice(at, 0, record); record.gone = false; });
    store.indexes.forEach(function (index) {
      indexKeys(index, content(record)).forEach(function (key) {
        var place = find(index.records, key, record.key), entry = index.records[place];
        if (!entry || entry.of !== record) return;
        index.records.splice(place, 1);
        undo.push(function () { index.records.splice(place, 0, entry); });
      });
    });
  }
  // A record with the same keys in all indexes takes the place of the old one.
  function exchange(store, at, record, undo) {
    var old = store.records[at], places = [], same = true;
    store.indexes.forEach(function (index) {
      var before = indexKeys(index, content(old)), after = indexKeys(index, record.value);
      same = same && before.length === after.length && before.every(function (key, n) {
        var place = find(index.records, key, old.key), entry = index.records[place];
        places.push(entry);
        return !compare(key, after[n]) && entry && entry.of === old;
      });
    });
    if (!same) return false;
    function put(now) { store.records[at] = now; places.forEach(function (entry) { entry.of = now; }); }
    put(record);
    old.gone = true;
    undo.push(function () { at = find(store.records, record.key); put(old); old.gone = false; });
    note(undo, 'put', store, record);
    return true;
  }
  function save(store, value, key, replace, undo) {
    if (store.auto) {
      var before = store.next;
      if (!key) {
        if (store.next > 9007199254740992) throw fail('ConstraintError', 'The key generator reached its end.');
        key = [1, store.next++];
        if (store.path !== null) inject(value, store.path, key);
      } else if (key[0] === 1 && key[1] >= store.next) store.next = Math.min(Math.floor(key[1]) + 1, 9007199254740993);
      undo.push(function () { store.next = before; });
    }
    var at = find(store.records, key), old = store.records[at];
    old = old && !compare(old.key, key);
    if (old && !replace) throw fail('ConstraintError', 'Key already exists in the object store.');
    var record = { key: key, value: value }, entries = [];
    if (old && exchange(store, at, record, undo)) return key;
    if (old) remove(store, at, undo);
    store.indexes.forEach(function (index) {
      indexKeys(index, value).forEach(function (one) {
        var place = find(index.records, one), found = index.records[place];
        if (index.unique && found && !compare(found.key, one)) throw fail('ConstraintError', "Unable to add key to index '" + index.name + "': at least one key does not satisfy the uniqueness requirements.");
        entries.push([index, one]);
      });
    });
    insert(store.records, at, record, undo);
    note(undo, 'put', store, record);
    entries.forEach(function (entry) {
      var list = entry[0].records;
      insert(list, find(list, entry[1], key), { key: entry[1], primary: key, of: record }, undo);
    });
    return key;
  }

  // Events go up from a request to its transaction and its database.
  function Handler(type, names) {
    names.split(' ').forEach(function (name) {
      Object.defineProperty(type.prototype, 'on' + name, {
        get: function () { return this[HANDLERS]['on' + name] || null; },
        set: function (value) {
          var own = this[HANDLERS];
          if (!own['on' + name]) { own.list = own.list.filter(function (one) { return !one.slot || one.type !== name; }); own.list.push({ type: name, slot: true }); }
          own['on' + name] = typeof value === 'function' ? value : null;
        }, enumerable: true, configurable: true
      });
    });
    Object.defineProperty(type.prototype, Symbol.toStringTag, { value: type.name, configurable: true });
  }
  class Target extends EventTarget {
    constructor(secret) {
      if (secret !== SECRET) throw new TypeError('Illegal constructor');
      super();
      Object.defineProperty(this, HANDLERS, { value: { list: [] } });
    }
    addEventListener(type, call, options) {
      if (!call) return;
      var capture = typeof options === 'object' && options ? !!options.capture : !!options, list = this[HANDLERS].list;
      type = String(type);
      if (list.some(function (one) { return one.type === type && one.call === call && one.capture === capture; })) return;
      var one = { type: type, call: call, capture: capture, once: !!(options && options.once) }, self = this;
      list.push(one);
      if (options && options.signal) options.signal.addEventListener('abort', function () { self.removeEventListener(type, call, capture); });
    }
    removeEventListener(type, call, options) {
      var capture = typeof options === 'object' && options ? !!options.capture : !!options, own = this[HANDLERS];
      own.list = own.list.filter(function (one) { return one.type !== type || one.call !== call || one.capture !== capture; });
    }
    dispatchEvent(event) { send(this, event, []); return !event.defaultPrevented; }
  }
  // Returns whether a handler threw.
  function send(target, event, parents) {
    var stopped = false, now = false, threw = false;
    var stop = event.stopPropagation, stopNow = event.stopImmediatePropagation;
    function own(name, value) { Object.defineProperty(event, name, { value: value, configurable: true, writable: true }); }
    own('target', target); own('srcElement', target);
    own('stopPropagation', function () { stopped = true; stop.call(event); });
    own('stopImmediatePropagation', function () { stopped = now = true; stopNow.call(event); });
    own('composedPath', function () { return [target].concat(parents); });
    function visit(at, phase, capture) {
      if (stopped) return;
      own('currentTarget', at); own('eventPhase', phase);
      at[HANDLERS].list.slice().forEach(function (one) {
        if (now || one.type !== event.type || phase !== 2 && !!one.capture !== capture) return;
        if (one.once) at.removeEventListener(one.type, one.call, one.capture);
        var call = one.slot ? at[HANDLERS]['on' + one.type] : one.call;
        if (!call) return;
        try {
          if (typeof call === 'function') { if (call.call(at, event) === false && one.slot) event.preventDefault(); } else call.handleEvent(event);
        } catch (error) { threw = true; w.reportError(error); }
      });
    }
    parents.slice().reverse().forEach(function (at) { visit(at, 1, true); });
    visit(target, 2, false);
    if (event.bubbles) parents.forEach(function (at) { visit(at, 3, false); });
    own('currentTarget', null); own('eventPhase', 0);
    return threw;
  }
  class IDBVersionChangeEvent extends Event {
    constructor(type, options) {
      super(type, options);
      var from = options && options.oldVersion || 0, to = options && options.newVersion;
      Object.defineProperty(this, 'oldVersion', { value: from, enumerable: true });
      Object.defineProperty(this, 'newVersion', { value: to === undefined ? null : to, enumerable: true });
    }
  }

  class IDBRequest extends Target {
    constructor(secret, source, transaction) {
      super(secret);
      this._ = { source: source, transaction: transaction, done: false, result: undefined, error: null };
      Object.defineProperty(this, '_', { enumerable: false });
    }
    get result() { ready(this); return this._.error ? undefined : this._.result; }
    get error() { ready(this); return this._.error; }
    get source() { return this._.source; }
    get transaction() { return this._.transaction; }
    get readyState() { return this._.done ? 'done' : 'pending'; }
  }
  function ready(request) { if (!request._.done) throw fail('InvalidStateError', 'The request has not finished.'); }
  Handler(IDBRequest, 'success error');
  class IDBOpenDBRequest extends IDBRequest {}
  Handler(IDBOpenDBRequest, 'blocked upgradeneeded');

  // Transactions (2.7)
  class IDBTransaction extends Target {
    constructor(secret, db, scope, mode, durability) {
      super(secret);
      Object.defineProperty(this, '_', { value: {
        db: db, scope: scope, mode: mode, durability: durability, queue: [], undo: [], log: [], error: null, stores: new Map(),
        active: true, started: false, state: 'open'
      } });
    }
    get db() { return this._.db; }
    get mode() { return this._.mode; }
    get durability() { return this._.durability; }
    get error() { return this._.error; }
    get objectStoreNames() { return names(this._.mode === 'versionchange' ? Array.from(this._.db._.base.stores.keys()) : this._.scope); }
    objectStore(name) {
      name = String(name);
      if (this._.state !== 'open') throw fail('InvalidStateError', 'The transaction has finished.');
      var store = this._.db._.base.stores.get(name);
      if (!store || this._.mode !== 'versionchange' && this._.scope.indexOf(name) < 0) throw fail('NotFoundError', 'The specified object store was not found.');
      return handle(this, store);
    }
    commit() { needActive(this); this._.active = false; this._.committing = true; pump(this._.db._.base); }
    abort() { if (this._.state !== 'open' || this._.committing) throw fail('InvalidStateError', 'The transaction has finished.'); abort(this, null); }
  }
  Handler(IDBTransaction, 'abort complete error');
  function handle(transaction, store) {
    var known = transaction._.stores.get(store);
    if (!known) transaction._.stores.set(store, known = new IDBObjectStore(SECRET, transaction, store));
    return known;
  }
  function needActive(transaction) {
    if (!transaction._.active || transaction._.state !== 'open') throw fail('TransactionInactiveError', 'The transaction is not active.');
  }
  function names(list) {
    var made = Object.create(DOMStringList.prototype);
    list.slice().sort().forEach(function (name, at) { made[at] = name; });
    Object.defineProperty(made, 'length', { value: list.length, configurable: true });
    Object.defineProperty(made, 'contains', { value: function (name) { return list.indexOf(String(name)) >= 0; }, configurable: true });
    Object.defineProperty(made, 'item', { value: function (at) { return this[at] === undefined ? null : this[at]; }, configurable: true });
    if (!made[Symbol.iterator]) Object.defineProperty(made, Symbol.iterator, { value: Array.prototype[Symbol.iterator], configurable: true });
    return made;
  }
  function ask(transaction, source, work, request) {
    request = request || new IDBRequest(SECRET, source, transaction);
    request._.done = false;
    transaction._.queue.push([request, work]);
    pump(transaction._.db._.base);
    return request;
  }
  // Whether an earlier transaction has to end first.
  function waits(base, transaction) {
    var own = transaction._;
    for (var i = 0; i < base.running.length; i++) {
      var other = base.running[i]._;
      if (other === own) return false;
      if (own.mode === 'readonly' && other.mode === 'readonly') continue;
      if (other.scope.some(function (name) { return own.scope.indexOf(name) >= 0; })) return true;
    }
    return false;
  }
  function pump(base) {
    if (base.pumping) return;
    base.pumping = true;
    later(function () {
      base.pumping = false;
      var step = null;
      // Every transaction has its turn.
      for (var i = 0; i < base.running.length && !step; i++) {
        var transaction = base.running[(base.turn + i) % base.running.length];
        if (!waits(base, transaction)) step = transaction;
      }
      if (!step) return;
      base.turn = (base.running.indexOf(step) + 1) % base.running.length;
      // What nobody listens to needs no task of its own.
      var start = performance.now();
      while (run(step) && step._.state === 'open' && performance.now() - start < 8);
      if (base.running.length) pump(base);
    });
  }
  function run(transaction) {
    var own = transaction._, next = own.queue.shift();
    own.active = false;
    if (!next) return void finish(transaction);
    var request = next[0], state = request._, undo = [];
    try { state.result = next[1](undo); state.error = null; } catch (error) {
      while (undo.length) undo.pop()();
      state.result = undefined; state.error = error;
    }
    for (var i = 0; i < undo.length; i++) own.undo.push(undo[i]);
    if (!state.error && undo.log) for (var n = 0; n < undo.log.length; n++) own.log.push(undo.log[n]);
    state.done = true;
    if (!state.error && !request[HANDLERS].list.length && !transaction[HANDLERS].list.some(hears) && !own.db[HANDLERS].list.some(hears)) return true;
    answer(transaction, request);
  }
  function hears(one) { return one.type === 'success' && one.capture; }
  function answer(transaction, request) {
    var own = transaction._, error = request._.error;
    var event = new Event(error ? 'error' : 'success', { bubbles: !!error, cancelable: !!error });
    // Active until the next task, so promises can go on with it.
    own.active = !own.committing;
    var threw = send(request, event, [transaction, own.db]);
    if (own.state !== 'open') return;
    if (threw) abort(transaction, fail('AbortError', 'An exception was thrown in an event handler.'));
    else if (error && !event.defaultPrevented) abort(transaction, error);
  }
  function leave(transaction, state) {
    var own = transaction._, base = own.db._.base;
    own.state = state; own.active = false;
    base.running.splice(base.running.indexOf(transaction), 1);
    base.turn = 0;
  }
  function finish(transaction) {
    if (!commit(transaction)) return abort(transaction, fail('QuotaExceededError', 'The changes could not be saved.'));
    leave(transaction, 'complete');
    transaction._.undo = [];
    send(transaction, new Event('complete'), [transaction._.db]);
    if (transaction._.after) transaction._.after(true);
  }
  function abort(transaction, error) {
    var own = transaction._, queue = own.queue;
    own.error = error; own.queue = [];
    while (own.undo.length) own.undo.pop()();
    leave(transaction, 'aborted');
    later(function () {
      queue.forEach(function (one) {
        one[0]._.done = true; one[0]._.result = undefined; one[0]._.error = fail('AbortError', 'The transaction was aborted, so the request cannot be fulfilled.');
        send(one[0], new Event('error', { bubbles: true, cancelable: true }), [transaction, own.db]);
      });
      send(transaction, new Event('abort', { bubbles: true }), [own.db]);
      if (own.after) own.after(false);
      pump(own.db._.base);
    });
  }

  // Ranges are [lower, upper, lowerOpen, upperOpen].
  class IDBKeyRange {
    constructor(secret, range) { if (secret !== SECRET) throw new TypeError('Illegal constructor'); Object.defineProperty(this, '_', { value: range }); }
    get lower() { return fromKey(this._[0]); }
    get upper() { return fromKey(this._[1]); }
    get lowerOpen() { return this._[2]; }
    get upperOpen() { return this._[3]; }
    includes(value) { return part([{ key: needKey(value) }], this._)[1] === 1 && part([{ key: needKey(value) }], this._)[0] === 0; }
    static only(value) { var key = needKey(value); return new IDBKeyRange(SECRET, [key, key, false, false]); }
    static lowerBound(value, open) { return new IDBKeyRange(SECRET, [needKey(value), null, !!open, true]); }
    static upperBound(value, open) { return new IDBKeyRange(SECRET, [null, needKey(value), true, !!open]); }
    static bound(lower, upper, lowerOpen, upperOpen) {
      lower = needKey(lower); upper = needKey(upper);
      var order = compare(lower, upper);
      if (order > 0 || !order && (lowerOpen || upperOpen)) throw fail('DataError', 'The lower key is greater than the upper key.');
      return new IDBKeyRange(SECRET, [lower, upper, !!lowerOpen, !!upperOpen]);
    }
  }
  function toRange(query, needed) {
    if (query instanceof IDBKeyRange) return query._;
    if (query === undefined || query === null) { if (!needed) return null; throw fail('DataError', 'No key or key range specified.'); }
    var key = needKey(query);
    return [key, key, false, false];
  }
  function count(value) {
    if (value === undefined) return Infinity;
    value = Number(value);
    if (!(value >= 0 && value <= 4294967295)) throw new TypeError('The count is out of range.');
    return Math.floor(value) || Infinity;
  }

  // What stores and indexes have in common.
  class Source {
    get name() { return this._.of.name; }
    get keyPath() { var path = this._.of.path; return Array.isArray(path) ? path.slice() : path; }
    get(query) { return read(this, query, true, function (list, at) { return at[0] < at[1] ? value(list[at[0]]) : undefined; }); }
    getKey(query) { return read(this, query, true, function (list, at) { return at[0] < at[1] ? fromKey(primary(list[at[0]])) : undefined; }); }
    getAll(query, most) { most = count(most); return read(this, query, false, function (list, at) { return list.slice(at[0], Math.min(at[1], at[0] + most)).map(value); }); }
    getAllKeys(query, most) { most = count(most); return read(this, query, false, function (list, at) { return list.slice(at[0], Math.min(at[1], at[0] + most)).map(function (one) { return fromKey(primary(one)); }); }); }
    count(query) { return read(this, query, false, function (list, at) { return at[1] - at[0]; }); }
    openCursor(query, direction) { return cursor(this, query, direction, true); }
    openKeyCursor(query, direction) { return cursor(this, query, direction, false); }
  }
  function value(record) { return clone(content(record.of || record)); }
  function primary(record) { return record.primary || record.key; }
  function check(source) {
    if (source._.of.deleted || source._.store && source._.store._.of.deleted) throw fail('InvalidStateError', 'The object store or index has been deleted.');
    needActive(source._.transaction);
  }
  function read(source, query, needed, work) {
    check(source);
    var range = toRange(query, needed);
    return ask(source._.transaction, source, function () { var list = source._.of.records; return work(list, part(list, range)); });
  }
  function change(store) {
    check(store);
    if (store._.transaction._.mode === 'readonly') throw fail('ReadOnlyError', 'The transaction is read-only.');
  }
  function upgrade(transaction) {
    if (transaction._.mode !== 'versionchange') throw fail('InvalidStateError', 'The database is not running a version change transaction.');
    needActive(transaction);
  }

  class IDBObjectStore extends Source {
    constructor(secret, transaction, of) {
      if (secret !== SECRET) throw new TypeError('Illegal constructor');
      super(); Object.defineProperty(this, '_', { value: { transaction: transaction, of: of, indexes: new Map() } });
    }
    get name() { return this._.of.name; }
    set name(name) {
      name = String(name); check(this); upgrade(this._.transaction);
      var stores = this._.transaction._.db._.base.stores, of = this._.of, old = of.name;
      if (name === old) return;
      if (stores.has(name)) throw fail('ConstraintError', 'An object store with the specified name already exists.');
      stores.delete(old); of.name = name; stores.set(name, of);
      this._.transaction._.undo.push(function () { stores.delete(name); of.name = old; stores.set(old, of); });
    }
    get transaction() { return this._.transaction; }
    get autoIncrement() { return this._.of.auto; }
    get indexNames() { return names(Array.from(this._.of.indexes.keys())); }
    add(value, key) { return put(this, value, key, arguments.length > 1 && key !== undefined, false); }
    put(value, key) { return put(this, value, key, arguments.length > 1 && key !== undefined, true); }
    delete(query) {
      change(this);
      var range = toRange(query, true), of = this._.of;
      return ask(this._.transaction, this, function (undo) { var at = part(of.records, range); for (var i = at[1]; i-- > at[0];) { note(undo, 'delete', of, of.records[i]); remove(of, i, undo); } });
    }
    clear() {
      change(this);
      var of = this._.of;
      return ask(this._.transaction, this, function (undo) {
        [of].concat(Array.from(of.indexes.values())).forEach(function (one) { var old = one.records; one.records = []; undo.push(function () { one.records = old; }); });
        note(undo, 'clear', of);
      });
    }
    index(name) {
      name = String(name);
      if (this._.of.deleted || this._.transaction._.state !== 'open') throw fail('InvalidStateError', 'The transaction has finished or the object store has been deleted.');
      var of = this._.of.indexes.get(name);
      if (!of) throw fail('NotFoundError', 'The specified index was not found.');
      var known = this._.indexes.get(of);
      if (!known) this._.indexes.set(of, known = new IDBIndex(SECRET, this, of));
      return known;
    }
    createIndex(name, path, options) {
      name = String(name); check(this); upgrade(this._.transaction);
      var of = this._.of, transaction = this._.transaction;
      if (of.indexes.has(name)) throw fail('ConstraintError', 'An index with the specified name already exists.');
      path = toPath(path); options = options || {};
      if (options.multiEntry && Array.isArray(path)) throw fail('InvalidAccessError', 'The keyPath argument was an array and the multiEntry option is true.');
      var made = { name: name, path: path, unique: !!options.unique, multi: !!options.multiEntry, records: [] };
      of.indexes.set(name, made);
      transaction._.undo.push(function () { of.indexes.delete(made.name); made.deleted = true; });
      // The existing records follow in order, behind the changes asked for.
      transaction._.queue.push([new IDBRequest(SECRET, this, transaction), function () {
        try {
          of.records.forEach(function (record) {
            indexKeys(made, content(record)).forEach(function (key) {
              var at = find(made.records, key, record.key), same = made.records[at] && made.records[at].of === record;
              if (same) return;
              var first = find(made.records, key), found = made.records[first];
              if (made.unique && found && !compare(found.key, key)) throw fail('ConstraintError', 'The index values are not unique.');
              made.records.splice(at, 0, { key: key, primary: record.key, of: record });
            });
          });
        } catch (error) { abort(transaction, error); }
      }]);
      pump(transaction._.db._.base);
      return this.index(name);
    }
    deleteIndex(name) {
      name = String(name); check(this); upgrade(this._.transaction);
      var indexes = this._.of.indexes, of = indexes.get(name);
      if (!of) throw fail('NotFoundError', 'The specified index was not found.');
      indexes.delete(name); of.deleted = true;
      this._.transaction._.undo.push(function () { indexes.set(name, of); of.deleted = false; });
    }
  }
  function put(store, value, key, given, replace) {
    change(store);
    var of = store._.of, transaction = store._.transaction, inside = of.path !== null;
    if (inside && given) throw fail('DataError', 'The object store uses in-line keys and the key parameter was provided.');
    if (!inside && !of.auto && !given) throw fail('DataError', 'The object store uses out-of-line keys and has no key generator and the key parameter was not provided.');
    key = given ? needKey(key) : null;
    transaction._.active = false;
    try { value = clone(value); } finally { transaction._.active = true; }
    if (inside) {
      var found = pick(value, of.path);
      if (found !== undefined) key = needKey(found);
      else if (!of.auto || !holds(value, of.path)) throw fail('DataError', "Evaluating the object store's key path did not yield a value.");
    }
    return ask(transaction, store, function (undo) { return fromKey(save(of, value, key, replace, undo)); });
  }

  class IDBIndex extends Source {
    constructor(secret, store, of) {
      if (secret !== SECRET) throw new TypeError('Illegal constructor');
      super(); Object.defineProperty(this, '_', { value: { store: store, transaction: store._.transaction, of: of } });
    }
    get name() { return this._.of.name; }
    set name(name) {
      name = String(name); check(this); upgrade(this._.transaction);
      var indexes = this._.store._.of.indexes, of = this._.of, old = of.name;
      if (name === old) return;
      if (indexes.has(name)) throw fail('ConstraintError', 'An index with the specified name already exists.');
      indexes.delete(old); of.name = name; indexes.set(name, of);
      this._.transaction._.undo.push(function () { indexes.delete(name); of.name = old; indexes.set(old, of); });
    }
    get objectStore() { return this._.store; }
    get multiEntry() { return this._.of.multi; }
    get unique() { return this._.of.unique; }
  }
  Object.defineProperty(IDBObjectStore.prototype, Symbol.toStringTag, { value: 'IDBObjectStore', configurable: true });
  Object.defineProperty(IDBIndex.prototype, Symbol.toStringTag, { value: 'IDBIndex', configurable: true });

  // Cursors (2.10)
  function cursor(source, query, direction, values) {
    check(source);
    direction = direction === undefined ? 'next' : String(direction);
    if (['next', 'nextunique', 'prev', 'prevunique'].indexOf(direction) < 0) throw new TypeError("The provided value '" + direction + "' is not a valid enum value of type IDBCursorDirection.");
    var range = toRange(query, false), state = { source: source, direction: direction, range: range, key: null, primary: null, values: values };
    var request = new IDBRequest(SECRET, source, source._.transaction);
    state.request = request;
    var made = new (values ? IDBCursorWithValue : IDBCursor)(SECRET, state);
    return ask(source._.transaction, source, function () { return step(made, null, null, 1); }, request);
  }
  function step(made, key, primaryKey, times) {
    var own = made._, list = own.source._.of.records, back = own.direction[0] === 'p', unique = own.direction.length > 4, store = !own.source._.store;
    var at = part(list, own.range), i = back ? at[1] - 1 : at[0], found = null;
    // Go behind the last one, which may be gone by now.
    if (own.key) {
      if (back) i = Math.min(i, (store || unique ? find(list, own.key) : find(list, own.key, own.primary)) - 1);
      else i = Math.max(i, store || unique ? find(list, own.key, null, true) : find(list, own.key, own.primary, true));
    }
    if (key) {
      if (back) i = Math.min(i, (primaryKey ? find(list, key, primaryKey, true) : find(list, key, null, true)) - 1);
      else i = Math.max(i, primaryKey ? find(list, key, primaryKey) : find(list, key));
    }
    while (times-- > 0) {
      if (found) i = back ? unique ? find(list, found.key) - 1 : i - 1 : unique ? find(list, found.key, null, true) : i + 1;
      if (i < at[0] || i >= at[1]) { found = null; break; }
      if (back && unique) i = find(list, list[i].key);
      found = list[i];
    }
    own.moved = false;
    if (!found) { own.key = own.primary = null; own.ended = true; own.value = undefined; return null; }
    own.key = found.key; own.primary = primary(found);
    own.shownKey = fromKey(own.key); own.shownPrimary = fromKey(own.primary);
    if (own.values) own.value = value(found);
    return made;
  }
  function move(made, work) {
    var own = made._;
    check(own.source);
    if (own.moved || own.ended) throw fail('InvalidStateError', 'The cursor is being iterated or has iterated past its end.');
    return function () { own.moved = true; ask(own.source._.transaction, own.source, work, own.request); };
  }
  class IDBCursor {
    constructor(secret, state) { if (secret !== SECRET) throw new TypeError('Illegal constructor'); Object.defineProperty(this, '_', { value: state }); }
    get source() { return this._.source; }
    get direction() { return this._.direction; }
    get key() { return this._.shownKey; }
    get primaryKey() { return this._.shownPrimary; }
    get request() { return this._.request; }
    advance(times) {
      times = Number(times);
      if (!(times >= 1 && times <= 4294967295)) throw new TypeError('A count argument with value 0 (zero) was supplied, must be greater than 0.');
      var self = this; move(this, function () { return step(self, null, null, Math.floor(times)); })();
    }
    continue(key) {
      var self = this, go = move(this, function () { return step(self, key, null, 1); }), own = this._;
      if (key === undefined) key = null;
      else {
        key = needKey(key);
        if (own.direction[0] === 'p' ? compare(key, own.key) >= 0 : compare(key, own.key) <= 0) throw fail('DataError', "The parameter is not beyond this cursor's position.");
      }
      go();
    }
    continuePrimaryKey(key, primaryKey) {
      var self = this, own = this._, go = move(this, function () { return step(self, key, primaryKey, 1); });
      if (!own.source._.store || own.direction.length > 4) throw fail('InvalidAccessError', 'The cursor does not support continuePrimaryKey.');
      key = needKey(key); primaryKey = needKey(primaryKey);
      var order = compare(key, own.key) || compare(primaryKey, own.primary);
      if (own.direction[0] === 'p' ? order >= 0 : order <= 0) throw fail('DataError', "The parameter is not beyond this cursor's position.");
      go();
    }
    update(value) {
      var store = place(this), key = this._.primary, of = store._.of;
      var tx = store._.transaction; tx._.active = false;
      try { value = clone(value); } finally { tx._.active = true; }
      if (of.path !== null) {
        var found = toKey(pick(value, of.path));
        if (!found || compare(found, key)) throw fail('DataError', "The effective object store of this cursor uses in-line keys and evaluating the key path results in a different value than the cursor's effective key.");
      }
      return ask(tx, this, function (undo) { return fromKey(save(of, value, key, true, undo)); });
    }
    delete() {
      var store = place(this), key = this._.primary, of = store._.of;
      return ask(store._.transaction, this, function (undo) { var at = part(of.records, [key, key, false, false]); if (at[0] < at[1]) { note(undo, 'delete', of, of.records[at[0]]); remove(of, at[0], undo); } });
    }
  }
  function place(made) {
    var own = made._, store = own.source._.store || own.source;
    check(own.source); change(store);
    if (own.moved || own.ended || !own.values) throw fail('InvalidStateError', 'The cursor is being iterated, has iterated past its end or is a key cursor.');
    return store;
  }
  Object.defineProperty(IDBCursor.prototype, Symbol.toStringTag, { value: 'IDBCursor', configurable: true });
  class IDBCursorWithValue extends IDBCursor { get value() { return this._.value; } }
  Object.defineProperty(IDBCursorWithValue.prototype, Symbol.toStringTag, { value: 'IDBCursorWithValue', configurable: true });

  // Databases (2.1)
  class IDBDatabase extends Target {
    constructor(secret, base) { super(secret); Object.defineProperty(this, '_', { value: { base: base, version: base.version, closed: false, upgrade: null } }); }
    get name() { return this._.base.name; }
    get version() { return this._.version; }
    get objectStoreNames() { return names(Array.from(this._.base.stores.keys())); }
    createObjectStore(name, options) {
      name = String(name);
      var transaction = this._.upgrade, stores = this._.base.stores;
      if (!transaction) throw fail('InvalidStateError', 'The database is not running a version change transaction.');
      needActive(transaction);
      var path = options && options.keyPath !== undefined && options.keyPath !== null ? toPath(options.keyPath) : null, auto = !!(options && options.autoIncrement);
      if (stores.has(name)) throw fail('ConstraintError', 'An object store with the specified name already exists.');
      if (auto && (path === '' || Array.isArray(path))) throw fail('InvalidAccessError', 'The autoIncrement option was set but the keyPath option was empty or an array.');
      var made = { name: name, path: path, auto: auto, next: 1, records: [], indexes: new Map() };
      stores.set(name, made);
      transaction._.undo.push(function () { stores.delete(made.name); made.deleted = true; });
      return handle(transaction, made);
    }
    deleteObjectStore(name) {
      name = String(name);
      var transaction = this._.upgrade, stores = this._.base.stores;
      if (!transaction) throw fail('InvalidStateError', 'The database is not running a version change transaction.');
      needActive(transaction);
      var of = stores.get(name);
      if (!of) throw fail('NotFoundError', 'The specified object store was not found.');
      stores.delete(name); of.deleted = true;
      transaction._.undo.push(function () { stores.set(name, of); of.deleted = false; });
    }
    transaction(scope, mode, options) {
      mode = mode === undefined ? 'readonly' : String(mode);
      if (this._.upgrade) throw fail('InvalidStateError', 'A version change transaction is running.');
      if (!this._.base.running.length) follow(this._.base);
      if (this._.closed) throw fail('InvalidStateError', 'The database connection is closing.');
      scope = typeof scope === 'object' && scope && scope[Symbol.iterator] ? Array.from(scope, String) : [String(scope)];
      var stores = this._.base.stores;
      if (scope.some(function (name) { return !stores.has(name); })) throw fail('NotFoundError', 'One of the specified object stores was not found.');
      if (!scope.length) throw fail('InvalidAccessError', 'The storeNames parameter was empty.');
      if (mode !== 'readonly' && mode !== 'readwrite') throw new TypeError("The provided value '" + mode + "' is not a valid enum value of type IDBTransactionMode.");
      return begin(this, scope.filter(function (name, at) { return scope.indexOf(name) === at; }), mode, options && options.durability || 'default');
    }
    close() { this._.closed = true; settle(this._.base); }
  }
  Handler(IDBDatabase, 'abort close error versionchange');
  // The file of a database starts with all of its content. Each transaction
  // adds what it has changed. Other pages of the origin may add as well.
  function note(undo, what, store, record) { (undo.log = undo.log || []).push([what, store, record]); }
  // One change as it stands in the file.
  function line(one) {
    var store = one[1], record = one[2];
    if (one[0] === 'clear') return ['clear', store.name];
    if (one[0] === 'delete') return ['delete', store.name, record.key];
    var raw = record.raw || journal('pack', record.value);
    if (!raw) return null;
    var keys = [];
    store.indexes.forEach(function (index) { keys.push(indexKeys(index, content(record))); });
    return ['put', store.name, record.key, raw, keys, store.next];
  }
  // Without a file, the content lives as long as the page.
  function forget(base) { base.file = 'none'; journal('remove', base.name); return true; }
  // Whether everything is safe, or nothing of it has to be.
  function commit(transaction) {
    var own = transaction._, base = own.db._.base, lines = [];
    if (own.mode === 'versionchange') { if (!kept) return true; base.file = null; return rewrite(base); }
    if (!own.log.length || !kept || base.file === 'none') return true;
    for (var i = 0; i < own.log.length; i++) {
      var one = own.log[i];
      // Replaced by a later one, or deleted.
      if (one[0] === 'put' && one[2].gone) continue;
      var made = line(one);
      if (!made) return forget(base);
      lines.push(made);
    }
    var end = journal('add', base.name, base.file, base.end, lines);
    if (end === null) {
      // Another page was faster. Its changes come first.
      if (!follow(base)) return false;
      apply(base, lines);
      end = journal('add', base.name, base.file, base.end, lines);
      // Undoing in the mixed content would not fit, so it is read again.
      if (!end) base.file = null;
    }
    if (!end) return false;
    base.end = end;
    if (end > base.limit) rewrite(base);
    return true;
  }
  function rewrite(base) {
    var stores = [], lines = [], good = true;
    base.stores.forEach(function (store) {
      var indexes = [];
      store.indexes.forEach(function (one) { indexes.push([one.name, one.path, one.unique, one.multi]); });
      stores.push([store.name, store.path, store.auto, store.next, indexes]);
      if (good) good = store.records.every(function (record) { var made = line(['put', store, record]); lines.push(made); return made; });
    });
    if (!good) return forget(base);
    var made = journal('write', base.name, base.file, base.end, base.version, stores, lines);
    if (!made) return false;
    base.file = made[0]; base.end = made[1]; base.limit = 2 * made[1] + 1048576;
    return true;
  }
  function apply(base, lines) {
    lines.forEach(function (one) {
      var store = base.stores.get(one[1]), undo = [];
      if (!store) return;
      if (one[0] === 'clear') { store.records = []; store.indexes.forEach(function (index) { index.records = []; }); return; }
      var at = find(store.records, one[2]), old = store.records[at];
      if (old && !compare(old.key, one[2])) remove(store, at, undo);
      if (one[0] !== 'put') return;
      var record = { key: one[2], raw: one[3] }, n = 0;
      store.records.splice(at, 0, record);
      store.next = Math.max(store.next, one[5]);
      store.indexes.forEach(function (index) {
        (one[4][n++] || []).forEach(function (key) { index.records.splice(find(index.records, key, one[2]), 0, { key: key, primary: one[2], of: record }); });
      });
    });
  }
  // Text that is the same for equal keys only.
  function mark(key) {
    if (key[0] === 5) return '5' + key[1].map(function (one) { one = mark(one); return one.length + ':' + one; }).join('');
    return key[0] + (key[0] === 4 ? Array.prototype.join.call(key[1]) : String(key[1]));
  }
  // The changes of a whole file without those that later ones replace.
  function newest(base, parts) {
    var seen = new Map(), left = [];
    for (var n = parts.length; n--;) for (var i = parts[n].length; i--;) {
      var one = parts[n][i], store = base.stores.get(one[1]), keys = seen.get(one[1]);
      if (!store) continue;
      if (one[0] === 'put') store.next = Math.max(store.next, one[5]);
      if (keys === null) continue;
      if (one[0] === 'clear') { seen.set(one[1], null); continue; }
      if (!keys) seen.set(one[1], keys = new Set());
      var key = mark(one[2]);
      if (keys.has(key)) continue;
      keys.add(key);
      if (one[0] === 'put') left.push(one);
    }
    return left.reverse();
  }
  // Reads what other pages have added. False if the database is no longer the
  // one that the connections of this page have opened.
  function follow(base) {
    if (!kept || base.file === 'none') return true;
    var news = journal('read', base.name, base.file, base.end);
    if (!news) return true;
    var same = true;
    if (news.file !== base.file) {
      var old = base.stores;
      same = base.version === (news.version || 0);
      base.stores = new Map();
      base.version = news.version || 0;
      (news.stores || []).forEach(function (one) {
        // Handles of a page stay valid if only the file is a new one.
        var store = same && old.get(one[0]) || { indexes: new Map() }, indexes = new Map();
        store.name = one[0]; store.path = one[1]; store.auto = one[2]; store.next = one[3]; store.records = [];
        one[4].forEach(function (index) {
          var made = store.indexes.get(index[0]) || {};
          made.name = index[0]; made.path = index[1]; made.unique = index[2]; made.multi = index[3]; made.records = [];
          indexes.set(made.name, made);
        });
        store.indexes = indexes;
        base.stores.set(store.name, store);
      });
      if (!same) base.connections.forEach(function (db) {
        if (db._.closed) return;
        db._.closed = true;
        later(function () { send(db, new Event('close'), []); });
      });
      base.limit = 2 * news.end + 1048576;
    }
    base.file = news.file; base.end = news.end;
    if (news.stores) apply(base, newest(base, news.lines));
    else news.lines.forEach(function (lines) { apply(base, lines); });
    settle(base);
    return same;
  }
  function begin(db, scope, mode, durability) {
    var made = new IDBTransaction(SECRET, db, scope, mode, durability);
    db._.base.running.push(made);
    pump(db._.base);
    return made;
  }

  // Opening and deleting wait for each other and for old connections.
  function base(name) {
    var known = databases.get(name);
    if (!known) databases.set(name, known = { name: name, version: 0, stores: new Map(), connections: new Set(), running: [], turn: 0, waiting: [], busy: false, file: null, end: 0, limit: 0 });
    return known;
  }
  function settle(base) {
    base.connections.forEach(function (db) {
      if (db._.closed && !base.running.some(function (one) { return one._.db === db; })) base.connections.delete(db);
    });
    if (base.blocked && !base.connections.size) { var go = base.blocked; base.blocked = null; later(go); }
  }
  function queue(base, work) { base.waiting.push(work); if (!base.busy) proceed(base); }
  function proceed(base) {
    var work = base.waiting.shift();
    base.busy = !!work;
    if (work) later(function () { work(function () { proceed(base); }); });
  }
  // Asks the other connections to close and goes on once they are gone.
  function alone(base, request, version, go) {
    base.connections.forEach(function (db) {
      if (!db._.closed) send(db, new IDBVersionChangeEvent('versionchange', { oldVersion: base.version, newVersion: version }), []);
    });
    base.blocked = go;
    settle(base);
    if (!base.blocked) return;
    later(function () {
      settle(base);
      if (base.blocked === go) send(request, new IDBVersionChangeEvent('blocked', { oldVersion: base.version, newVersion: version }), []);
    });
  }
  function done(request, type, result, error) {
    request._.done = true; request._.result = result; request._.error = error || null;
    send(request, type || new Event(error ? 'error' : 'success', { bubbles: !!error, cancelable: !!error }), []);
  }
  class IDBFactory {
    constructor(secret) { if (secret !== SECRET) throw new TypeError('Illegal constructor'); }
    open(name, version) {
      if (!arguments.length) throw new TypeError("Failed to execute 'open' on 'IDBFactory': 1 argument required, but only 0 present.");
      name = String(name);
      if (version !== undefined) {
        version = Number(version);
        if (!(version >= 1 && version <= 9007199254740991)) throw new TypeError("Failed to execute 'open' on 'IDBFactory': The version provided must not be 0.");
        version = Math.floor(version);
      }
      var request = new IDBOpenDBRequest(SECRET, null, null), store = base(name);
      queue(store, function (next) {
        if (!store.running.length) follow(store);
        var wanted = version === undefined ? store.version || 1 : version;
        if (wanted < store.version) { done(request, null, undefined, fail('VersionError', 'The requested version (' + wanted + ') is less than the existing version (' + store.version + ').')); return next(); }
        if (wanted === store.version) { var db = connect(store); done(request, null, db); return next(); }
        alone(store, request, wanted, function () { change(store, request, wanted, next); });
      });
      function connect(store) { var db = new IDBDatabase(SECRET, store); store.connections.add(db); return db; }
      function change(store, request, wanted, next) {
        var old = store.version;
        store.version = wanted;
        var db = connect(store), transaction = begin(db, [], 'versionchange', 'default');
        db._.upgrade = request._.transaction = transaction;
        transaction._.undo.push(function () { store.version = db._.version = old; });
        transaction._.after = function (good) {
          db._.upgrade = request._.transaction = null;
          if (good && !db._.closed) done(request, null, db);
          else {
            db._.closed = true; settle(store);
            done(request, null, undefined, fail('AbortError', good ? 'The connection was closed.' : 'Version change transaction was aborted in upgradeneeded event handler.'));
          }
          next();
        };
        // The first event counts as a step of the transaction.
        request._.done = true; request._.result = db;
        var threw = send(request, new IDBVersionChangeEvent('upgradeneeded', { oldVersion: old, newVersion: wanted }), []);
        if (threw && transaction._.state === 'open') abort(transaction, fail('AbortError', 'An exception was thrown in an event handler.'));
      }
      return request;
    }
    deleteDatabase(name) {
      name = String(name);
      var request = new IDBOpenDBRequest(SECRET, null, null), store = base(name);
      queue(store, function (next) {
        if (!store.running.length) follow(store);
        alone(store, request, null, function () {
          var old = store.version;
          store.version = 0; store.stores = new Map(); store.file = null; store.end = 0;
          journal('remove', name);
          done(request, new IDBVersionChangeEvent('success', { oldVersion: old, newVersion: null }), undefined);
          next();
        });
      });
      return request;
    }
    databases() {
      var list = [];
      databases.forEach(function (one) { if (one.version) list.push({ name: one.name, version: one.version }); });
      (kept ? journal('names') : []).forEach(function (one) {
        if (!list.some(function (known) { return known.name === one[0]; })) list.push({ name: one[0], version: one[1] });
      });
      return Promise.resolve(list);
    }
    cmp(a, b) { return compare(needKey(a), needKey(b)); }
  }
  Object.defineProperty(IDBFactory.prototype, Symbol.toStringTag, { value: 'IDBFactory', configurable: true });
  Object.defineProperty(IDBKeyRange.prototype, Symbol.toStringTag, { value: 'IDBKeyRange', configurable: true });
  [IDBFactory, IDBDatabase, IDBTransaction, IDBObjectStore, IDBIndex, IDBRequest, IDBOpenDBRequest, IDBKeyRange, IDBCursor, IDBCursorWithValue, IDBVersionChangeEvent]
    .forEach(function (type) { define(type.name, type); });
  define('indexedDB', new IDBFactory(SECRET));
})(globalThis);
