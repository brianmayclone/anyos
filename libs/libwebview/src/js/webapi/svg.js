(function (w) {
  'use strict';
  function define(name, value) { var old = Object.getOwnPropertyDescriptor(w, name); if (old && !old.get) return; Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  function methods(name, members) {
    var proto = w[name].prototype;
    Object.keys(members).forEach(function (key) { Object.defineProperty(proto, key, { value: members[key], writable: true, enumerable: true, configurable: true }); });
  }
  function getter(name, key, get) { Object.defineProperty(w[name].prototype, key, { get: get, enumerable: true, configurable: true }); }
  function tag(e) { return (e.localName || '').toLowerCase(); }
  function numbers(text) { return (String(text || '').match(/[-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?/gi) || []).map(Number); }
  var CONTAINER = { g: 1, svg: 1, a: 1, 'switch': 1 }, TEXT = { text: 1, tspan: 1, textpath: 1 };
  var SHAPE = { rect: 1, circle: 1, ellipse: 1, line: 1, polyline: 1, polygon: 1, path: 1 };

  // ---- The tree ----
  function owner(e) { for (var p = e.parentElement; p; p = p.parentElement) { var t = tag(p); if (t === 'svg') return p; if (t === 'foreignobject') return null; } return null; }
  function outer(e) { return tag(e) === 'svg' && !owner(e); }

  // ---- Lengths ----
  var UNITS = { px: 1, pt: 4 / 3, pc: 16, 'in': 96, cm: 96 / 2.54, mm: 96 / 25.4, q: 96 / 101.6 };
  function fontSize(e) { return parseFloat(inherited(e, 'font-size', 'fontSize')) || 16; }
  function length(e, text, axis) {
    var m = /^\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?)\s*([a-z%]*)/i.exec(text || ''); if (!m) return 0;
    var v = +m[1], unit = m[2].toLowerCase();
    if (!unit) return v;
    if (unit === '%') { var a = area(owner(e) || e); return v / 100 * (axis === 'x' ? a[0] : axis === 'y' ? a[1] : Math.sqrt((a[0] * a[0] + a[1] * a[1]) / 2)); }
    if (unit === 'em') return v * fontSize(e);
    if (unit === 'ex') return v * fontSize(e) / 2;
    if (unit === 'rem') return v * (parseFloat(getComputedStyle(document.documentElement).fontSize) || 16);
    return v * (UNITS[unit] || 1);
  }
  function size(e, name, axis, missing) { var v = e.getAttribute(name); return v === null || v === 'auto' ? missing || 0 : length(e, v, axis); }
  function viewBox(e) { var v = numbers(e.getAttribute('viewBox')); return v.length === 4 && v[2] > 0 && v[3] > 0 ? v : null; }
  // The content box of the outermost element, in page pixels.
  function content(e) {
    var r = Element.prototype.getBoundingClientRect.call(e), s = getComputedStyle(e), n = function (k) { return parseFloat(s[k]) || 0; };
    var left = n('borderLeftWidth') + n('paddingLeft'), top = n('borderTopWidth') + n('paddingTop');
    return [r.x + left, r.y + top, Math.max(0, r.width - left - n('paddingRight') - n('borderRightWidth')), Math.max(0, r.height - top - n('paddingBottom') - n('borderBottomWidth'))];
  }
  function viewport(e) {
    if (outer(e)) { var c = content(e); return [c[2], c[3]]; }
    var a = area(owner(e)); return [size(e, 'width', 'x', a[0]), size(e, 'height', 'y', a[1])];
  }
  function area(e) { var b = viewBox(e); return b ? [b[2], b[3]] : viewport(e); }

  // ---- Matrices [a b c d e f] ----
  function mul(m, n) { return [m[0] * n[0] + m[2] * n[1], m[1] * n[0] + m[3] * n[1], m[0] * n[2] + m[2] * n[3], m[1] * n[2] + m[3] * n[3], m[0] * n[4] + m[2] * n[5] + m[4], m[1] * n[4] + m[3] * n[5] + m[5]]; }
  function list(text) {
    var out = [], re = /([a-z]+)\s*\(([^)]*)\)/gi, m;
    while ((m = re.exec(text || ''))) {
      var v = numbers(m[2]), name = m[1].toLowerCase(), r = (v[0] || 0) * Math.PI / 180, c = Math.cos(r), s = Math.sin(r), k;
      if (name === 'matrix' && v.length === 6) k = v;
      else if (name === 'translate') k = [1, 0, 0, 1, v[0] || 0, v[1] || 0];
      else if (name === 'scale') k = [v[0], 0, 0, v.length > 1 ? v[1] : v[0], 0, 0];
      else if (name === 'rotate') { k = [c, s, -s, c, 0, 0]; if (v.length > 2) k = mul(mul([1, 0, 0, 1, v[1], v[2]], k), [1, 0, 0, 1, -v[1], -v[2]]); }
      else if (name === 'skewx') k = [1, 0, Math.tan(r), 1, 0, 0];
      else if (name === 'skewy') k = [1, Math.tan(r), 0, 1, 0, 0];
      else return [];
      out.push({ name: name, values: v, matrix: k });
    }
    return out;
  }
  function own(e) {
    var style = e.style && e.style.transform;
    if (style && style !== 'none') { try { var d = new DOMMatrix(style); return [d.a, d.b, d.c, d.d, d.e, d.f]; } catch (x) { /* not supported there */ } }
    return list(e.getAttribute('transform')).reduce(function (m, t) { return mul(m, t.matrix); }, [1, 0, 0, 1, 0, 0]);
  }
  // From the content of an svg element to its viewport.
  function fit(e) {
    var b = viewBox(e); if (!b) return [1, 0, 0, 1, 0, 0];
    var v = viewport(e), sx = v[0] / b[2], sy = v[1] / b[3], how = e.getAttribute('preserveAspectRatio') || 'xMidYMid', x = 0, y = 0;
    if (!/none/.test(how)) {
      sx = sy = /slice/.test(how) ? Math.max(sx, sy) : Math.min(sx, sy);
      x = (v[0] - b[2] * sx) * (/xMin/.test(how) ? 0 : /xMax/.test(how) ? 1 : 0.5);
      y = (v[1] - b[3] * sy) * (/YMin/.test(how) ? 0 : /YMax/.test(how) ? 1 : 0.5);
    }
    return [sx, 0, 0, sy, x - b[0] * sx, y - b[1] * sy];
  }
  // From the coordinates of an element to those around it.
  function local(e) {
    if (tag(e) !== 'svg') return own(e);
    if (outer(e)) { var c = content(e); return mul([1, 0, 0, 1, c[0], c[1]], fit(e)); }
    return mul(mul(own(e), [1, 0, 0, 1, size(e, 'x', 'x'), size(e, 'y', 'y')]), fit(e));
  }
  function screen(e) { var m = local(e); while (!outer(e)) { e = e.parentElement; if (!e) break; m = mul(local(e), m); } return m; }
  function ctm(e) {
    if (tag(e) === 'svg') return fit(e);
    var m = own(e);
    while ((e = e.parentElement)) { if (tag(e) === 'svg') return mul(fit(e), m); m = mul(own(e), m); }
    return m;
  }

  // ---- Boxes [left top right bottom] ----
  function join(a, b) { return !a ? b : !b ? a : [Math.min(a[0], b[0]), Math.min(a[1], b[1]), Math.max(a[2], b[2]), Math.max(a[3], b[3])]; }
  function around(points) { return points.reduce(function (b, p) { return join(b, [p[0], p[1], p[0], p[1]]); }, null); }
  function map(m, b) {
    return b && around([[b[0], b[1]], [b[2], b[1]], [b[2], b[3]], [b[0], b[3]]].map(function (p) { return [m[0] * p[0] + m[2] * p[1] + m[4], m[1] * p[0] + m[3] * p[1] + m[5]]; }));
  }
  function shown(e) { return getComputedStyle(e).display !== 'none'; }
  function box(e, depth) {
    var t = tag(e);
    if (CONTAINER[t]) {
      var all = null;
      for (var c = e.firstElementChild; c; c = c.nextElementSibling) {
        var k = tag(c); if (!CONTAINER[k] && !SHAPE[k] && k !== 'text' && k !== 'image' && k !== 'use' && k !== 'foreignobject' || !shown(c)) continue;
        all = join(all, map(k === 'svg' ? local(c) : own(c), box(c, depth)));
      }
      return all;
    }
    if (TEXT[t]) return textBox(e);
    if (t === 'circle' || t === 'ellipse') {
      var x = size(e, 'cx', 'x'), y = size(e, 'cy', 'y'), rx = t === 'circle' ? size(e, 'r') : size(e, 'rx', 'x', size(e, 'ry', 'y')), ry = t === 'circle' ? rx : size(e, 'ry', 'y', rx);
      return [x - rx, y - ry, x + rx, y + ry];
    }
    if (t === 'rect' || t === 'image' || t === 'foreignobject') { var l = size(e, 'x', 'x'), o = size(e, 'y', 'y'); return [l, o, l + size(e, 'width', 'x'), o + size(e, 'height', 'y')]; }
    if (t === 'use') {
      var id = (e.getAttribute('href') || e.getAttribute('xlink:href') || '').slice(1), to = id && depth < 8 ? document.getElementById(id) : null;
      var b = to && (tag(to) === 'symbol' ? null : map(own(to), box(to, depth + 1)));
      return b && map([1, 0, 0, 1, size(e, 'x', 'x'), size(e, 'y', 'y')], b);
    }
    if (SHAPE[t]) return segments(e).reduce(function (b, s) { return join(b, bounds(s)); }, null);
    return null;
  }

  // ---- Paths: lines [x y x y] and cubic curves [x y x y x y x y] ----
  function arc(x1, y1, rx, ry, turn, large, sweep, x2, y2) {
    rx = Math.abs(rx); ry = Math.abs(ry);
    if (x1 === x2 && y1 === y2) return [];
    if (!rx || !ry) return [[x1, y1, x2, y2]];
    var f = turn * Math.PI / 180, c = Math.cos(f), s = Math.sin(f), dx = (x1 - x2) / 2, dy = (y1 - y2) / 2, x = c * dx + s * dy, y = c * dy - s * dx;
    var over = x * x / (rx * rx) + y * y / (ry * ry); if (over > 1) { rx *= Math.sqrt(over); ry *= Math.sqrt(over); }
    var d = rx * rx * y * y + ry * ry * x * x, k = (large === sweep ? -1 : 1) * Math.sqrt(Math.max(0, (rx * rx * ry * ry - d) / d));
    var cx = k * rx * y / ry, cy = -k * ry * x / rx, mx = c * cx - s * cy + (x1 + x2) / 2, my = s * cx + c * cy + (y1 + y2) / 2;
    var a = Math.atan2((y - cy) / ry, (x - cx) / rx), da = Math.atan2((-y - cy) / ry, (-x - cx) / rx) - a;
    if (sweep && da < 0) da += 2 * Math.PI; if (!sweep && da > 0) da -= 2 * Math.PI;
    var n = Math.max(1, Math.ceil(Math.abs(da) / (Math.PI / 2) - 1e-9)), step = da / n, h = 4 / 3 * Math.tan(step / 4), out = [];
    var at = function (u, v) { return [mx + c * rx * u - s * ry * v, my + s * rx * u + c * ry * v]; };
    for (var i = 0; i < n; i++, a += step) {
      var ca = Math.cos(a), sa = Math.sin(a), cb = Math.cos(a + step), sb = Math.sin(a + step);
      out.push([].concat(i ? at(ca, sa) : [x1, y1], at(ca - h * sa, sa + h * ca), at(cb + h * sb, sb - h * cb), i === n - 1 ? [x2, y2] : at(cb, sb)));
    }
    return out;
  }
  var COUNT = { m: 2, l: 2, h: 1, v: 1, c: 6, s: 4, q: 4, t: 2, a: 7, z: 0 };
  function path(d) {
    var out = [], re = /([mlhvcsqtaz])|([-+]?(?:\d+\.?\d*|\.\d+)(?:e[-+]?\d+)?)/gi, at = 0, cmd = '', x = 0, y = 0, sx = 0, sy = 0, px = 0, py = 0, last = '';
    function number() { re.lastIndex = at; var m = re.exec(d); if (!m || m[1] || /[^\s,]/.test(d.slice(at, m.index))) return NaN; at = re.lastIndex; return +m[2]; }
    function flag() { var m = /^[\s,]*([01])/.exec(d.slice(at, at + 40)); if (!m) return NaN; at += m[0].length; return +m[1]; }
    for (;;) {
      var next = /^[\s,]*([a-z])/i.exec(d.slice(at, at + 40));
      if (next) { cmd = next[1]; at += next[0].length; } else if (!/\S/.test(d.slice(at)) || !cmd || /z/i.test(cmd)) break;
      var k = cmd.toLowerCase(), rel = cmd === k, v = [], n = COUNT[k]; if (n === undefined || !last && k !== 'm') break;
      for (var i = 0; i < n; i++) v.push(k === 'a' && (i === 3 || i === 4) ? flag() : number());
      if (v.some(isNaN)) break;
      if (rel && k !== 'a') v = v.map(function (n, i) { return n + (k === 'h' || k !== 'v' && i % 2 === 0 ? x : y); });
      if (rel && k === 'a') { v[5] += x; v[6] += y; }
      var ex = n > 1 ? v[n - 2] : k === 'h' ? v[0] : k === 'z' ? sx : x, ey = n > 1 ? v[n - 1] : k === 'v' ? v[0] : k === 'z' ? sy : y;
      if (k === 'm') { sx = ex; sy = ey; cmd = rel ? 'l' : 'L'; out.push([ex, ey, ex, ey]); }
      else if (k === 'c') { out.push([x, y].concat(v)); px = v[2]; py = v[3]; }
      else if (k === 's') { var c1 = /[cs]/.test(last) ? [2 * x - px, 2 * y - py] : [x, y]; out.push([x, y].concat(c1, v)); px = v[0]; py = v[1]; }
      else if (k === 'q' || k === 't') {
        var q = k === 'q' ? [v[0], v[1]] : /[qt]/.test(last) ? [2 * x - px, 2 * y - py] : [x, y]; px = q[0]; py = q[1];
        out.push([x, y, x + 2 / 3 * (px - x), y + 2 / 3 * (py - y), ex + 2 / 3 * (px - ex), ey + 2 / 3 * (py - ey), ex, ey]);
      } else if (k === 'a') out = out.concat(arc(x, y, v[0], v[1], v[2], v[3], v[4], ex, ey));
      else out.push([x, y, ex, ey]);
      x = ex; y = ey; last = k;
    }
    return out;
  }
  function bounds(s) {
    var b = around([[s[0], s[1]], [s[s.length - 2], s[s.length - 1]]]); if (s.length === 4) return b;
    for (var i = 0; i < 2; i++) {
      var p = [s[i], s[i + 2], s[i + 4], s[i + 6]], A = -p[0] + 3 * p[1] - 3 * p[2] + p[3], B = 2 * (p[0] - 2 * p[1] + p[2]), C = p[1] - p[0], roots = [];
      if (Math.abs(A) < 1e-9) { if (B) roots.push(-C / B); } else { var D = B * B - 4 * A * C; if (D >= 0) roots.push((-B + Math.sqrt(D)) / (2 * A), (-B - Math.sqrt(D)) / (2 * A)); }
      roots.forEach(function (t) { if (t > 0 && t < 1) { var v = curve(s, t)[i]; b[i] = Math.min(b[i], v); b[i + 2] = Math.max(b[i + 2], v); } });
    }
    return b;
  }
  function curve(s, t) {
    if (s.length === 4) return [s[0] + (s[2] - s[0]) * t, s[1] + (s[3] - s[1]) * t];
    var u = 1 - t, a = u * u * u, b = 3 * u * u * t, c = 3 * u * t * t, d = t * t * t;
    return [a * s[0] + b * s[2] + c * s[4] + d * s[6], a * s[1] + b * s[3] + c * s[5] + d * s[7]];
  }
  function segments(e) {
    var t = tag(e), v, out = [], i;
    if (t === 'path') return path(e.getAttribute('d') || '');
    if (t === 'line') return [[size(e, 'x1', 'x'), size(e, 'y1', 'y'), size(e, 'x2', 'x'), size(e, 'y2', 'y')]];
    if (t === 'polyline' || t === 'polygon') {
      v = numbers(e.getAttribute('points'));
      for (i = 0; i + 1 < v.length; i += 2) out.push(i ? [v[i - 2], v[i - 1], v[i], v[i + 1]] : [v[0], v[1], v[0], v[1]]);
      if (t === 'polygon' && out.length > 1) { var z = out[out.length - 1]; out.push([z[2], z[3], v[0], v[1]]); }
      return out;
    }
    var b = box(e, 0), rx, ry;
    if (t === 'rect') {
      rx = Math.min(size(e, 'rx', 'x', size(e, 'ry', 'y')), (b[2] - b[0]) / 2); ry = Math.min(size(e, 'ry', 'y', rx), (b[3] - b[1]) / 2);
    } else { rx = (b[2] - b[0]) / 2; ry = (b[3] - b[1]) / 2; }
    var a = function (x, y) { return rx && ry ? 'A' + [rx, ry, 0, 0, 1, x, y] : 'L' + [x, y]; };
    if (t !== 'rect') { var my = (b[1] + b[3]) / 2, mx = (b[0] + b[2]) / 2; return path('M' + [b[2], my] + a(mx, b[3]) + a(b[0], my) + a(mx, b[1]) + a(b[2], my)); }
    return path('M' + [b[0] + rx, b[1]] + 'L' + [b[2] - rx, b[1]] + a(b[2], b[1] + ry) + 'L' + [b[2], b[3] - ry] + a(b[2] - rx, b[3]) + 'L' + [b[0] + rx, b[3]] + a(b[0], b[3] - ry) + 'L' + [b[0], b[1] + ry] + a(b[0] + rx, b[1]) + 'z');
  }
  // Points along the way with the distance to each. Scripts ask for many
  // positions on the same path.
  var walked = { key: null, way: null };
  function way(e) {
    var parts = segments(e), key = JSON.stringify(parts); if (walked.key === key) return walked.way;
    var out = [], sum = 0, old = null;
    parts.forEach(function (s) {
      var n = s.length === 4 ? 1 : 64;
      for (var i = 0; i <= n; i++) { var p = curve(s, i / n); if (i && old) sum += Math.hypot(p[0] - old[0], p[1] - old[1]); out.push([p[0], p[1], sum]); old = p; }
    });
    walked = { key: key, way: out }; return out;
  }
  function pointAt(e, distance) {
    var all = way(e), low = 0, high = all.length - 1; if (high < 0) return new DOMPoint(0, 0);
    distance = Math.max(0, Math.min(+distance || 0, all[high][2]));
    while (low < high) { var mid = (low + high) >> 1; if (all[mid][2] < distance) low = mid + 1; else high = mid; }
    var b = all[low], a = all[low - 1] || b, t = b[2] > a[2] ? (distance - a[2]) / (b[2] - a[2]) : 1;
    return new DOMPoint(a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t);
  }

  // ---- Text ----
  // The nearest attribute counts unless a style sheet says something else below.
  function inherited(e, attribute, property) {
    var value = getComputedStyle(e)[property];
    for (var p = e; p && p.namespaceURI === 'http://www.w3.org/2000/svg'; p = p.parentElement) {
      if (p.style && p.style[property]) return value;
      var own = p.getAttribute(attribute); if (own === null) continue;
      if (value !== getComputedStyle(p)[property]) return value;
      var above = p.parentElement; if (above && getComputedStyle(above)[property] !== value) return value;
      if (attribute !== 'font-size') return own;
      return /%|em$/.test(own) && above ? (parseFloat(own) / (/%/.test(own) ? 100 : 1) * fontSize(above)) + 'px' : length(p, own) + 'px';
    }
    return value;
  }
  var pen = null;
  function font(e) {
    var s = parseFloat(inherited(e, 'font-size', 'fontSize')) || 16, space = parseFloat(inherited(e, 'letter-spacing', 'letterSpacing')) || 0;
    var text = [inherited(e, 'font-style', 'fontStyle') || 'normal', inherited(e, 'font-weight', 'fontWeight') || 400, s + 'px', inherited(e, 'font-family', 'fontFamily') || 'sans-serif'].join(' ');
    pen = pen || document.createElement('canvas').getContext('2d');
    pen.font = text; var m = pen.measureText('x');
    return { up: m.fontBoundingBoxAscent, down: m.fontBoundingBoxDescent, wide: function (t) { pen.font = text; return pen.measureText(t).width + space * t.length; } };
  }
  // Pieces of a whole text element: { e, text, x, y, w, up, down }.
  function pieces(root) {
    var out = [], x = 0, y = 0, start = 0, blank = true, keep = false;
    function anchor() {
      var chunk = out.slice(start); start = out.length; if (!chunk.length) return;
      var how = inherited(chunk[0].e, 'text-anchor', 'textAnchor') || 'start', wide = x - chunk[0].x;
      var by = how === 'middle' ? wide / 2 : how === 'end' ? wide : 0; if (by) chunk.forEach(function (p) { p.x -= by; });
    }
    function visit(e, given) {
      var names = ['x', 'y', 'dx', 'dy'], lists = {};
      names.forEach(function (n) { var v = e.getAttribute(n); lists[n] = v === null ? given[n] : v.trim().split(/[\s,]+/).map(function (t) { return length(e, t, n.slice(-1)); }); });
      var f = null, preserve = keep; if (e.getAttribute('xml:space') !== null) keep = e.getAttribute('xml:space') === 'preserve';
      if (/^pre/.test(getComputedStyle(e).whiteSpace)) keep = true;
      for (var c = e.firstChild; c; c = c.nextSibling) {
        if (c.nodeType === 1) { if (TEXT[tag(c)] && shown(c) || tag(c) === 'a') visit(c, lists); continue; }
        if (c.nodeType !== 3) continue;
        var text = c.data.replace(/[\r\n\t]/g, ' ');
        if (!keep) { text = text.replace(/ +/g, ' '); if (blank) text = text.replace(/^ /, ''); }
        while (text) {
          var single = names.some(function (n) { return lists[n] && lists[n].length > 1; }), part = single ? text[0] : text; text = text.slice(part.length);
          f = f || font(e);
          if (lists.x && lists.x.length || lists.y && lists.y.length) anchor();
          if (lists.x && lists.x.length) x = lists.x.shift(); if (lists.y && lists.y.length) y = lists.y.shift();
          var dx = lists.dx && lists.dx.length ? lists.dx.shift() : 0; x += dx; if (lists.dy && lists.dy.length) y += lists.dy.shift();
          var wide = f.wide(part); out.push({ e: e, text: part, x: x, y: y, w: wide, dx: dx, up: f.up, down: f.down }); x += wide; blank = / $/.test(part);
        }
      }
      keep = preserve;
    }
    visit(root, {});
    if (!keep && out.length && blank) { var p = out[out.length - 1], less = p.w - font(p.e).wide(p.text.replace(/ $/, '')); p.text = p.text.replace(/ $/, ''); p.w -= less; x -= less; }
    anchor(); return out;
  }
  function inside(e) { var root = e; while (tag(root) !== 'text' && root.parentElement) root = root.parentElement; return pieces(root).filter(function (p) { return e.contains(p.e); }); }
  function textBox(e) {
    var how = inherited(e, 'dominant-baseline', 'dominantBaseline') || '';
    return inside(e).reduce(function (b, p) {
      var y = p.y + (how === 'middle' ? p.up * 0.3 : how === 'central' ? (p.up - p.down) / 2 : /hanging/.test(how) ? p.up * 0.8 : /before-edge|text-top/.test(how) ? p.up : 0);
      return p.text ? join(b, [p.x, y - p.up, p.x + p.w, y + p.down]) : b;
    }, null);
  }
  function textOf(e) { return inside(e).map(function (p) { return p.text; }).join(''); }

  // ---- Interfaces ----
  function rect(b) { return b ? new DOMRect(b[0], b[1], b[2] - b[0], b[3] - b[1]) : new DOMRect(0, 0, 0, 0); }
  function connected(e) { return e.isConnected; }
  methods('SVGGraphicsElement', {
    getBBox: function getBBox() { return rect(connected(this) ? box(this, 0) : null); },
    getCTM: function getCTM() { return connected(this) ? new DOMMatrix(ctm(this)) : null; },
    getScreenCTM: function getScreenCTM() { return connected(this) ? new DOMMatrix(screen(this)) : null; },
    getBoundingClientRect: function getBoundingClientRect() {
      if (outer(this) || !connected(this)) return Element.prototype.getBoundingClientRect.call(this);
      for (var p = this; p; p = p.parentElement) { if (!shown(p) || /^(defs|symbol|clippath|mask|marker|pattern)$/.test(tag(p))) return rect(null); if (outer(p)) break; }
      return rect(map(screen(this), tag(this) === 'svg' ? [0, 0].concat(area(this)) : box(this, 0)));
    }
  });
  getter('SVGElement', 'ownerSVGElement', function () { return owner(this); });
  getter('SVGElement', 'viewportElement', function () { return owner(this); });
  methods('SVGGeometryElement', {
    getTotalLength: function getTotalLength() { var all = way(this); return all.length ? all[all.length - 1][2] : 0; },
    getPointAtLength: function getPointAtLength(distance) { return pointAt(this, distance); }
  });
  function position(e, index, end) {
    if (index < 0) throw new DOMException('The index is out of range.', 'IndexSizeError');
    var all = inside(e);
    for (var i = 0; i < all.length; i++) {
      var p = all[i]; if (index < p.text.length) { var f = font(p.e); return new DOMPoint(p.x + f.wide(p.text.slice(0, index + (end ? 1 : 0))), p.y); }
      index -= p.text.length;
    }
    throw new DOMException('The index is out of range.', 'IndexSizeError');
  }
  methods('SVGTextContentElement', {
    getComputedTextLength: function getComputedTextLength() { return inside(this).reduce(function (sum, p, i) { return sum + p.w + (i ? p.dx : 0); }, 0); },
    getNumberOfChars: function getNumberOfChars() { return textOf(this).length; },
    getSubStringLength: function getSubStringLength(from, count) {
      var text = textOf(this); if (from >= text.length || from < 0) throw new DOMException('The index is out of range.', 'IndexSizeError');
      var a = position(this, from), b = position(this, Math.min(text.length, from + count) - 1, true); return count ? b.x - a.x : 0;
    },
    getStartPositionOfChar: function getStartPositionOfChar(i) { return position(this, i); },
    getEndPositionOfChar: function getEndPositionOfChar(i) { return position(this, i, true); }
  });

  // Values that show an attribute. Without SMIL both of them are the same.
  function animated(name, get) {
    var type = function () { throw new TypeError('Illegal constructor'); }; Object.defineProperty(type, 'name', { value: name });
    var state = new WeakMap();
    ['baseVal', 'animVal'].forEach(function (key) { Object.defineProperty(type.prototype, key, { get: function () { return get.apply(null, state.get(this)); }, enumerable: true, configurable: true }); });
    define(name, type);
    return function () { var v = Object.create(type.prototype); state.set(v, Array.prototype.slice.call(arguments)); return v; };
  }
  class SVGLength {
    constructor(e, name, axis) { Object.defineProperty(this, '_', { value: [e, name, axis] }); }
    get value() {
      var e = this._[0], v = e.getAttribute(this._[1]);
      if (outer(e) && /width|height/.test(this._[1]) && (v === null || /%/.test(v))) return viewport(e)[this._[2] === 'x' ? 0 : 1];
      return v === null ? 0 : length(e, v, this._[2]);
    }
    set value(v) { this._[0].setAttribute(this._[1], String(+v)); }
    get valueAsString() { return this._[0].getAttribute(this._[1]) || '0'; }
    set valueAsString(v) { this._[0].setAttribute(this._[1], v); }
    get valueInSpecifiedUnits() { return parseFloat(this.valueAsString) || 0; }
    get unitType() { return /%\s*$/.test(this.valueAsString) ? 2 : /[a-z]\s*$/i.test(this.valueAsString) ? 5 : 1; }
  }
  define('SVGLength', SVGLength);
  var animatedLength = animated('SVGAnimatedLength', function (e, name, axis) { return new SVGLength(e, name, axis); });
  [['SVGSVGElement', 'x y width height'], ['SVGRectElement', 'x y width height rx ry'], ['SVGImageElement', 'x y width height'], ['SVGUseElement', 'x y width height'],
    ['SVGCircleElement', 'cx cy r'], ['SVGEllipseElement', 'cx cy rx ry'], ['SVGLineElement', 'x1 y1 x2 y2']].forEach(function (p) {
    p[1].split(' ').forEach(function (name) {
      var axis = name === 'r' ? '' : /x|width/.test(name) ? 'x' : 'y';
      getter(p[0], name, function () { return animatedLength(this, name, axis); });
    });
  });
  var animatedRect = animated('SVGAnimatedRect', function (e) { var b = numbers(e.getAttribute('viewBox')); return new DOMRect(b[0] || 0, b[1] || 0, b[2] || 0, b[3] || 0); });
  getter('SVGSVGElement', 'viewBox', function () { return animatedRect(this); });

  var TYPES = { matrix: 1, translate: 2, scale: 3, rotate: 4, skewx: 5, skewy: 6 }, NAMES = [, 'matrix', 'translate', 'scale', 'rotate', 'skewX', 'skewY'];
  class SVGTransform {
    constructor() { this.type = 1; this.angle = 0; this.matrix = new DOMMatrix(); this._v = null; }
    _set(type, values) { var t = list(NAMES[type] + '(' + values.join(' ') + ')')[0]; this.type = type; this._v = values; this.angle = type > 3 ? values[0] : 0; this.matrix = new DOMMatrix(t.matrix); }
    setMatrix(m) { this._set(1, [m.a, m.b, m.c, m.d, m.e, m.f]); }
    setTranslate(x, y) { this._set(2, [+x, +y]); }
    setScale(x, y) { this._set(3, [+x, +y]); }
    setRotate(a, x, y) { this._set(4, [+a, +x, +y]); }
    setSkewX(a) { this._set(5, [+a]); }
    setSkewY(a) { this._set(6, [+a]); }
    toString() { var m = this.matrix; return this._v ? NAMES[this.type] + '(' + this._v.join(' ') + ')' : 'matrix(' + [m.a, m.b, m.c, m.d, m.e, m.f].join(' ') + ')'; }
  }
  class SVGTransformList {
    constructor(e) {
      Object.defineProperty(this, '_', { value: e });
      var self = this; this._read().forEach(function (t, i) { self[i] = t; });
    }
    _read() { return list(this._.getAttribute('transform')).map(function (t) { var out = new SVGTransform(); out._set(TYPES[t.name], t.values); return out; }); }
    _write(items) {
      var i, old = this.length; for (i = 0; i < old; i++) delete this[i];
      for (i = 0; i < items.length; i++) this[i] = items[i];
      if (items.length) this._.setAttribute('transform', items.join(' ')); else this._.removeAttribute('transform');
    }
    get length() { return this._read().length; }
    get numberOfItems() { return this.length; }
    getItem(i) { var t = this._read()[i]; if (!t) throw new DOMException('The index is out of range.', 'IndexSizeError'); return t; }
    clear() { this._write([]); }
    initialize(t) { this._write([t]); return t; }
    appendItem(t) { this._write(this._read().concat([t])); return t; }
    insertItemBefore(t, i) { var all = this._read(); all.splice(i, 0, t); this._write(all); return t; }
    replaceItem(t, i) { var all = this._read(); this.getItem(i); all[i] = t; this._write(all); return t; }
    removeItem(i) { var all = this._read(), t = this.getItem(i); all.splice(i, 1); this._write(all); return t; }
    createSVGTransformFromMatrix(m) { var t = new SVGTransform(); t.setMatrix(m); return t; }
    consolidate() {
      var all = this._read(); if (!all.length) return null;
      var t = this.createSVGTransformFromMatrix(all.reduce(function (m, t) { return m.multiply(t.matrix); }, new DOMMatrix())); this._write([t]); return t;
    }
    [Symbol.iterator]() { return this._read()[Symbol.iterator](); }
  }
  NAMES.forEach(function (name, i) { SVGTransform['SVG_TRANSFORM_' + name.toUpperCase()] = SVGTransform.prototype['SVG_TRANSFORM_' + name.toUpperCase()] = i; });
  define('SVGTransform', SVGTransform); define('SVGTransformList', SVGTransformList);
  var animatedTransform = animated('SVGAnimatedTransformList', function (e) { return new SVGTransformList(e); });
  getter('SVGGraphicsElement', 'transform', function () { return animatedTransform(this); });
  function points() {
    var v = numbers(this.getAttribute('points')), out = []; for (var i = 0; i + 1 < v.length; i += 2) out.push(new DOMPoint(v[i], v[i + 1]));
    Object.defineProperty(out, 'numberOfItems', { value: out.length }); Object.defineProperty(out, 'getItem', { value: function (i) { return out[i]; } }); return out;
  }
  getter('SVGPolylineElement', 'points', points); getter('SVGPolygonElement', 'points', points);
  methods('SVGSVGElement', {
    createSVGPoint: function createSVGPoint() { return new DOMPoint(); },
    createSVGMatrix: function createSVGMatrix() { return new DOMMatrix(); },
    createSVGRect: function createSVGRect() { return new DOMRect(); },
    createSVGTransform: function createSVGTransform() { return new SVGTransform(); },
    createSVGTransformFromMatrix: function createSVGTransformFromMatrix(m) { var t = new SVGTransform(); t.setMatrix(m); return t; },
    getElementById: function getElementById(id) { return this.querySelector('#' + CSS.escape(id)); }
  });
  define('SVGPoint', DOMPoint); define('SVGRect', DOMRect); define('SVGMatrix', DOMMatrix);
})(globalThis);
