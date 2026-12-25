(function (w) {
  'use strict';
  // A version supplied by the page stays.
  function define(name, value) { var old = Object.getOwnPropertyDescriptor(w, name); if (old && !old.get) return; Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  class File extends Blob {
    constructor(parts, name, options) {
      if (arguments.length < 2) throw new TypeError("Failed to construct 'File': 2 arguments required, but only " + arguments.length + ' present.');
      super(parts, options);
      this.name = String(name);
      this.lastModified = options && options.lastModified !== undefined ? +options.lastModified : Date.now();
      this.webkitRelativePath = '';
    }
  }
  class FileList { get [Symbol.toStringTag]() { return 'FileList'; } constructor() { Object.defineProperty(this, 'length', { value: 0, writable: true }); } item(i) { return this[i] || null; } [Symbol.iterator]() { return Array.prototype.slice.call(this)[Symbol.iterator](); } }
  class FileReader extends EventTarget {
    constructor() { super(); this.readyState = 0; this.result = null; this.error = null; ['loadstart', 'progress', 'load', 'abort', 'error', 'loadend'].forEach(function (n) { this['on' + n] = null; }, this); }
    abort() { if (this.readyState !== 1) return; this.readyState = 2; this.result = null; this._job = null; fire(this, 'abort'); fire(this, 'loadend'); }
    readAsArrayBuffer(blob) { start(this, blob, function (buffer) { return buffer; }); }
    readAsText(blob, encoding) { start(this, blob, function (buffer) { return new TextDecoder(encoding || 'utf-8').decode(buffer); }); }
    readAsBinaryString(blob) { start(this, blob, binary); }
    readAsDataURL(blob) { start(this, blob, function (buffer) { return 'data:' + (blob.type || 'application/octet-stream') + ';base64,' + btoa(binary(buffer)); }); }
  }
  [['EMPTY', 0], ['LOADING', 1], ['DONE', 2]].forEach(function (p) { FileReader[p[0]] = p[1]; FileReader.prototype[p[0]] = p[1]; });
  function binary(buffer) {
    var bytes = new Uint8Array(buffer), out = '';
    for (var i = 0; i < bytes.length; i += 4096) out += String.fromCharCode.apply(null, bytes.subarray(i, i + 4096));
    return out;
  }
  function fire(reader, type, size) {
    var event = new ProgressEvent(type, { lengthComputable: size !== undefined, loaded: size || 0, total: size || 0 });
    if (typeof reader['on' + type] === 'function') { Object.defineProperty(event, 'target', { value: reader, configurable: true }); reader['on' + type](event); }
    reader.dispatchEvent(event);
  }
  function start(reader, blob, convert) {
    if (!(blob instanceof Blob)) throw new TypeError("Failed to execute on 'FileReader': parameter 1 is not of type 'Blob'.");
    if (reader.readyState === 1) throw new DOMException('The object is already busy reading Blobs.', 'InvalidStateError');
    var job = reader._job = {};
    reader.readyState = 1; reader.result = null;
    setTimeout(function () {
      if (reader._job !== job) return;
      fire(reader, 'loadstart', 0);
      blob.arrayBuffer().then(function (buffer) {
        if (reader._job !== job) return;
        reader.result = convert(buffer); reader.readyState = 2;
        fire(reader, 'progress', buffer.byteLength); fire(reader, 'load', buffer.byteLength); fire(reader, 'loadend', buffer.byteLength);
      });
    }, 0);
  }
  var VOID = /^(area|base|br|col|embed|hr|img|input|link|meta|param|source|track|wbr)$/;
  function text(value) { return String(value).replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;'); }
  function attribute(value) { return text(value).replace(/"/g, '&quot;').replace(/\t/g, '&#9;').replace(/\n/g, '&#xA;').replace(/\r/g, '&#xD;'); }
  function write(node, parentSpace) {
    var children = function (space) { var out = ''; for (var c = node.firstChild; c; c = c.nextSibling) out += write(c, space); return out; };
    switch (node.nodeType) {
      case 3: return text(node.data);
      case 4: return '<![CDATA[' + node.data + ']]>';
      case 7: return '<?' + node.target + ' ' + node.data + '?>';
      case 8: return '<!--' + node.data + '-->';
      case 9: case 11: return children(null);
      case 10: return '<!DOCTYPE ' + node.name + (node.publicId ? ' PUBLIC "' + node.publicId + '"' : node.systemId ? ' SYSTEM' : '') + (node.systemId ? ' "' + node.systemId + '"' : '') + '>';
      case 1:
        var space = node.namespaceURI || null, name = (node.prefix ? node.prefix + ':' : '') + node.localName, out = '<' + name;
        var own = node.getAttribute('xmlns');
        if (space !== parentSpace && own === null && !node.prefix) out += ' xmlns="' + attribute(space || '') + '"';
        Array.prototype.forEach.call(node.attributes, function (a) { out += ' ' + a.name + '="' + attribute(a.value) + '"'; });
        var inner = children(space);
        if (inner) return out + '>' + inner + '</' + name + '>';
        if (space === 'http://www.w3.org/1999/xhtml') return VOID.test(name) ? out + ' />' : out + '></' + name + '>';
        return out + '/>';
    }
    return '';
  }
  class XMLSerializer { serializeToString(node) { if (!node || !node.nodeType) throw new TypeError("parameter 1 is not of type 'Node'."); return write(node, null); } }
  define('File', File); define('FileList', FileList); define('FileReader', FileReader);
  if (typeof w.XMLSerializer !== 'function') define('XMLSerializer', XMLSerializer);
})(globalThis);
