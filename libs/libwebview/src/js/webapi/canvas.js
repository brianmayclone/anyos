(function (w) {
  'use strict';
  // A version supplied by the page stays.
  function define(name, value) { var old = Object.getOwnPropertyDescriptor(w, name); if (old && !old.get) return; Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  // A path keeps its commands; the canvas replays them when it draws.
  class Path2D {
    constructor(source) {
      var commands = source === undefined ? [] : source && source['\0path'] ? source['\0path'].slice() : parse(String(source));
      Object.defineProperty(this, '\0path', { value: commands });
    }
    addPath(path, matrix) {
      if (!path || !path['\0path']) throw new TypeError("Failed to execute 'addPath' on 'Path2D': parameter 1 is not of type 'Path2D'.");
      var command = ['addPath', path['\0path'].slice()];
      if (matrix) {
        [['a', 'm11', 1], ['b', 'm12', 0], ['c', 'm21', 0], ['d', 'm22', 1], ['e', 'm41', 0], ['f', 'm42', 0]].forEach(function (p) {
          command.push(matrix[p[0]] !== undefined ? +matrix[p[0]] : matrix[p[1]] !== undefined ? +matrix[p[1]] : p[2]);
        });
      }
      this['\0path'].push(command);
    }
  }
  [['closePath', 0], ['moveTo', 2], ['lineTo', 2], ['bezierCurveTo', 6], ['quadraticCurveTo', 4], ['arc', 5], ['arcTo', 5], ['ellipse', 7], ['rect', 4], ['roundRect', 4]].forEach(function (p) {
    var name = p[0], needed = p[1];
    var method = { [name](...args) {
      if (args.length < needed) throw new TypeError("Failed to execute '" + name + "' on 'Path2D': " + needed + ' arguments required, but only ' + args.length + ' present.');
      this['\0path'].push([name].concat(args));
    } }[name];
    Object.defineProperty(Path2D.prototype, name, { value: method, writable: true, enumerable: true, configurable: true });
  });
  Object.defineProperty(Path2D.prototype, Symbol.toStringTag, { value: 'Path2D', configurable: true });
  define('Path2D', Path2D);

  // SVG path data. An error ends the path at the last valid command.
  function parse(text) {
    var out = [], at = 0, x = 0, y = 0, startX = 0, startY = 0, controlX = 0, controlY = 0, last = '', command = '', first = true;
    var number = /[\s,]*([+-]?(?:\d+\.?\d*|\.\d+)(?:[eE][+-]?\d+)?)/y, flag = /[\s,]*([01])/y, letter = /[\s,]*([MmLlHhVvCcSsQqTtAaZz])/y;
    var counts = { M: 2, L: 2, H: 1, V: 1, C: 6, S: 4, Q: 4, T: 2, A: 7, Z: 0 };
    function read(pattern) { pattern.lastIndex = at; var match = pattern.exec(text); if (!match) return null; at = pattern.lastIndex; return match[1]; }
    for (;;) {
      var next = read(letter);
      if (next) { command = next; first = true; } else if (!command || command === 'z' || command === 'Z') return out;
      var kind = command.toUpperCase(), relative = command !== kind, v = [];
      if (!out.length && kind !== 'M') return out;
      for (var i = 0; i < counts[kind]; i++) {
        var value = read(kind === 'A' && (i === 3 || i === 4) ? flag : number);
        if (value === null) return out;
        v.push(+value);
      }
      var dx = relative ? x : 0, dy = relative ? y : 0;
      if (kind === 'Z') { out.push(['closePath']); x = startX; y = startY; }
      else if (kind === 'M' || kind === 'L') {
        x = v[0] + dx; y = v[1] + dy;
        if (kind === 'M' && first) { out.push(['moveTo', x, y]); startX = x; startY = y; } else out.push(['lineTo', x, y]);
      } else if (kind === 'H') { x = v[0] + dx; out.push(['lineTo', x, y]); }
      else if (kind === 'V') { y = v[0] + dy; out.push(['lineTo', x, y]); }
      else if (kind === 'C' || kind === 'S') {
        if (kind === 'S') v.unshift((/[CS]/.test(last) ? 2 * x - controlX : x) - dx, (/[CS]/.test(last) ? 2 * y - controlY : y) - dy);
        controlX = v[2] + dx; controlY = v[3] + dy;
        out.push(['bezierCurveTo', v[0] + dx, v[1] + dy, controlX, controlY, v[4] + dx, v[5] + dy]);
        x = v[4] + dx; y = v[5] + dy;
      } else if (kind === 'Q' || kind === 'T') {
        if (kind === 'T') v.unshift((/[QT]/.test(last) ? 2 * x - controlX : x) - dx, (/[QT]/.test(last) ? 2 * y - controlY : y) - dy);
        controlX = v[0] + dx; controlY = v[1] + dy;
        out.push(['quadraticCurveTo', controlX, controlY, v[2] + dx, v[3] + dy]);
        x = v[2] + dx; y = v[3] + dy;
      } else {
        arc(out, x, y, v[0], v[1], v[2], v[3], v[4], v[5] + dx, v[6] + dy);
        x = v[5] + dx; y = v[6] + dy;
      }
      last = kind; first = false;
    }
  }
  // From end points to a centre, as in the implementation notes of SVG.
  function arc(out, x0, y0, rx, ry, degrees, large, sweep, x, y) {
    rx = Math.abs(rx); ry = Math.abs(ry);
    if (x0 === x && y0 === y) return;
    if (!rx || !ry) { out.push(['lineTo', x, y]); return; }
    var turn = degrees * Math.PI / 180, cos = Math.cos(turn), sin = Math.sin(turn);
    var hx = (x0 - x) / 2, hy = (y0 - y) / 2, px = cos * hx + sin * hy, py = cos * hy - sin * hx;
    var size = px * px / (rx * rx) + py * py / (ry * ry);
    if (size > 1) { rx *= Math.sqrt(size); ry *= Math.sqrt(size); }
    var a = rx * rx * py * py + ry * ry * px * px;
    var k = Math.sqrt(Math.max(0, (rx * rx * ry * ry - a) / a)) * (large === sweep ? -1 : 1);
    var cx = k * rx * py / ry, cy = -k * ry * px / rx;
    var from = Math.atan2((py - cy) / ry, (px - cx) / rx), to = Math.atan2((-py - cy) / ry, (-px - cx) / rx);
    out.push(['ellipse', cos * cx - sin * cy + (x0 + x) / 2, sin * cx + cos * cy + (y0 + y) / 2, rx, ry, turn, from, to, !sweep]);
  }

  class ImageData {
    constructor(source, width, height) {
      var data, fail = function (name, text) { throw new DOMException("Failed to construct 'ImageData': " + text, name); };
      if (source instanceof Uint8ClampedArray) {
        data = source; width = width >>> 0;
        if (!data.length || data.length % 4) fail('InvalidStateError', 'The input data length is not a multiple of 4.');
        if (!width || data.length / 4 % width) fail('IndexSizeError', 'The input data length is not a multiple of (4 * width).');
        if (height !== undefined && height >>> 0 !== data.length / 4 / width) fail('IndexSizeError', 'The input data length is not equal to (4 * width * height).');
        height = data.length / 4 / width;
      } else {
        if (arguments.length < 2) throw new TypeError("Failed to construct 'ImageData': 2 arguments required, but only " + arguments.length + ' present.');
        height = width >>> 0; width = source >>> 0;
        if (!width || !height) fail('IndexSizeError', 'The source width or height is zero or not a number.');
        data = new Uint8ClampedArray(width * height * 4);
      }
      [['data', data], ['width', width], ['height', height], ['colorSpace', 'srgb']].forEach(function (p) { Object.defineProperty(this, p[0], { value: p[1], enumerable: true, configurable: true }); }, this);
    }
    static [Symbol.hasInstance](v) { return v !== null && typeof v === 'object' && v.data instanceof Uint8ClampedArray && 'width' in v && 'height' in v; }
  }
  Object.defineProperty(ImageData.prototype, Symbol.toStringTag, { value: 'ImageData', configurable: true });
  define('ImageData', ImageData);

  if (!Object.getOwnPropertyDescriptor(HTMLCanvasElement.prototype, 'toBlob') || Object.getOwnPropertyDescriptor(HTMLCanvasElement.prototype, 'toBlob').get) {
    Object.defineProperty(HTMLCanvasElement.prototype, 'toBlob', { value: function toBlob(callback) {
      if (typeof callback !== 'function') throw new TypeError("Failed to execute 'toBlob' on 'HTMLCanvasElement': parameter 1 is not of type 'Function'.");
      var url = this.toDataURL(), blob = null;
      if (url !== 'data:,') {
        var text = atob(url.slice(url.indexOf(',') + 1)), bytes = new Uint8Array(text.length);
        for (var i = 0; i < text.length; i++) bytes[i] = text.charCodeAt(i);
        blob = new Blob([bytes], { type: 'image/png' });
      }
      setTimeout(function () { callback(blob); }, 0);
    }, writable: true, enumerable: true, configurable: true });
  }
})(globalThis);
