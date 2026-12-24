(function (w) {
  'use strict';
  function define(target, name, value) { Object.defineProperty(target, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  var hash = w.__digest;
  var BLOCK = { 'SHA-1': 64, 'SHA-256': 64, 'SHA-384': 128, 'SHA-512': 128 };
  function bytes(data) {
    if (data instanceof ArrayBuffer) return Array.from(new Uint8Array(data));
    if (data && data.buffer instanceof ArrayBuffer) return Array.from(new Uint8Array(data.buffer, data.byteOffset, data.byteLength));
    throw new TypeError("The provided value is not of type '(ArrayBuffer or ArrayBufferView)'.");
  }
  function name(algorithm) {
    var text = String(typeof algorithm === 'object' && algorithm ? algorithm.name : algorithm).toUpperCase();
    return text;
  }
  function unsupported() { return new DOMException('Algorithm: Unrecognized name', 'NotSupportedError'); }
  function digest(algorithm, data) { var id = name(algorithm); if (!BLOCK[id]) throw unsupported(); return hash(id, data); }
  function buffer(list) { return new Uint8Array(list).buffer; }
  function hmac(id, key, data) {
    var size = BLOCK[id]; if (key.length > size) key = hash(id, key);
    key = key.slice(); while (key.length < size) key.push(0);
    var inner = key.map(function (b) { return b ^ 0x36; }), outer = key.map(function (b) { return b ^ 0x5c; });
    return hash(id, outer.concat(hash(id, inner.concat(data))));
  }
  class CryptoKey { constructor() { throw new TypeError('Illegal constructor'); } }
  function makeKey(type, extractable, algorithm, usages, raw) {
    var key = Object.create(CryptoKey.prototype);
    define(key, '_raw', raw); key.type = type; key.extractable = !!extractable; key.algorithm = algorithm; key.usages = Array.from(usages);
    return key;
  }
  function allow(key, usage) { if (key.usages.indexOf(usage) < 0) throw new DOMException('key.usages does not permit this operation', 'InvalidAccessError'); }
  function url(list) { return btoa(String.fromCharCode.apply(null, list)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, ''); }
  function unurl(text) { return Array.from(atob(text.replace(/-/g, '+').replace(/_/g, '/')), function (c) { return c.charCodeAt(0); }); }
  function pbkdf2(id, password, salt, rounds, length) {
    var out = [];
    for (var block = 1; out.length < length; block++) {
      var u = hmac(id, password, salt.concat([block >>> 24, block >>> 16 & 255, block >>> 8 & 255, block & 255])), t = u.slice();
      for (var i = 1; i < rounds; i++) { u = hmac(id, password, u); for (var j = 0; j < t.length; j++) t[j] ^= u[j]; }
      out = out.concat(t);
    }
    return out.slice(0, length);
  }
  function hkdf(id, secret, salt, info, length) {
    var key = hmac(id, salt.length ? salt : hash(id, []).map(function () { return 0; }), secret), out = [], t = [];
    for (var i = 1; out.length < length; i++) { t = hmac(id, key, t.concat(info, [i])); out = out.concat(t); }
    return out.slice(0, length);
  }
  function bits(algorithm, key, length) {
    var id = name(algorithm.hash);
    if (name(algorithm) === 'PBKDF2') return pbkdf2(id, key._raw, bytes(algorithm.salt), algorithm.iterations, length / 8);
    if (name(algorithm) === 'HKDF') return hkdf(id, key._raw, bytes(algorithm.salt), bytes(algorithm.info), length / 8);
    throw unsupported();
  }
  // Hashing, HMAC and the key derivations built on it. Other algorithms are
  // reported as unsupported, as the standard asks for unknown names.
  class SubtleCrypto {
    async digest(algorithm, data) { return buffer(digest(algorithm, bytes(data))); }
    async importKey(format, data, algorithm, extractable, usages) {
      var id = name(algorithm);
      if (['HMAC', 'PBKDF2', 'HKDF'].indexOf(id) < 0) throw unsupported();
      var raw = format === 'jwk' ? unurl(data.k) : format === 'raw' ? bytes(data) : null;
      if (!raw) throw new DOMException('Unsupported key format', 'NotSupportedError');
      return makeKey('secret', extractable, id === 'HMAC' ? { name: id, hash: { name: name(algorithm.hash) }, length: raw.length * 8 } : { name: id }, usages, raw);
    }
    async exportKey(format, key) {
      if (!key.extractable) throw new DOMException('key is not extractable', 'InvalidAccessError');
      if (format === 'raw') return buffer(key._raw);
      if (format === 'jwk') return { kty: 'oct', k: url(key._raw), alg: 'HS' + key.algorithm.hash.name.slice(4), key_ops: key.usages.slice(), ext: true };
      throw new DOMException('Unsupported key format', 'NotSupportedError');
    }
    async generateKey(algorithm, extractable, usages) {
      if (name(algorithm) !== 'HMAC') throw unsupported();
      var id = name(algorithm.hash), raw = new Uint8Array((algorithm.length || BLOCK[id] * 8) / 8); crypto.getRandomValues(raw);
      return makeKey('secret', extractable, { name: 'HMAC', hash: { name: id }, length: raw.length * 8 }, usages, Array.from(raw));
    }
    async sign(algorithm, key, data) { if (name(algorithm) !== 'HMAC') throw unsupported(); allow(key, 'sign'); return buffer(hmac(key.algorithm.hash.name, key._raw, bytes(data))); }
    async verify(algorithm, key, signature, data) {
      if (name(algorithm) !== 'HMAC') throw unsupported(); allow(key, 'verify');
      var a = hmac(key.algorithm.hash.name, key._raw, bytes(data)), b = bytes(signature), diff = a.length ^ b.length;
      for (var i = 0; i < a.length; i++) diff |= a[i] ^ b[i];
      return diff === 0;
    }
    async deriveBits(algorithm, key, length) { allow(key, 'deriveBits'); return buffer(bits(algorithm, key, length)); }
    async deriveKey(algorithm, key, derived, extractable, usages) {
      allow(key, 'deriveKey');
      return this.importKey('raw', buffer(bits(algorithm, key, derived.length || BLOCK[name(derived.hash)] * 8)), derived, extractable, usages);
    }
  }
  ['encrypt', 'decrypt', 'wrapKey', 'unwrapKey'].forEach(function (method) {
    define(SubtleCrypto.prototype, method, ({ [method]: async function () { throw unsupported(); } })[method]);
  });
  define(w, 'SubtleCrypto', SubtleCrypto); define(w, 'CryptoKey', CryptoKey);
  define(crypto, 'subtle', w.isSecureContext ? new SubtleCrypto() : undefined);
})(globalThis);
