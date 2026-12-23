// Members of the built-in objects that pages rarely call.
(function () {
  'use strict';
  function define(target, members) {
    Object.getOwnPropertyNames(members).forEach(function (name) {
      Object.defineProperty(target, name, { value: members[name], writable: true, enumerable: false, configurable: true });
    });
  }
  function accessor(kind) {
    return function (name, callback) {
      if (typeof callback !== 'function') throw new TypeError('The accessor must be a function');
      var descriptor = { enumerable: true, configurable: true }; descriptor[kind] = callback;
      Object.defineProperty(Object(this), name, descriptor);
    };
  }
  function lookup(kind) {
    return function (name) {
      for (var object = Object(this); object; object = Object.getPrototypeOf(object)) {
        var descriptor = Object.getOwnPropertyDescriptor(object, name); if (descriptor) return descriptor[kind];
      }
    };
  }
  [['__defineGetter__', accessor('get')], ['__defineSetter__', accessor('set')], ['__lookupGetter__', lookup('get')], ['__lookupSetter__', lookup('set')]].forEach(function (entry) {
    Object.defineProperty(Object.prototype, entry[0], { value: entry[1], writable: true, enumerable: false, configurable: true });
  });

  define(Array.prototype, { toLocaleString() {
    var options = arguments, out = [];
    for (var i = 0; i < this.length; i++) out.push(this[i] == null ? '' : String(this[i].toLocaleString.apply(this[i], options)));
    return out.join(',');
  } });
  define(String.prototype, { trimRight: String.prototype.trimEnd });
  define(Date.prototype, { setYear(year) { year = Math.trunc(+year); return this.setFullYear(year >= 0 && year <= 99 ? 1900 + year : year); } });

  // ECMAScript 22.2.5.1: escape what could join an earlier token or has a meaning.
  define(RegExp, { escape(text) {
    if (typeof text !== 'string') throw new TypeError('RegExp.escape needs a string');
    var names = { '\t': '\\t', '\n': '\\n', '\v': '\\v', '\f': '\\f', '\r': '\\r' };
    return Array.from(text).map(function (c, i) {
      if (i === 0 && /[0-9A-Za-z]/.test(c)) return '\\x' + c.charCodeAt(0).toString(16);
      if (/[\^$\\.*+?()[\]{}|\/]/.test(c)) return '\\' + c;
      if (names[c]) return names[c];
      if (/[,\-=<>#&!%:;@~'`"\s]/.test(c)) { var code = c.charCodeAt(0); return code < 256 ? '\\x' + code.toString(16).padStart(2, '0') : '\\u' + code.toString(16).padStart(4, '0'); }
      return c;
    }).join('');
  } });
  define(Error, { isError(value) { return Object.prototype.toString.call(value) === '[object Error]'; } });

  define(Iterator, { concat() {
    var sources = Array.from(arguments).map(function (item) {
      var open = item !== null && typeof item === 'object' ? item[Symbol.iterator] : undefined;
      if (typeof open !== 'function') throw new TypeError('Iterator.concat needs iterable objects');
      return { [Symbol.iterator]: function () { return open.call(item); } };
    });
    return (function* () { for (var source of sources) yield* source; })();
  } });

  // Sum of doubles with one rounding (Shewchuk): keep partial sums without overlap.
  define(Math, { sumPrecise(items) {
    var parts = [], special = 0, count = 0, negativeZero = true;
    for (var x of items) {
      if (typeof x !== 'number') throw new TypeError('Math.sumPrecise needs numbers');
      count++; if (!Object.is(x, -0)) negativeZero = false;
      if (!isFinite(x)) { special += x; continue; }
      var used = 0;
      for (var y of parts) {
        if (Math.abs(x) < Math.abs(y)) { var swap = x; x = y; y = swap; }
        var high = x + y, low = y - (high - x); if (low) parts[used++] = low; x = high;
      }
      parts.length = used; parts.push(x);
    }
    if (special !== 0 || special !== special) return special;
    if (!count || negativeZero) return -0;
    var n = parts.length, sum = parts[--n], rest = 0;
    while (n > 0) { var before = sum, next = parts[--n]; sum = before + next; rest = next - (sum - before); if (rest) break; }
    // Half way between two doubles the next part decides.
    if (n > 0 && (rest < 0 && parts[n - 1] < 0 || rest > 0 && parts[n - 1] > 0)) { var twice = rest * 2, up = sum + twice; if (twice === up - sum) sum = up; }
    return sum;
  }, f16round(x) {
    x = +x; if (!isFinite(x) || x === 0) return x;
    var size = Math.abs(x), exponent = Math.max(Math.floor(Math.log2(size)), -14), step = Math.pow(2, exponent - 10);
    if (size < Math.pow(2, exponent) && exponent > -14) step /= 2;
    var units = size / step, low = Math.floor(units), rest = units - low;
    if (rest > 0.5 || rest === 0.5 && low % 2) low++;
    var value = low * step; return (x < 0 ? -1 : 1) * (value >= 65536 ? Infinity : value);
  } });

  [Map, WeakMap].forEach(function (Class) {
    define(Class.prototype, {
      getOrInsert(key, value) { if (this.has(key)) return this.get(key); this.set(key, value); return value; },
      getOrInsertComputed(key, compute) {
        if (typeof compute !== 'function') throw new TypeError('The second argument must be a function');
        if (this.has(key)) return this.get(key); var value = compute(key); this.set(key, value); return value;
      },
    });
  });

  function bytes(view) { if (!(view instanceof Uint8Array)) throw new TypeError('Expected a Uint8Array'); return view; }
  function decode(text, options) {
    if (typeof text !== 'string') throw new TypeError('Expected a string');
    options = options || {}; text = text.replace(/[\t\n\f\r ]/g, '');
    if (options.alphabet === 'base64url') { if (/[+\/]/.test(text)) throw new SyntaxError('Invalid base64 text'); text = text.replace(/-/g, '+').replace(/_/g, '/'); }
    if (/[^A-Za-z0-9+\/=]/.test(text)) throw new SyntaxError('Invalid base64 text');
    try { var raw = atob(text); } catch (e) { throw new SyntaxError('Invalid base64 text'); }
    return Uint8Array.from(raw, function (c) { return c.charCodeAt(0); });
  }
  function unhex(text) {
    if (typeof text !== 'string') throw new TypeError('Expected a string');
    if (text.length % 2 || /[^0-9a-f]/i.test(text)) throw new SyntaxError('Invalid hexadecimal text');
    return Uint8Array.from(text.match(/../g) || [], function (pair) { return parseInt(pair, 16); });
  }
  define(Uint8Array, { fromBase64(text, options) { return decode(text, options); }, fromHex(text) { return unhex(text); } });
  define(Uint8Array.prototype, {
    toBase64(options) {
      options = options || {}; var raw = ''; bytes(this).forEach(function (b) { raw += String.fromCharCode(b); });
      raw = btoa(raw); if (options.alphabet === 'base64url') raw = raw.replace(/\+/g, '-').replace(/\//g, '_');
      return options.omitPadding ? raw.replace(/=+$/, '') : raw;
    },
    toHex() { return Array.from(bytes(this), function (b) { return b.toString(16).padStart(2, '0'); }).join(''); },
    setFromHex(text) {
      var data = unhex(text), n = Math.min(bytes(this).length, data.length); this.set(data.subarray(0, n)); return { read: n * 2, written: n };
    },
  });
})();
