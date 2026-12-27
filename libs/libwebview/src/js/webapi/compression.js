// https://compression.spec.whatwg.org/
// The whole input is collected first, the result comes out as one chunk.
(function (w) {
  'use strict';
  var run = w.__compression, STREAM = Symbol('stream');
  function define(name, value) { Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  function check(chunk) {
    if (!(chunk instanceof ArrayBuffer) && !ArrayBuffer.isView(chunk)) throw new TypeError('The chunk is not a buffer');
    // The page may reuse its buffer afterwards.
    return new Uint8Array(chunk instanceof ArrayBuffer ? chunk.slice(0) : chunk.buffer.slice(chunk.byteOffset, chunk.byteOffset + chunk.byteLength));
  }
  function start(self, format, args, packs) {
    if (!args) throw new TypeError('A format is needed');
    format = String(format);
    if (format !== 'gzip' && format !== 'deflate' && format !== 'deflate-raw') throw new TypeError("Unsupported compression format: '" + format + "'");
    var parts = [], size = 0;
    self[STREAM] = new TransformStream({
      transform: function (chunk) { chunk = check(chunk); parts.push(chunk); size += chunk.length; },
      flush: function (c) {
        var all = new Uint8Array(size), at = 0;
        parts.forEach(function (part) { all.set(part, at); at += part.length; });
        parts = [];
        var result = run(packs, format, all);
        if (result === null) throw new TypeError('The compressed data was not valid');
        if (result.byteLength) c.enqueue(new Uint8Array(result));
      }
    });
  }
  class CompressionStream {
    constructor(format) { start(this, format, arguments.length, true); }
    get readable() { return this[STREAM].readable; }
    get writable() { return this[STREAM].writable; }
  }
  class DecompressionStream {
    constructor(format) { start(this, format, arguments.length, false); }
    get readable() { return this[STREAM].readable; }
    get writable() { return this[STREAM].writable; }
  }
  [CompressionStream, DecompressionStream].forEach(function (type) {
    Object.defineProperty(type.prototype, Symbol.toStringTag, { value: type.name, configurable: true });
    define(type.name, type);
  });
})(globalThis);
