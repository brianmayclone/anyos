(function (w) {
  'use strict';
  // A version supplied by the page stays.
  function define(name, value) { var old = Object.getOwnPropertyDescriptor(w, name); if (old && !old.get) return; Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  function num(v, d) { return v === undefined ? d : +v; }
  class DOMRectReadOnly {
    constructor(x, y, width, height) { this.x = num(x, 0); this.y = num(y, 0); this.width = num(width, 0); this.height = num(height, 0); }
    get left() { return Math.min(this.x, this.x + this.width); }
    get right() { return Math.max(this.x, this.x + this.width); }
    get top() { return Math.min(this.y, this.y + this.height); }
    get bottom() { return Math.max(this.y, this.y + this.height); }
    toJSON() { return { x: this.x, y: this.y, width: this.width, height: this.height, top: this.top, right: this.right, bottom: this.bottom, left: this.left }; }
    static fromRect(r) { r = r || {}; return new this(r.x, r.y, r.width, r.height); }
  }
  class DOMRect extends DOMRectReadOnly {}
  class DOMPointReadOnly {
    constructor(x, y, z, p) { this.x = num(x, 0); this.y = num(y, 0); this.z = num(z, 0); this.w = num(p, 1); }
    matrixTransform(m) { return new DOMMatrix(m).transformPoint(this); }
    toJSON() { return { x: this.x, y: this.y, z: this.z, w: this.w }; }
    static fromPoint(p) { p = p || {}; return new this(p.x, p.y, p.z, p.w); }
  }
  class DOMPoint extends DOMPointReadOnly {}
  class DOMQuad {
    constructor(a, b, c, d) { this.p1 = DOMPoint.fromPoint(a); this.p2 = DOMPoint.fromPoint(b); this.p3 = DOMPoint.fromPoint(c); this.p4 = DOMPoint.fromPoint(d); }
    getBounds() {
      var xs = [this.p1.x, this.p2.x, this.p3.x, this.p4.x], ys = [this.p1.y, this.p2.y, this.p3.y, this.p4.y];
      var x = Math.min.apply(null, xs), y = Math.min.apply(null, ys);
      return new DOMRect(x, y, Math.max.apply(null, xs) - x, Math.max.apply(null, ys) - y);
    }
    static fromRect(r) {
      r = DOMRect.fromRect(r); var R = r.x + r.width, B = r.y + r.height;
      return new DOMQuad({ x: r.x, y: r.y }, { x: R, y: r.y }, { x: R, y: B }, { x: r.x, y: B });
    }
  }
  // Column vectors: m[column * 4 + row].
  var UNIT = [1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1];
  function multiply(a, b) {
    var out = [];
    for (var c = 0; c < 4; c++) for (var r = 0; r < 4; r++) {
      var sum = 0;
      for (var k = 0; k < 4; k++) sum += a[k * 4 + r] * b[c * 4 + k];
      out.push(sum);
    }
    return out;
  }
  function rotation(x, y, z, degrees) {
    var length = Math.hypot(x, y, z); if (!length) return UNIT.slice();
    x /= length; y /= length; z /= length;
    var a = degrees * Math.PI / 180, s = Math.sin(a), c = Math.cos(a), t = 1 - c;
    return [t * x * x + c, t * x * y + s * z, t * x * z - s * y, 0, t * x * y - s * z, t * y * y + c, t * y * z + s * x, 0,
      t * x * z + s * y, t * y * z - s * x, t * z * z + c, 0, 0, 0, 0, 1];
  }
  function parse(text) {
    var m = UNIT.slice(), re = /([a-z0-9]+)\(([^)]*)\)/gi, part, flat = true;
    text = text.trim();
    if (text === '' || text === 'none') return { m: m, flat: true };
    var rest = text.replace(re, '').trim();
    if (rest) throw new DOMException("Failed to parse '" + text + "'.", 'SyntaxError');
    while ((part = re.exec(text))) {
      var name = part[1].toLowerCase(), raw = part[2].split(/[\s,]+/).filter(Boolean), v = raw.map(parseFloat);
      var angle = function (i) {
        var s = raw[i] || '0', n = parseFloat(s);
        return /grad$/.test(s) ? n * 0.9 : /rad$/.test(s) ? n * 180 / Math.PI : /turn$/.test(s) ? n * 360 : n;
      };
      var n = UNIT.slice();
      switch (name) {
        case 'matrix': n[0] = v[0]; n[1] = v[1]; n[4] = v[2]; n[5] = v[3]; n[12] = v[4]; n[13] = v[5]; break;
        case 'matrix3d': n = v; flat = false; break;
        case 'translate': n[12] = v[0]; n[13] = v[1] || 0; break;
        case 'translatex': n[12] = v[0]; break;
        case 'translatey': n[13] = v[0]; break;
        case 'translatez': n[14] = v[0]; flat = false; break;
        case 'translate3d': n[12] = v[0]; n[13] = v[1]; n[14] = v[2]; flat = false; break;
        case 'scale': n[0] = v[0]; n[5] = v.length > 1 ? v[1] : v[0]; break;
        case 'scalex': n[0] = v[0]; break;
        case 'scaley': n[5] = v[0]; break;
        case 'scale3d': n[0] = v[0]; n[5] = v[1]; n[10] = v[2]; flat = false; break;
        case 'rotate': case 'rotatez': n = rotation(0, 0, 1, angle(0)); break;
        case 'rotatex': n = rotation(1, 0, 0, angle(0)); flat = false; break;
        case 'rotatey': n = rotation(0, 1, 0, angle(0)); flat = false; break;
        case 'rotate3d': n = rotation(v[0], v[1], v[2], angle(3)); flat = false; break;
        case 'skew': n[4] = Math.tan(angle(0) * Math.PI / 180); n[1] = Math.tan(angle(1) * Math.PI / 180); break;
        case 'skewx': n[4] = Math.tan(angle(0) * Math.PI / 180); break;
        case 'skewy': n[1] = Math.tan(angle(0) * Math.PI / 180); break;
        default: throw new DOMException("Failed to parse '" + text + "'.", 'SyntaxError');
      }
      m = multiply(m, n);
    }
    return { m: m, flat: flat };
  }
  function read(init) {
    if (init === undefined) return { m: UNIT.slice(), flat: true };
    if (typeof init === 'string') return parse(init);
    if (init instanceof DOMMatrixReadOnly) return { m: init._m.slice(), flat: init.is2D };
    var v = typeof init[Symbol.iterator] === 'function' ? Array.from(init, Number) : null;
    if (v && v.length === 16) return { m: v, flat: false };
    if (!v) v = ['a', 'b', 'c', 'd', 'e', 'f'].map(function (k, i) { var x = init[k]; if (x === undefined) x = init[['m11', 'm12', 'm21', 'm22', 'm41', 'm42'][i]]; return num(x, i === 0 || i === 3 ? 1 : 0); });
    if (v.length !== 6) throw new TypeError('The sequence must contain 6 elements for a 2D matrix or 16 elements for a 3D matrix.');
    return { m: [v[0], v[1], 0, 0, v[2], v[3], 0, 0, 0, 0, 1, 0, v[4], v[5], 0, 1], flat: true };
  }
  function build(m, flat) { var out = new DOMMatrix(); out._m = m; out.is2D = flat; return out; }
  class DOMMatrixReadOnly {
    constructor(init) {
      var got = read(init);
      Object.defineProperty(this, '_m', { value: got.m, writable: true });
      Object.defineProperty(this, 'is2D', { value: got.flat, writable: true, configurable: true });
    }
    get isIdentity() { return this._m.every(function (v, i) { return v === UNIT[i]; }); }
    multiply(other) { other = new DOMMatrix(other); return build(multiply(this._m, other._m), this.is2D && other.is2D); }
    translate(x, y, z) { return this.multiply(shift(num(x, 0), num(y, 0), num(z, 0))); }
    scale(x, y, z, ox, oy, oz) {
      x = num(x, 1); y = num(y, x); z = num(z, 1); ox = num(ox, 0); oy = num(oy, 0); oz = num(oz, 0);
      return this.translate(ox, oy, oz).multiply(build([x, 0, 0, 0, 0, y, 0, 0, 0, 0, z, 0, 0, 0, 0, 1], z === 1 && !oz)).translate(-ox, -oy, -oz);
    }
    scale3d(s, ox, oy, oz) { return this.scale(s, s, s, ox, oy, oz); }
    scaleNonUniform(x, y) { return this.scale(x, y); }
    rotate(x, y, z) {
      if (y === undefined && z === undefined) { z = x; x = 0; y = 0; }
      x = num(x, 0); y = num(y, 0); z = num(z, 0);
      return build(multiply(this._m, multiply(rotation(0, 0, 1, z), multiply(rotation(0, 1, 0, y), rotation(1, 0, 0, x)))), this.is2D && !x && !y);
    }
    rotateAxisAngle(x, y, z, a) { return build(multiply(this._m, rotation(num(x, 0), num(y, 0), num(z, 0), num(a, 0))), this.is2D && !x && !y); }
    rotateFromVector(x, y) { return this.rotate(Math.atan2(num(y, 0), num(x, 0)) * 180 / Math.PI); }
    skewX(a) { return this.multiply(new DOMMatrix([1, 0, Math.tan(num(a, 0) * Math.PI / 180), 1, 0, 0])); }
    skewY(a) { return this.multiply(new DOMMatrix([1, Math.tan(num(a, 0) * Math.PI / 180), 0, 1, 0, 0])); }
    flipX() { return this.multiply(new DOMMatrix([-1, 0, 0, 1, 0, 0])); }
    flipY() { return this.multiply(new DOMMatrix([1, 0, 0, -1, 0, 0])); }
    inverse() {
      var a = this._m.slice(), out = UNIT.slice();
      for (var c = 0; c < 4; c++) {
        var pivot = c;
        for (var r = c + 1; r < 4; r++) if (Math.abs(a[c * 4 + r]) > Math.abs(a[c * 4 + pivot])) pivot = r;
        if (!a[c * 4 + pivot]) return build(UNIT.map(function () { return NaN; }), false);
        for (var k = 0; k < 4; k++) {
          var t = a[k * 4 + c]; a[k * 4 + c] = a[k * 4 + pivot]; a[k * 4 + pivot] = t;
          t = out[k * 4 + c]; out[k * 4 + c] = out[k * 4 + pivot]; out[k * 4 + pivot] = t;
        }
        var d = a[c * 4 + c];
        for (k = 0; k < 4; k++) { a[k * 4 + c] /= d; out[k * 4 + c] /= d; }
        for (r = 0; r < 4; r++) if (r !== c) {
          var f = a[c * 4 + r];
          for (k = 0; k < 4; k++) { a[k * 4 + r] -= f * a[k * 4 + c]; out[k * 4 + r] -= f * out[k * 4 + c]; }
        }
      }
      return build(out, this.is2D);
    }
    transformPoint(p) {
      p = DOMPoint.fromPoint(p); var m = this._m, v = [p.x, p.y, p.z, p.w];
      var at = function (r) { return m[r] * v[0] + m[4 + r] * v[1] + m[8 + r] * v[2] + m[12 + r] * v[3]; };
      return new DOMPoint(at(0), at(1), at(2), at(3));
    }
    toFloat32Array() { return new Float32Array(this._m); }
    toFloat64Array() { return new Float64Array(this._m); }
    toJSON() { var out = { is2D: this.is2D, isIdentity: this.isIdentity }, self = this; Object.keys(FIELDS).forEach(function (k) { out[k] = self[k]; }); return out; }
    toString() {
      var m = this._m;
      return this.is2D ? 'matrix(' + [m[0], m[1], m[4], m[5], m[12], m[13]].join(', ') + ')' : 'matrix3d(' + m.join(', ') + ')';
    }
    static fromMatrix(m) { return new this(m); }
    static fromFloat32Array(a) { return new this(a); }
    static fromFloat64Array(a) { return new this(a); }
  }
  function shift(x, y, z) { return build([1, 0, 0, 0, 0, 1, 0, 0, 0, 0, 1, 0, x, y, z, 1], !z); }
  class DOMMatrix extends DOMMatrixReadOnly {
    setMatrixValue(text) { var got = parse(String(text)); this._m = got.m; this.is2D = got.flat; return this; }
  }
  ['multiply', 'translate', 'scale', 'scale3d', 'rotate', 'rotateAxisAngle', 'rotateFromVector', 'skewX', 'skewY'].forEach(function (name) {
    DOMMatrix.prototype[name + 'Self'] = function () { var out = this[name].apply(this, arguments); this._m = out._m; this.is2D = out.is2D; return this; };
  });
  DOMMatrix.prototype.invertSelf = function () { var out = this.inverse(); this._m = out._m; this.is2D = out.is2D; return this; };
  DOMMatrix.prototype.preMultiplySelf = function (o) { var out = new DOMMatrix(o).multiply(this); this._m = out._m; this.is2D = out.is2D; return this; };
  var FIELDS = { a: 0, b: 1, c: 4, d: 5, e: 12, f: 13 };
  for (var c = 1; c <= 4; c++) for (var r = 1; r <= 4; r++) FIELDS['m' + c + r] = (c - 1) * 4 + r - 1;
  Object.keys(FIELDS).forEach(function (key) {
    var i = FIELDS[key];
    Object.defineProperty(DOMMatrixReadOnly.prototype, key, {
      get: function () { return this._m[i]; },
      set: function (v) { if (this instanceof DOMMatrix) { this._m[i] = +v; if (!(i in { 0: 1, 1: 1, 4: 1, 5: 1, 12: 1, 13: 1 }) && +v !== UNIT[i]) this.is2D = false; } },
      enumerable: true, configurable: true
    });
  });
  define('DOMRectReadOnly', DOMRectReadOnly); define('DOMRect', DOMRect);
  define('DOMPointReadOnly', DOMPointReadOnly); define('DOMPoint', DOMPoint); define('DOMQuad', DOMQuad);
  define('DOMMatrixReadOnly', DOMMatrixReadOnly); define('DOMMatrix', DOMMatrix); define('WebKitCSSMatrix', DOMMatrix);
})(globalThis);
