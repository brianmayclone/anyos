(function (w) {
  'use strict';
  function define(target, name, value) { Object.defineProperty(target, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  function getter(target, name, get, set) { Object.defineProperty(target, name, { get: get, set: set || function (v) { define(target, name, v); }, enumerable: true, configurable: true }); }

  // Performance timeline: entries exist on performance, observers are served from there.
  var TYPES = ['mark', 'measure', 'navigation', 'resource'];
  class PerformanceObserverEntryList {
    constructor(entries) { define(this, '_entries', entries); }
    getEntries() { return this._entries.slice(); }
    getEntriesByType(type) { return this._entries.filter(function (e) { return e.entryType === type; }); }
    getEntriesByName(name, type) { return this._entries.filter(function (e) { return e.name === name && (type === undefined || e.entryType === type); }); }
  }
  var observers = [];
  class PerformanceObserver {
    constructor(callback) {
      if (typeof callback !== 'function') throw new TypeError("Failed to construct 'PerformanceObserver': parameter 1 is not of type 'Function'.");
      define(this, '_callback', callback); define(this, '_types', []); define(this, '_queue', []);
    }
    observe(options) {
      options = options || {};
      if (!options.entryTypes && !options.type) throw new TypeError("Failed to execute 'observe' on 'PerformanceObserver': An observe() call must include either entryTypes or type arguments.");
      var types = (options.entryTypes || [options.type]).filter(function (t) { return TYPES.indexOf(t) >= 0; });
      this._types = options.entryTypes ? types : this._types.concat(types);
      if (observers.indexOf(this) < 0) observers.push(this);
      if (options.type && options.buffered && types.length) { this._queue.push.apply(this._queue, performance.getEntriesByType(options.type)); schedule(this); }
      watch();
    }
    disconnect() { this._types = []; this._queue = []; var i = observers.indexOf(this); if (i >= 0) observers.splice(i, 1); }
    takeRecords() { return this._queue.splice(0); }
  }
  Object.defineProperty(PerformanceObserver, 'supportedEntryTypes', { get: function () { return Object.freeze(TYPES.slice()); }, enumerable: true, configurable: true });
  function schedule(observer) {
    if (observer._pending) return;
    define(observer, '_pending', true);
    setTimeout(function () {
      observer._pending = false;
      var entries = observer.takeRecords();
      if (entries.length) observer._callback.call(observer, new PerformanceObserverEntryList(entries), observer, { droppedEntriesCount: 0 });
    }, 0);
  }
  var watching = false;
  function watch() {
    if (watching) return; watching = true;
    ['mark', 'measure'].forEach(function (name) {
      var original = performance[name];
      define(performance, name, function () {
        var entry = original.apply(performance, arguments);
        observers.forEach(function (o) { if (entry && o._types.indexOf(name) >= 0) { o._queue.push(entry); schedule(o); } });
        return entry;
      });
    });
  }
  define(w, 'PerformanceObserver', PerformanceObserver); define(w, 'PerformanceObserverEntryList', PerformanceObserverEntryList);

  define(w, 'reportError', function reportError(error) {
    var event = new ErrorEvent('error', { message: error && error.message !== undefined ? String(error.message) : String(error), error: error, cancelable: true });
    if (typeof w.onerror === 'function') w.onerror(event.message, '', 0, 0, error);
    w.dispatchEvent(event);
    if (!event.defaultPrevented) console.error(error);
  });

  var queues = { 'user-blocking': [], 'user-visible': [], background: [] };
  define(w, 'scheduler', {
    postTask: function (callback, options) {
      options = options || {}; var signal = options.signal, queue = queues[options.priority] || queues['user-visible'];
      return new Promise(function (resolve, reject) {
        if (signal && signal.aborted) return reject(signal.reason);
        var task = function () { if (signal && signal.aborted) return; try { resolve(callback()); } catch (e) { reject(e); } };
        if (signal) signal.addEventListener('abort', function () { reject(signal.reason); }, { once: true });
        setTimeout(function () {
          queue.push(task);
          setTimeout(function () { var next = queues['user-blocking'].shift() || queues['user-visible'].shift() || queues.background.shift(); if (next) next(); }, 0);
        }, options.delay || 0);
      });
    },
    yield: function () { return new Promise(function (resolve) { setTimeout(resolve, 0); }); }
  });

  define(w, 'Audio', constructorLike(function Audio(src) {
    var element = document.createElement('audio'); element.setAttribute('preload', 'auto');
    if (src !== undefined) element.src = src; return element;
  }, w.HTMLAudioElement));
  define(w, 'Option', constructorLike(function Option(text, value, defaultSelected, selected) {
    var element = document.createElement('option');
    if (text !== undefined && text !== '') element.textContent = text;
    if (value !== undefined) element.setAttribute('value', value);
    if (defaultSelected) element.setAttribute('selected', '');
    if (selected) element.selected = true; return element;
  }, w.HTMLOptionElement));
  function constructorLike(fn, base) { if (base) fn.prototype = base.prototype; return fn; }

  var host = location.hostname;
  define(w, 'isSecureContext', location.protocol === 'https:' || location.protocol === 'file:' || /^(localhost|.*\.localhost|127\..*|\[::1\])$/.test(host));
  getter(w, 'origin', function () { return location.origin; });
  getter(w, 'closed', function () { return false; });
  define(w, 'status', '');
  ['screenX', 'screenY', 'screenLeft', 'screenTop'].forEach(function (n) { define(w, n, 0); });
  define(w, 'blur', function blur() {}); define(w, 'stop', function stop() {});
  ['locationbar', 'menubar', 'personalbar', 'scrollbars', 'statusbar', 'toolbar'].forEach(function (n) { define(w, n, { visible: true }); });
  define(w, 'clientInformation', navigator);
  define(w, 'external', { AddSearchProvider: function () {}, IsSearchProviderInstalled: function () {} });

  // One thread owns every buffer here, so plain accesses are atomic.
  var atomics = {};
  function operation(name, next) { atomics[name] = function (array, index, value) { var old = array[index]; array[index] = next(old, value); return old; }; }
  operation('add', function (a, b) { return a + b; }); operation('sub', function (a, b) { return a - b; });
  operation('and', function (a, b) { return a & b; }); operation('or', function (a, b) { return a | b; });
  operation('xor', function (a, b) { return a ^ b; }); operation('exchange', function (a, b) { return b; });
  atomics.load = function (array, index) { return array[index]; };
  atomics.store = function (array, index, value) { array[index] = value; return value; };
  atomics.compareExchange = function (array, index, expected, value) { var old = array[index]; if (old === expected) array[index] = value; return old; };
  atomics.isLockFree = function (size) { return size === 1 || size === 2 || size === 4 || size === 8; };
  atomics.notify = function () { return 0; };
  Object.defineProperty(atomics, Symbol.toStringTag, { value: 'Atomics', configurable: true });
  if (typeof w.Atomics === 'undefined') define(w, 'Atomics', atomics);

  URL.canParse = function canParse(url, base) { try { new URL(url, base); return true; } catch (e) { return false; } };
  URL.parse = function parse(url, base) { try { return new URL(url, base); } catch (e) { return null; } };

  var internals = new WeakMap();
  class CustomStateSet extends Set {}
  class ElementInternals {
    constructor(element) { define(this, '_element', element); this.states = new CustomStateSet(); define(this, '_flags', {}); define(this, '_message', ''); }
    get shadowRoot() { return this._element.shadowRoot; }
    get form() { return this._element.closest('form'); }
    get labels() { return this._element.id ? document.querySelectorAll('label[for="' + CSS.escape(this._element.id) + '"]') : []; }
    get willValidate() { return true; }
    get validity() { var v = { valid: !this._message }; for (var k in this._flags) v[k] = !!this._flags[k]; return v; }
    get validationMessage() { return this._message; }
    setFormValue(value) { define(this, '_value', value); }
    setValidity(flags, message) { this._flags = flags || {}; var bad = false; for (var k in this._flags) bad = bad || this._flags[k]; this._message = bad ? String(message || '') : ''; }
    checkValidity() { return !this._message; }
    reportValidity() { return !this._message; }
  }
  define(w, 'ElementInternals', ElementInternals); define(w, 'CustomStateSet', CustomStateSet);
  define(HTMLElement.prototype, 'attachInternals', function attachInternals() {
    if (this.localName.indexOf('-') < 0) throw new DOMException("Failed to execute 'attachInternals' on 'HTMLElement': Unable to attach ElementInternals to non-custom elements.", 'NotSupportedError');
    if (internals.has(this)) throw new DOMException("Failed to execute 'attachInternals' on 'HTMLElement': ElementInternals for the specified element was already attached.", 'NotSupportedError');
    var value = new ElementInternals(this); internals.set(this, value); return value;
  });
  define(Element.prototype, 'checkVisibility', function checkVisibility(options) {
    if (!this.isConnected) return false;
    for (var e = this; e && e.nodeType === 1; e = e.parentElement) if (getComputedStyle(e).display === 'none') return false;
    var style = getComputedStyle(this);
    if (options && (options.visibilityProperty || options.checkVisibilityCSS) && style.visibility !== 'visible') return false;
    return !(options && (options.opacityProperty || options.checkOpacity) && +style.opacity === 0);
  });
  if (!('getAnimations' in Element.prototype) || true) define(Element.prototype, 'getAnimations', function getAnimations() { return []; });

  define(document, 'getAnimations', function getAnimations() { return []; });
  define(HTMLScriptElement, 'supports', function supports(type) { return /^(classic|module|importmap)$/.test(type); });
  define(document, 'hasFocus', function hasFocus() { return !document.hidden; });
  // What lies under a point, topmost first (CSSOM View, section 5; the order
  // of layers is CSS 2, appendix E, without floats).
  define(document, 'elementsFromPoint', function elementsFromPoint(x, y) {
    if (!(x >= 0 && y >= 0 && x <= innerWidth && y <= innerHeight)) return [];
    var root = document.documentElement, all = document.querySelectorAll('*'), found = [], known = new Map();
    function covers(node) {
      var r = node.getBoundingClientRect();
      return r.width > 0 && r.height > 0 && x >= r.left && x < r.right && y >= r.top && y < r.bottom;
    }
    // `context` leads to the stacking context, `path` to the layer of the
    // node. The point can be cut off for content in the flow (`flow`), and
    // for absolute boxes only by what contains those (`absolute`).
    function place(node) {
      var made = known.get(node);
      if (made) return made;
      var up = node.parentElement ? place(node.parentElement) : { context: [], path: [], flow: false, absolute: false, flex: false };
      var style = getComputedStyle(node), position = style.position, z = style.zIndex;
      var positioned = position !== 'static', index = Array.prototype.indexOf.call(all, node);
      var moved = style.transform !== 'none' && !!style.transform;
      var level = z !== 'auto' && (positioned || up.flex) ? +z : 0;
      var context = z !== 'auto' && (positioned || up.flex) || position === 'fixed' || position === 'sticky' || +style.opacity < 1 || moved || node === root;
      var cut = position === 'fixed' ? false : position === 'absolute' ? up.absolute : up.flow;
      var clips = !/^(visible)?$/.test(style.overflowX) || !/^(visible)?$/.test(style.overflowY);
      var inside = cut || clips && node !== root && node !== document.body && !covers(node);
      var path = context ? up.context.concat([[level, 1, index]]) : positioned ? up.context.concat([[0, 1, index]]) : up.path;
      made = { context: context ? path : up.context, path: path, flow: inside, absolute: positioned || moved ? inside : up.absolute,
        flex: /flex|grid/.test(style.display), cut: cut, own: context || positioned ? path : path.concat([[0, 0, index]]),
        hit: style.visibility !== 'hidden' && style.pointerEvents !== 'none' };
      known.set(node, made);
      return made;
    }
    for (var i = 0; i < all.length; i++) if (covers(all[i])) {
      var at = place(all[i]);
      if (at.hit && !at.cut) found.push([all[i], at.own]);
    }
    found.sort(function (a, b) {
      a = a[1]; b = b[1];
      for (var i = 0; i < a.length && i < b.length; i++)
        for (var k = 0; k < 3; k++) if (a[i][k] !== b[i][k]) return b[i][k] - a[i][k];
      return b.length - a.length;
    });
    found = found.map(function (entry) { return entry[0]; });
    if (found.indexOf(root) < 0) found.push(root);
    return found;
  });
  define(document, 'elementFromPoint', function elementFromPoint(x, y) { return document.elementsFromPoint(x, y)[0] || null; });
  // Editing commands are not implemented; the standard answer is false.
  define(document, 'execCommand', function execCommand(command) {
    if (String(command).toLowerCase() !== 'copy') return false;
    var active = document.activeElement, text = '';
    if (active && typeof active.value === 'string') text = active.selectionStart === undefined || active.selectionStart === active.selectionEnd ? active.value : active.value.slice(active.selectionStart, active.selectionEnd);
    text = text || String(getSelection());
    if (!text) return false;
    navigator.clipboard.writeText(text); return true;
  });
  define(document, 'queryCommandSupported', function (c) { return String(c).toLowerCase() === 'copy'; });
  define(document, 'queryCommandEnabled', function (c) { return String(c).toLowerCase() === 'copy'; });
  define(document, 'queryCommandState', function () { return false; });
  define(document, 'queryCommandValue', function () { return ''; });

  define(navigator, 'maxTouchPoints', 0); define(navigator, 'doNotTrack', null);
  define(navigator, 'userActivation', { hasBeenActive: false, isActive: false });
  define(history, 'scrollRestoration', 'auto');
})(globalThis);
