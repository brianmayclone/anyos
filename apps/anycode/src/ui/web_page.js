// Runs in every page of an extension before its own scripts. PAGE is
// replaced by what anyOS Studio knows about the page. The other end is in
// `extension-host/webviews.js`.
(function (page) {
  'use strict';
  var Request = window.XMLHttpRequest;
  var stringify = JSON.stringify;
  var parse = JSON.parse;
  var views = {
    Int8Array: Int8Array, Uint8Array: Uint8Array, Uint8ClampedArray: Uint8ClampedArray, Int16Array: Int16Array,
    Uint16Array: Uint16Array, Int32Array: Int32Array, Uint32Array: Uint32Array, Float32Array: Float32Array, Float64Array: Float64Array
  };
  function pack(value) {
    if (value === null || typeof value !== 'object') return value;
    if (typeof value.toJSON === 'function') return pack(value.toJSON());
    var plain = value instanceof ArrayBuffer;
    if (plain || ArrayBuffer.isView(value)) {
      var bytes = plain ? new Uint8Array(value) : new Uint8Array(value.buffer, value.byteOffset, value.byteLength);
      var text = '';
      for (var i = 0; i < bytes.length; i++) text += String.fromCharCode(bytes[i]);
      return { $bytes: btoa(text), $kind: plain ? 'ArrayBuffer' : value.constructor.name };
    }
    if (Array.isArray(value)) return value.map(pack);
    var out = {};
    Object.keys(value).forEach(function (k) { out[k] = pack(value[k]); });
    return out;
  }
  function unpack(value) {
    if (value === null || typeof value !== 'object') return value;
    if (Array.isArray(value)) return value.map(unpack);
    if (typeof value.$bytes === 'string') {
      var text = atob(value.$bytes);
      var bytes = new Uint8Array(text.length);
      for (var i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
      if (value.$kind === 'ArrayBuffer') return bytes.buffer;
      return views[value.$kind] ? new views[value.$kind](bytes.buffer) : bytes;
    }
    var out = {};
    Object.keys(value).forEach(function (k) { out[k] = unpack(value[k]); });
    return out;
  }
  function send(kind, value) {
    var request = new Request();
    // Waiting keeps the messages in order.
    request.open('POST', page.address + '.anycode/' + kind, false);
    request.send(stringify(value === undefined ? null : pack(value)));
  }
  var state = page.state === null ? undefined : unpack(page.state);
  var taken = false;
  window.acquireVsCodeApi = function () {
    if (taken) throw new Error('An instance of the VS Code API has already been acquired');
    taken = true;
    return Object.freeze({
      postMessage: function (message) { send('message', message); },
      setState: function (value) { state = value; send('state', value); return value; },
      getState: function () { return state; }
    });
  };
  Object.defineProperty(window, '__anycodeTell', {
    value: function (text) {
      window.dispatchEvent(new MessageEvent('message', { data: unpack(parse(text)), origin: page.address.slice(0, -1) }));
    }
  });
  function dress(theme, colors) {
    // Pages also read the colours from this attribute.
    var root = document.documentElement;
    var own = (root.getAttribute('style') || '').replace(/--(vscode|anycode)-[^:;]*:[^;]*;?/g, '');
    root.setAttribute('style', colors + own);
    var body = document.body;
    if (!body) return;
    body.classList.remove('vscode-light', 'vscode-dark');
    body.classList.add('vscode-body', theme);
    body.setAttribute('data-vscode-theme-kind', theme);
    body.setAttribute('data-vscode-theme-name', theme === 'vscode-dark' ? 'Dark' : 'Light');
  }
  Object.defineProperty(window, '__anycodeDress', { value: dress });
  dress(page.theme, page.colors);
})(PAGE);
