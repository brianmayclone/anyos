(function (w) {
  'use strict';
  function define(name, value) { var old = Object.getOwnPropertyDescriptor(w, name); if (old && !old.get) return; Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  function tag(Class, name) { Object.defineProperty(Class.prototype, Symbol.toStringTag, { value: name, configurable: true }); }
  var native = w.__fonts, STATES = ['unloaded', 'loading', 'loaded', 'error'], inner = new WeakMap(), FROM_SHEET = {};
  function quiet(promise) { promise.catch(function () {}); return promise; }

  class FontFace {
    constructor(family, source, descriptors) {
      var d = descriptors || {}, self = this, my = { status: 'unloaded', id: 0, key: '', shown: false };
      if (arguments.length < 2) throw new TypeError('2 arguments required, but only ' + arguments.length + ' present.');
      my.values = { family: String(family), style: d.style || 'normal', weight: d.weight || 'normal', stretch: d.stretch || 'normal',
        unicodeRange: d.unicodeRange || 'U+0-10FFFF', variant: 'normal', featureSettings: d.featureSettings || 'normal',
        display: d.display || 'auto', ascentOverride: d.ascentOverride || 'normal', descentOverride: d.descentOverride || 'normal',
        lineGapOverride: d.lineGapOverride || 'normal', sizeAdjust: d.sizeAdjust || '100%' };
      my.loaded = quiet(new Promise(function (done, fail) { my.done = done; my.fail = fail; }));
      inner.set(this, my);
      if (source === FROM_SHEET) return;
      var bytes = source instanceof ArrayBuffer ? new Uint8Array(source)
        : ArrayBuffer.isView(source) ? new Uint8Array(source.buffer, source.byteOffset, source.byteLength) : null;
      var v = my.values, src = bytes ? 'url(data:font/ttf;base64,' + bytes.toBase64() + ')' : String(source);
      my.id = native('add', '@font-face{font-family:' + JSON.stringify(v.family) + ';src:' + src + ';font-style:' + v.style +
        ';font-weight:' + v.weight + ';unicode-range:' + v.unicodeRange + '}');
      if (!my.id) settle(self, 'error', new DOMException("The source provided ('" + src.slice(0, 80) + "') could not be parsed as a value list.", 'SyntaxError'));
      else { faces.set('#' + my.id, this); if (bytes) this.load(); }
    }
    get status() { return inner.get(this).status; }
    get loaded() { return inner.get(this).loaded; }
    load() {
      var my = inner.get(this);
      if (my.status === 'unloaded') {
        var at = index(this);
        if (at >= 0) { native('ask', at); settle(this, 'loading'); }
      }
      return my.loaded;
    }
  }
  ['family', 'style', 'weight', 'stretch', 'unicodeRange', 'variant', 'featureSettings', 'display', 'ascentOverride', 'descentOverride',
    'lineGapOverride', 'sizeAdjust'].forEach(function (name) {
    Object.defineProperty(FontFace.prototype, name, { get: function () { return inner.get(this).values[name]; },
      set: function (value) { inner.get(this).values[name] = String(value); }, enumerable: true, configurable: true });
  });
  tag(FontFace, 'FontFace');

  // The objects of all faces, by the number or the description of the face.
  var faces = new Map(), listed = [];
  function keyOf(entry) { return entry[4] ? '#' + entry[4] : entry[0] + '|' + entry[1] + '|' + entry[2]; }
  function index(face) { var my = inner.get(face), key = my.id ? '#' + my.id : my.key; return native('list').findIndex(function (e) { return keyOf(e) === key; }); }
  function settle(face, status, error) {
    var my = inner.get(face), old = my.status;
    if (old === status) return;
    my.status = status;
    if (status === 'loaded') my.done(face);
    if (status === 'error') my.fail(error || new DOMException('A network error occurred.', 'NetworkError'));
    if (status !== 'loading' && old !== 'loading' || !my.key && !my.shown) return;
    note(face, status);
  }
  // Bring the objects up to date with the document.
  function sync() {
    listed = [];
    return native('list').map(function (entry) {
      var key = keyOf(entry), face = faces.get(key);
      if (!face) {
        face = new FontFace(entry[0], FROM_SHEET, { weight: entry[1], style: entry[2] ? 'italic' : 'normal' });
        inner.get(face).key = key; faces.set(key, face);
      }
      if (!entry[4]) listed.push(face);
      settle(face, STATES[entry[3]] === 'unloaded' ? face.status : STATES[entry[3]]);
      return face;
    });
  }

  class FontFaceSetLoadEvent extends w.Event {
    constructor(type, init) { super(type, init); Object.defineProperty(this, 'fontfaces', { value: Object.freeze(Array.from(init && init.fontfaces || [])), enumerable: true, configurable: true }); }
  }
  tag(FontFaceSetLoadEvent, 'FontFaceSetLoadEvent');

  // One round of loading, from the first face to the last.
  var round = null, set, own = new Set(), ready = null, open = null;
  function fire(type, list) {
    var event = new FontFaceSetLoadEvent(type, { fontfaces: list });
    set.dispatchEvent(event);
  }
  function note(face, status) {
    if (status === 'loading') {
      if (!round) {
        round = { busy: new Set(), done: [], failed: [] };
        if (!open) ready = null;
        setTimeout(fire, 0, 'loading', [face]);
      }
      round.busy.add(face); return;
    }
    if (!round || !round.busy.delete(face)) return;
    (status === 'loaded' ? round.done : round.failed).push(face);
    if (round.busy.size) return;
    var over = round; round = null;
    setTimeout(function () { fire('loadingdone', over.done); if (over.failed.length) fire('loadingerror', over.failed); finish(); }, 0);
  }
  // `ready` waits for the document to be read and for all faces under way.
  function finish() { if (open && !round && document.readyState !== 'loading') { var done = open; open = null; done(set); } }
  function wait() {
    ready = new Promise(function (done) { open = done; });
    if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', function () { setTimeout(finish, 0); });
    else if (!round) setTimeout(finish, 0);
    return ready;
  }
  function wanted(font) {
    var found = native('match', String(font));
    if (!found) throw new DOMException("Could not resolve '" + font + "' as a font.", 'SyntaxError');
    var all = sync();
    return found.map(function (i) { return all[i]; }).filter(function (face) { var my = inner.get(face); return my.key || my.shown; });
  }
  function members() { sync(); return listed.concat(Array.from(own)); }

  class FontFaceSet extends w.EventTarget {
    constructor(token) { if (token !== FROM_SHEET) throw new TypeError('Illegal constructor'); super(); }
    get status() { sync(); return round ? 'loading' : 'loaded'; }
    get ready() { sync(); return ready || wait(); }
    get size() { return members().length; }
    load(font, text) {
      try { return Promise.all(wanted(font).map(function (face) { return face.load(); })); } catch (error) { return Promise.reject(error); }
    }
    check(font, text) { return wanted(font).every(function (face) { return face.status === 'loaded'; }); }
    add(face) {
      var my = inner.get(face);
      if (!my) throw new TypeError("parameter 1 is not of type 'FontFace'.");
      if (my.key) throw new DOMException('Cannot add a CSS-connected FontFace.', 'InvalidModificationError');
      if (!my.shown) { my.shown = true; own.add(face); native('show', my.id); if (my.status === 'loading') note(face, 'loading'); }
      return this;
    }
    delete(face) {
      var my = inner.get(face);
      if (!my || !my.shown) return false;
      my.shown = false; own.delete(face); native('hide', my.id); return true;
    }
    clear() { Array.from(own).forEach(this.delete, this); }
    has(face) { return members().includes(face); }
    forEach(callback, self) { members().forEach(function (face) { callback.call(self, face, face, set); }); }
    values() { return members()[Symbol.iterator](); }
    keys() { return this.values(); }
    entries() { return members().map(function (face) { return [face, face]; })[Symbol.iterator](); }
    [Symbol.iterator]() { return this.values(); }
  }
  ['loading', 'loadingdone', 'loadingerror'].forEach(function (type) {
    var slot = '__on' + type;
    Object.defineProperty(FontFaceSet.prototype, 'on' + type, { get: function () { return this[slot] || null; }, set: function (f) {
      if (this[slot]) this.removeEventListener(type, this[slot]);
      f = typeof f === 'function' ? f : null;
      Object.defineProperty(this, slot, { value: f, writable: true, enumerable: false, configurable: true });
      if (f) this.addEventListener(type, f);
    }, enumerable: true, configurable: true });
  });
  tag(FontFaceSet, 'FontFaceSet');
  set = new FontFaceSet(FROM_SHEET);
  define('FontFace', FontFace); define('FontFaceSet', FontFaceSet); define('FontFaceSetLoadEvent', FontFaceSetLoadEvent);
  Object.defineProperty(w.Document.prototype, 'fonts', { get: function () { return this === document ? set : undefined; }, enumerable: true, configurable: true });
  native('watch', sync);
  sync();
})(globalThis);
