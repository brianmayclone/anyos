// https://www.w3.org/TR/webcrypto-2/
// Digests, HMAC, PBKDF2, HKDF, AES, RSA and the curves P-256 and P-384. Other
// algorithms are reported as unsupported, as the standard asks for.
(function (w) {
  'use strict';
  function define(target, name, value) { Object.defineProperty(target, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  var native = w.__crypto, random = crypto.getRandomValues.bind(crypto);
  var BLOCK = { 'SHA-1': 64, 'SHA-256': 64, 'SHA-384': 128, 'SHA-512': 128 };
  var CURVE = { 'P-256': 32, 'P-384': 48 };
  var AES = { 'AES-CTR': 'CTR', 'AES-CBC': 'CBC', 'AES-GCM': 'GCM', 'AES-KW': 'KW' };
  // What the names of keys in the JSON format begin with.
  var RSA = { 'RSA-OAEP': 'RSA-OAEP', 'RSA-PSS': 'PS', 'RSASSA-PKCS1-v1_5': 'RS' };
  var KNOWN = ['HMAC', 'PBKDF2', 'HKDF', 'ECDSA', 'ECDH'].concat(Object.keys(AES), Object.keys(BLOCK), Object.keys(RSA));
  var USAGES = ['encrypt', 'decrypt', 'sign', 'verify', 'deriveKey', 'deriveBits', 'wrapKey', 'unwrapKey'];
  // The bytes of a key are never within reach of the page.
  var secrets = new WeakMap(), secretOf = secrets.get.bind(secrets), keep = secrets.set.bind(secrets);

  function fail(name, message) { throw new DOMException(message || 'The operation failed for an operation-specific reason', name); }
  function unsupported() { fail('NotSupportedError', 'Algorithm: Unrecognized name'); }
  function done(result) { if (result === null) fail('OperationError'); return result; }
  function bytes(data, what) {
    if (data instanceof ArrayBuffer || ArrayBuffer.isView(data) || data && Object.prototype.toString.call(data) === '[object ArrayBuffer]') return data;
    throw new TypeError((what || 'The provided value') + " is not of type '(ArrayBuffer or ArrayBufferView)'.");
  }
  function size(data) { return bytes(data).byteLength; }
  function member(algorithm, name) {
    if (algorithm[name] === undefined) throw new TypeError("Failed to read the '" + name + "' property from 'Algorithm': Required member is undefined.");
    return algorithm[name];
  }
  function normal(algorithm) {
    var isObject = typeof algorithm === 'object' && algorithm !== null;
    var name = String(isObject ? member(algorithm, 'name') : algorithm).toUpperCase();
    var found = KNOWN.find(function (known) { return known.toUpperCase() === name; });
    return found || unsupported();
  }
  function hashOf(algorithm) { var id = normal(member(algorithm, 'hash')); return BLOCK[id] ? id : unsupported(); }
  function curveOf(algorithm) { var id = String(member(algorithm, 'namedCurve')); return CURVE[id] ? id : fail('NotSupportedError', 'Unrecognized namedCurve'); }

  class CryptoKey {
    constructor(token, type, extractable, algorithm, usages, raw) {
      if (token !== secrets) throw new TypeError('Illegal constructor');
      keep(this, { type: type, extractable: !!extractable, algorithm: algorithm, raw: raw,
        usages: USAGES.filter(function (usage) { return usages.indexOf(usage) >= 0; }) });
    }
    get type() { return secretOf(this).type; }
    get extractable() { return secretOf(this).extractable; }
    get algorithm() { return secretOf(this).algorithm; }
    get usages() { return secretOf(this).usages; }
  }
  Object.defineProperty(CryptoKey.prototype, Symbol.toStringTag, { value: 'CryptoKey', configurable: true });
  function make(type, extractable, algorithm, usages, raw) { return new CryptoKey(secrets, type, extractable, algorithm, usages, raw); }
  function usable(usages, allowed) {
    var list = Array.from(usages, String);
    list.forEach(function (usage) {
      if (USAGES.indexOf(usage) < 0) throw new TypeError("The provided value '" + usage + "' is not a valid enum value of type KeyUsage.");
      if (allowed.indexOf(usage) < 0) fail('SyntaxError', 'Cannot create a key using the specified key usages.');
    });
    return list;
  }
  function needed(key, usages) { if (key !== 'public' && !usages.length) fail('SyntaxError', 'Usages cannot be empty when creating a key.'); }
  // The algorithm and usage a key was made for.
  function open(key, name, usage) {
    var slot = secretOf(key);
    if (!slot) throw new TypeError("The provided value is not of type 'CryptoKey'.");
    if (slot.algorithm.name !== name) fail('InvalidAccessError', 'key.algorithm does not match that of operation');
    if (usage && slot.usages.indexOf(usage) < 0) fail('InvalidAccessError', 'key.usages does not permit this operation');
    return slot;
  }

  function url(data) { return btoa(String.fromCharCode.apply(null, new Uint8Array(data))).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, ''); }
  function unurl(text) {
    if (typeof text !== 'string' || /[^\w-]/.test(text)) fail('DataError', 'The JWK is not valid base64url');
    return Uint8Array.from(atob(text.replace(/-/g, '+').replace(/_/g, '/')), function (c) { return c.charCodeAt(0); });
  }
  function hex(text) { return Uint8Array.from(text.match(/../g), function (pair) { return parseInt(pair, 16); }); }
  function join() {
    var parts = Array.prototype.map.call(arguments, function (part) { return new Uint8Array(part.buffer || part, part.byteOffset || 0, part.byteLength); });
    var out = new Uint8Array(parts.reduce(function (sum, part) { return sum + part.length; }, 0)), at = 0;
    parts.forEach(function (part) { out.set(part, at); at += part.length; });
    return out;
  }
  function starts(data, head) { return head.every(function (byte, at) { return data[at] === byte; }); }
  function copy(data) { return join(bytes(data)); }

  // Both encodings have a fixed form for a given curve (RFC 5480 and 5915).
  var SPKI = { 'P-256': hex('3059301306072a8648ce3d020106082a8648ce3d030107034200'), 'P-384': hex('3076301006072a8648ce3d020106052b81040022036200') };
  var OID = { 'P-256': hex('301306072a8648ce3d020106082a8648ce3d030107'), 'P-384': hex('301006072a8648ce3d020106052b81040022') };
  function privateFrom(curve, data) {
    var head = data[1] === 0x81 ? 3 : 2, length = CURVE[curve], oid = OID[curve];
    if (data[0] !== 0x30 || !starts(data.subarray(head), hex('020100')) || !starts(data.subarray(head + 3), Array.from(oid))) fail('DataError');
    var mark = [0x02, 0x01, 0x01, 0x04, length];
    for (var at = head + 3 + oid.length; at < head + oid.length + 12; at++) {
      if (starts(data.subarray(at), mark)) return data.slice(at + 5, at + 5 + length);
    }
    fail('DataError');
  }
  function privateTo(curve, key) {
    var length = CURVE[curve], point = native('curve-public', curve, key);
    return length === 32
      ? join(hex('308187020100'), OID[curve], hex('046d306b0201010420'), key, hex('a144034200'), point)
      : join(hex('3081b6020100'), OID[curve], hex('04819e30819b0201010430'), key, hex('a164036200'), point);
  }

  function importCurve(id, format, data, algorithm, extractable, usages) {
    var curve = curveOf(algorithm), length = CURVE[curve], type = 'public', raw;
    if (format === 'jwk') {
      if (data.kty !== 'EC' || data.crv !== curve) fail('DataError', 'The JWK does not describe this key');
      if (data.d !== undefined) { type = 'private'; raw = unurl(data.d); } else raw = join(Uint8Array.of(4), unurl(data.x), unurl(data.y));
    } else if (format === 'raw') raw = copy(data);
    else if (format === 'spki') {
      raw = copy(data);
      if (!starts(raw, Array.from(SPKI[curve]))) fail('DataError');
      raw = raw.slice(SPKI[curve].length);
    } else { type = 'private'; raw = privateFrom(curve, copy(data)); }
    var allowed = id === 'ECDSA' ? [type === 'public' ? 'verify' : 'sign'] : type === 'public' ? [] : ['deriveKey', 'deriveBits'];
    usages = usable(usages, allowed); needed(type, usages);
    if (type === 'private' ? raw.length !== length || !native('curve-public', curve, raw) : !(raw = native('curve-point', curve, raw))) fail('DataError');
    return make(type, extractable, { name: id, namedCurve: curve }, usages, raw);
  }
  function rsaName(id, hash) { return id === 'RSA-OAEP' ? hash === 'SHA-1' ? RSA[id] : RSA[id] + hash.slice(3) : RSA[id] + hash.slice(4); }
  function rsaUsages(id, type) {
    if (id !== 'RSA-OAEP') return [type === 'public' ? 'verify' : 'sign'];
    return type === 'public' ? ['encrypt', 'wrapKey'] : ['decrypt', 'unwrapKey'];
  }
  function rsaKey(id, type, hash, extractable, usages, raw) {
    var from = type === 'public' ? 0 : 1, modulus = new Uint8Array(native('rsa-part', '', raw, from));
    return make(type, extractable, { name: id, modulusLength: modulus.length * 8 - Math.clz32(modulus[0]) + 24,
      publicExponent: new Uint8Array(native('rsa-part', '', raw, from + 1)), hash: { name: hash } }, usages, raw);
  }
  function importRsa(id, format, data, algorithm, extractable, usages) {
    var hash = hashOf(algorithm), type = format === 'spki' || format === 'jwk' && data.d === undefined ? 'public' : 'private', raw;
    if (format === 'raw') fail('NotSupportedError', 'Unsupported key format');
    usages = usable(usages, rsaUsages(id, type)); needed(type, usages);
    if (format === 'jwk') {
      if (data.kty !== 'RSA' || data.alg !== undefined && data.alg !== rsaName(id, hash)) fail('DataError', 'The JWK does not describe this key');
      if (data.ext === false && extractable) fail('DataError', 'The JWK is not extractable');
      if (data.oth !== undefined) fail('NotSupportedError', 'Keys with more than two primes are not supported');
      raw = type === 'public' ? native('rsa-build', '', unurl(data.n), unurl(data.e))
        : native('rsa-build', '', unurl(data.n), unurl(data.e), unurl(data.d), unurl(data.p), unurl(data.q));
    } else raw = native('rsa-read', format, copy(data));
    if (!raw) fail('DataError');
    return rsaKey(id, type, hash, extractable, usages, raw);
  }
  function exportRsa(format, slot) {
    var isPrivate = slot.type === 'private', info = slot.algorithm;
    if (format === 'jwk') {
      var out = { alg: rsaName(info.name, info.hash.name), ext: true, key_ops: slot.usages.slice(), kty: 'RSA' };
      (isPrivate ? ['', 'n', 'e', 'd', 'p', 'q', 'dp', 'dq', 'qi'] : ['n', 'e']).forEach(function (name, at) {
        if (name) out[name] = url(native('rsa-part', '', slot.raw, at));
      });
      return out;
    }
    if (format !== 'spki' && format !== 'pkcs8') fail('NotSupportedError', 'Unsupported key format');
    if (isPrivate !== (format === 'pkcs8')) fail('InvalidAccessError');
    return native('rsa-write', format, slot.raw);
  }
  // How a digest is signed: with this much salt, or in the older way.
  function saltOf(id, algorithm) { return id === 'RSA-PSS' ? Number(member(algorithm, 'saltLength')) : undefined; }

  function importKey(format, data, algorithm, extractable, usages) {
    var id = normal(algorithm), info = { name: id };
    if (['raw', 'jwk', 'spki', 'pkcs8'].indexOf(format) < 0) throw new TypeError("The provided value '" + format + "' is not a valid enum value of type KeyFormat.");
    if (format === 'jwk' && (typeof data !== 'object' || !data || ArrayBuffer.isView(data) || data instanceof ArrayBuffer)) throw new TypeError('Key data must be an object for JWK import');
    if (id === 'ECDSA' || id === 'ECDH') return importCurve(id, format, data, algorithm, extractable, usages);
    if (RSA[id]) return importRsa(id, format, data, algorithm, extractable, usages);
    if (BLOCK[id]) unsupported();
    var derives = id === 'PBKDF2' || id === 'HKDF';
    if (format !== 'raw' && (format !== 'jwk' || derives)) fail('NotSupportedError', 'Unsupported key format');
    if (format === 'jwk' && data.kty !== 'oct') fail('DataError', 'The JWK "kty" member was not "oct"');
    if (format === 'jwk' && data.ext === false && extractable) fail('DataError', 'The JWK is not extractable');
    var raw = format === 'jwk' ? unurl(data.k) : copy(data);
    if (derives) {
      if (extractable) fail('SyntaxError', 'The key must not be extractable');
      usages = usable(usages, ['deriveKey', 'deriveBits']);
    } else if (id === 'HMAC') {
      usages = usable(usages, ['sign', 'verify']);
      if (!raw.length) fail('DataError', 'HMAC key data must not be empty');
      info.hash = { name: hashOf(algorithm) }; info.length = raw.length * 8;
    } else {
      usages = usable(usages, id === 'AES-KW' ? ['wrapKey', 'unwrapKey'] : ['encrypt', 'decrypt', 'wrapKey', 'unwrapKey']);
      if ([16, 24, 32].indexOf(raw.length) < 0) fail('DataError', 'AES key data must be 128 or 256 bits');
      info.length = raw.length * 8;
    }
    needed('secret', usages);
    return make('secret', extractable, info, usages, raw);
  }
  function exportKey(format, key) {
    var slot = secretOf(key);
    if (!slot) throw new TypeError("The provided value is not of type 'CryptoKey'.");
    var info = slot.algorithm, id = info.name, raw = slot.raw, isPrivate = slot.type === 'private';
    if (id === 'PBKDF2' || id === 'HKDF') fail('NotSupportedError');
    if (!slot.extractable) fail('InvalidAccessError', 'key is not extractable');
    if (RSA[id]) return exportRsa(format, slot);
    if (!info.namedCurve) {
      if (format === 'raw') return copy(raw).buffer;
      if (format !== 'jwk') fail('NotSupportedError', 'Unsupported key format');
      return { alg: info.hash ? 'HS' + info.hash.name.slice(4) : 'A' + info.length + AES[id], ext: true, k: url(raw), key_ops: slot.usages.slice(), kty: 'oct' };
    }
    if (format === 'jwk') {
      var length = CURVE[info.namedCurve], point = new Uint8Array(isPrivate ? native('curve-public', info.namedCurve, raw) : raw);
      var out = { crv: info.namedCurve, ext: true, key_ops: slot.usages.slice(), kty: 'EC', x: url(point.slice(1, 1 + length)), y: url(point.slice(1 + length)) };
      if (isPrivate) out.d = url(raw);
      return out;
    }
    if (isPrivate !== (format === 'pkcs8')) fail(format === 'raw' || format === 'spki' || format === 'pkcs8' ? 'InvalidAccessError' : 'NotSupportedError');
    return format === 'raw' ? copy(raw).buffer : (isPrivate ? privateTo(info.namedCurve, raw) : join(SPKI[info.namedCurve], raw)).buffer;
  }
  function generateKey(algorithm, extractable, usages) {
    var id = normal(algorithm), raw;
    if (id === 'ECDSA' || id === 'ECDH') {
      var curve = curveOf(algorithm), secret = id === 'ECDSA' ? ['sign'] : ['deriveKey', 'deriveBits'], open = id === 'ECDSA' ? ['verify'] : [];
      usages = usable(usages, secret.concat(open));
      var own = usages.filter(function (usage) { return secret.indexOf(usage) >= 0; }); needed('private', own);
      raw = done(native('curve-key', curve));
      var info = function () { return { name: id, namedCurve: curve }; };
      return {
        publicKey: make('public', true, info(), usages.filter(function (usage) { return open.indexOf(usage) >= 0; }), native('curve-public', curve, raw)),
        privateKey: make('private', extractable, info(), own, raw)
      };
    }
    if (RSA[id]) {
      var bits = member(algorithm, 'modulusLength'), exponent = member(algorithm, 'publicExponent'), hash = hashOf(algorithm);
      if (!(exponent instanceof Uint8Array)) throw new TypeError("The 'publicExponent' member is not of type 'Uint8Array'.");
      var closed = rsaUsages(id, 'private'), shared = rsaUsages(id, 'public');
      usages = usable(usages, closed.concat(shared));
      var mine = usages.filter(function (usage) { return closed.indexOf(usage) >= 0; }); needed('private', mine);
      raw = done(native('rsa-key', '', bits, exponent));
      return {
        publicKey: rsaKey(id, 'public', hash, true, usages.filter(function (usage) { return shared.indexOf(usage) >= 0; }), native('rsa-public', '', raw)),
        privateKey: rsaKey(id, 'private', hash, extractable, mine, raw)
      };
    }
    if (id !== 'HMAC' && !AES[id]) unsupported();
    bits = AES[id] ? member(algorithm, 'length') : algorithm.length === undefined ? BLOCK[hashOf(algorithm)] * 8 : algorithm.length;
    if (!bits || bits % 8 || AES[id] && [128, 192, 256].indexOf(bits) < 0) fail('OperationError', 'The key length is not valid');
    return importKey('raw', random(new Uint8Array(bits / 8)), algorithm, extractable, usages);
  }

  function crypt(operation, algorithm, key, data, usage) {
    var id = normal(algorithm);
    if (id === 'RSA-OAEP') {
      var slot = open(key, id, usage);
      if (slot.type !== (operation === 'encrypt' ? 'public' : 'private')) fail('InvalidAccessError');
      return done(native('rsa-' + operation, slot.algorithm.hash.name, slot.raw, bytes(data), algorithm.label === undefined ? new Uint8Array() : bytes(algorithm.label)));
    }
    if (!AES[id]) unsupported();
    if (id === 'AES-KW' && usage !== 'wrapKey' && usage !== 'unwrapKey') unsupported();
    var raw = open(key, id, usage).raw, iv, extra, bits = 0;
    if (id === 'AES-CTR') {
      iv = bytes(member(algorithm, 'counter')); bits = member(algorithm, 'length');
      if (size(iv) !== 16 || !(bits >= 1 && bits <= 128)) fail('OperationError', 'The counter is not valid');
    } else if (id !== 'AES-KW') {
      iv = bytes(member(algorithm, 'iv'));
      if (id === 'AES-CBC' && size(iv) !== 16) fail('OperationError', 'The initialization vector must be 16 bytes');
      if (id === 'AES-GCM') {
        bits = algorithm.tagLength === undefined ? 128 : algorithm.tagLength;
        if ([32, 64, 96, 104, 112, 120, 128].indexOf(bits) < 0) fail('OperationError', 'The tag length is invalid');
        if (algorithm.additionalData !== undefined) extra = bytes(algorithm.additionalData);
      }
    }
    return done(native(operation, id, raw, iv, bytes(data), extra, bits));
  }
  function deriveBits(algorithm, key, length, usage) {
    var id = normal(algorithm), slot = open(key, id, usage), bits;
    if (id === 'ECDH') {
      var other = secretOf(member(algorithm, 'public'));
      if (!other) throw new TypeError("The 'public' member is not of type 'CryptoKey'.");
      if (slot.type !== 'private' || other.type !== 'public' || other.algorithm.name !== 'ECDH' || other.algorithm.namedCurve !== slot.algorithm.namedCurve) fail('InvalidAccessError');
      bits = done(native('curve-agree', slot.algorithm.namedCurve, slot.raw, other.raw));
      if (length === null || length === undefined) return bits;
      if (length > bits.byteLength * 8) fail('OperationError');
      bits = bits.slice(0, Math.ceil(length / 8));
      if (length % 8) new Uint8Array(bits)[bits.byteLength - 1] &= 0xff << 8 - length % 8;
      return bits;
    }
    if (length === null || length === undefined || length % 8) fail('OperationError', 'The length must be a multiple of 8');
    var hash = hashOf(algorithm), salt = bytes(member(algorithm, 'salt'));
    if (id === 'HKDF') return done(native('hkdf', hash, slot.raw, salt, bytes(member(algorithm, 'info')), length / 8));
    if (id !== 'PBKDF2') unsupported();
    var rounds = member(algorithm, 'iterations');
    if (!(rounds > 0)) fail('OperationError', 'The number of iterations must not be zero');
    return done(native('pbkdf2', hash, slot.raw, salt, rounds, length / 8));
  }

  class SubtleCrypto {
    constructor(token) { if (token !== secrets) throw new TypeError('Illegal constructor'); }
    async digest(algorithm, data) { var id = normal(algorithm); if (!BLOCK[id]) unsupported(); return native('digest', id, bytes(data)); }
    async importKey(format, keyData, algorithm, extractable, keyUsages) { return importKey(format, keyData, algorithm, extractable, keyUsages); }
    async exportKey(format, key) { return exportKey(format, key); }
    async generateKey(algorithm, extractable, keyUsages) { return generateKey(algorithm, extractable, keyUsages); }
    async encrypt(algorithm, key, data) { return crypt('encrypt', algorithm, key, data, 'encrypt'); }
    async decrypt(algorithm, key, data) { return crypt('decrypt', algorithm, key, data, 'decrypt'); }
    async sign(algorithm, key, data) {
      var id = normal(algorithm), slot;
      if (id === 'HMAC') { slot = open(key, id, 'sign'); return native('hmac', slot.algorithm.hash.name, slot.raw, bytes(data)); }
      if (id !== 'ECDSA' && (id === 'RSA-OAEP' || !RSA[id])) unsupported();
      slot = open(key, id, 'sign');
      if (RSA[id]) { var hash = slot.algorithm.hash.name; return done(native('rsa-sign', hash, slot.raw, native('digest', hash, bytes(data)), saltOf(id, algorithm))); }
      return done(native('curve-sign', slot.algorithm.namedCurve, slot.raw, native('digest', hashOf(algorithm), bytes(data))));
    }
    async verify(algorithm, key, signature, data) {
      var id = normal(algorithm), slot;
      if (id === 'HMAC') { slot = open(key, id, 'verify'); return native('equal', '', native('hmac', slot.algorithm.hash.name, slot.raw, bytes(data)), bytes(signature)); }
      if (id !== 'ECDSA' && (id === 'RSA-OAEP' || !RSA[id])) unsupported();
      slot = open(key, id, 'verify');
      if (RSA[id]) { var hash = slot.algorithm.hash.name; return native('rsa-verify', hash, slot.raw, bytes(signature), native('digest', hash, bytes(data)), saltOf(id, algorithm)); }
      return native('curve-verify', slot.algorithm.namedCurve, slot.raw, bytes(signature), native('digest', hashOf(algorithm), bytes(data)));
    }
    async deriveBits(algorithm, baseKey, length) { return deriveBits(algorithm, baseKey, length, 'deriveBits'); }
    async deriveKey(algorithm, baseKey, derivedKeyType, extractable, keyUsages) {
      var id = normal(derivedKeyType);
      var length = AES[id] ? member(derivedKeyType, 'length') : id === 'HMAC' ? derivedKeyType.length === undefined ? BLOCK[hashOf(derivedKeyType)] * 8 : derivedKeyType.length : null;
      return importKey('raw', deriveBits(algorithm, baseKey, length, 'deriveKey'), derivedKeyType, extractable, keyUsages);
    }
    async wrapKey(format, key, wrappingKey, algorithm) {
      var data = exportKey(format, key);
      return crypt('encrypt', algorithm, wrappingKey, format === 'jwk' ? new TextEncoder().encode(JSON.stringify(data)) : data, 'wrapKey');
    }
    async unwrapKey(format, wrappedKey, unwrappingKey, unwrapAlgorithm, unwrappedKeyAlgorithm, extractable, keyUsages) {
      var data = crypt('decrypt', unwrapAlgorithm, unwrappingKey, wrappedKey, 'unwrapKey');
      if (format === 'jwk') { try { data = JSON.parse(new TextDecoder().decode(data)); } catch (error) { fail('DataError'); } }
      return importKey(format, data, unwrappedKeyAlgorithm, extractable, keyUsages);
    }
  }
  Object.defineProperty(SubtleCrypto.prototype, Symbol.toStringTag, { value: 'SubtleCrypto', configurable: true });
  define(w, 'SubtleCrypto', SubtleCrypto); define(w, 'CryptoKey', CryptoKey);
  define(crypto, 'subtle', w.isSecureContext ? new SubtleCrypto(secrets) : undefined);
})(globalThis);
