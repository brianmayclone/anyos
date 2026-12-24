(function (w) {
  'use strict';
  function hidden(target, name, value) { Object.defineProperty(target, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  function define(name, value) { var old = Object.getOwnPropertyDescriptor(w, name); if (old && !old.get) return; hidden(w, name, value); }
  var native = w.__workers, tagOf = Object.prototype.toString, own = Object.keys, isView = ArrayBuffer.isView;
  function refuse(what) { throw new DOMException(what + ' could not be cloned.', 'DataCloneError'); }

  // A message crosses between two engines as nested lists of plain values.
  // Objects are numbered in the order they are met, so shared and circular
  // references stay what they are.
  function encode(value) {
    var seen = new Map();
    function list(items) { var out = []; for (var i = 0; i < items.length; i++) out.push(one(items[i])); return out; }
    function one(value) {
      if (typeof value === 'function') refuse(String(value).slice(0, 60));
      if (typeof value === 'symbol') refuse(String(value));
      if (value === null || typeof value !== 'object') return value;
      var known = seen.get(value);
      if (known !== undefined) return ['ref', known];
      seen.set(value, seen.size);
      if (Array.isArray(value)) {
        var names = own(value), dense = names.length === value.length;
        return dense ? ['list', list(value)] : ['sparse', value.length, names, list(names.map(function (n) { return value[n]; }))];
      }
      if (isView(value)) {
        var kind = value instanceof DataView ? 'DataView' : value[Symbol.toStringTag];
        return ['view', kind, one(value.buffer), value.byteOffset, kind === 'DataView' ? value.byteLength : value.length];
      }
      if (value instanceof ArrayBuffer) return ['buffer', native('bytes', value)];
      if (value instanceof Date) return ['date', value.getTime()];
      if (value instanceof RegExp) return ['regexp', value.source, value.flags];
      if (value instanceof Map) { var pairs = Array.from(value); return ['map', list(pairs.map(function (p) { return p[0]; })), list(pairs.map(function (p) { return p[1]; }))]; }
      if (value instanceof Set) return ['set', list(Array.from(value))];
      if (value instanceof Error) return ['error', String(value.name), String(value.message), String(value.stack || '')];
      if (value instanceof Number || value instanceof String || value instanceof Boolean) return ['boxed', value.valueOf()];
      if (typeof ImageData === 'function' && value instanceof ImageData) return ['image', one(value.data), value.width, value.height];
      var tag = tagOf.call(value).slice(8, -1);
      if (tag !== 'Object' && !(Symbol.toStringTag in value && Object.getPrototypeOf(value) !== null && own(value).length)) refuse('#<' + tag + '>');
      var keys = own(value);
      return ['object', keys, list(keys.map(function (k) { return value[k]; }))];
    }
    return one(value);
  }
  function decode(value) {
    var met = [];
    function keep(at, object) { met[at] = object; return object; }
    function one(value) {
      if (!Array.isArray(value)) return value;
      if (value[0] === 'ref') return met[value[1]];
      var at = met.length++, i, out;
      switch (value[0]) {
        case 'list': out = keep(at, []); for (i = 0; i < value[1].length; i++) out.push(one(value[1][i])); return out;
        case 'sparse': out = keep(at, []); out.length = value[1]; for (i = 0; i < value[2].length; i++) out[value[2][i]] = one(value[3][i]); return out;
        case 'view': out = one(value[2]); return keep(at, new w[value[1]](out, value[3], value[4]));
        case 'buffer': return keep(at, value[1]);
        case 'date': return keep(at, new Date(value[1]));
        case 'regexp': return keep(at, new RegExp(value[1], value[2]));
        case 'map': out = keep(at, new Map());
          var keys = value[1].map(one); value[2].map(one).forEach(function (v, i) { out.set(keys[i], v); }); return out;
        case 'set': out = keep(at, new Set()); value[1].forEach(function (v) { out.add(one(v)); }); return out;
        case 'error': var type = /^(Eval|Range|Reference|Syntax|Type|URI)Error$/.test(value[1]) ? w[value[1]] : Error;
          out = keep(at, new type(value[2])); hidden(out, 'stack', value[3]); return out;
        case 'boxed': return keep(at, Object(value[1]));
        case 'image': out = one(value[1]); return keep(at, new ImageData(out, value[2], value[3]));
        default: out = keep(at, {});
          for (i = 0; i < value[1].length; i++) Object.defineProperty(out, value[1][i], { value: one(value[2][i]), writable: true, enumerable: true, configurable: true });
          return out;
      }
    }
    return one(value);
  }
  function checkTransfer(options) {
    var list = Array.isArray(options) ? options : options && options.transfer;
    // Ports cannot reach another engine yet. Saying so beats a dead port.
    if (list) Array.from(list).forEach(function (item) { if (!(item instanceof ArrayBuffer)) refuse('A transferred ' + tagOf.call(item).slice(8, -1)); });
  }
  function handler(proto, type) {
    var slot = '__on' + type;
    Object.defineProperty(proto, 'on' + type, {
      get: function () { return this[slot] || null; },
      set: function (f) {
        if (!Object.prototype.hasOwnProperty.call(this, slot)) this.addEventListener(type, function (event) { var f = this[slot]; if (f) return f.call(this, event); });
        hidden(this, slot, typeof f === 'function' ? f : null);
      }, enumerable: true, configurable: true
    });
  }

  class Worker extends EventTarget {
    constructor(url, options) {
      if (arguments.length < 1) throw new TypeError("Failed to construct 'Worker': 1 argument required, but only 0 present.");
      super();
      var address, module = !!options && options.type === 'module', worker = this;
      try { address = new URL(String(url), w.location.href).href; } catch (e) { throw new DOMException("Failed to construct 'Worker': the URL '" + url + "' is invalid.", 'SyntaxError'); }
      if (!/^(blob|data):/.test(address) && new URL(address).origin !== w.location.origin) {
        throw new DOMException("Failed to construct 'Worker': Script at '" + address + "' cannot be accessed from origin '" + w.location.origin + "'.", 'SecurityError');
      }
      var id = native('create', this, options && options.name !== undefined ? String(options.name) : '');
      hidden(this, '__id', id);
      w.fetch(address).then(function (response) {
        if (!response.ok) throw new Error('status ' + response.status);
        return response.text().then(function (text) { native('run', id, text, response.url || address, module); });
      }).catch(function () { native('stop', id); worker.dispatchEvent(new Event('error')); });
    }
    postMessage(message, options) { checkTransfer(options); native('post', this.__id, encode(message)); }
    terminate() { native('stop', this.__id); }
  }
  ['message', 'messageerror', 'error'].forEach(function (type) { handler(Worker.prototype, type); });
  Object.defineProperty(Worker.prototype, Symbol.toStringTag, { value: 'Worker', configurable: true });
  define('Worker', Worker);
  define('__workerCodec', {
    encode: encode, decode: decode, checkTransfer: checkTransfer,
    receive: function (worker, kind, data, file, line) {
      if (kind === 'message') worker.dispatchEvent(new MessageEvent('message', { data: decode(data) }));
      else worker.dispatchEvent(new ErrorEvent('error', { message: data, filename: file, lineno: line, cancelable: true }));
    }
  });
})(globalThis);
