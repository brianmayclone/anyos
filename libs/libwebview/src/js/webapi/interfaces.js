(function (w) {
  'use strict';
  // A version supplied by the page stays.
  function define(name, value) { var old = Object.getOwnPropertyDescriptor(w, name); if (old && !old.get) return; Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  function make(name, Parent) {
    var Class = Parent ? ({ [name]: class extends Parent { constructor() { throw new TypeError('Illegal constructor'); } } })[name]
      : ({ [name]: class { constructor() { throw new TypeError('Illegal constructor'); } } })[name];
    Object.defineProperty(Class.prototype, Symbol.toStringTag, { value: name, configurable: true });
    define(name, Class); return Class;
  }
  // Existing objects get their interface, with the methods on the prototype.
  function adopt(name, object, Parent) {
    var Class = make(name, Parent);
    if (!object) return Class;
    Object.getOwnPropertyNames(object).forEach(function (key) {
      var d = Object.getOwnPropertyDescriptor(object, key);
      if (d && typeof d.value === 'function' && d.configurable) { Object.defineProperty(Class.prototype, key, d); delete object[key]; }
    });
    Object.setPrototypeOf(object, Class.prototype); return Class;
  }
  // Interfaces whose objects are created elsewhere: recognise them by shape.
  function shape(name, test, Parent, members) {
    var Class = make(name, Parent);
    Object.defineProperty(Class, Symbol.hasInstance, { value: function (v) { return v !== null && typeof v === 'object' && !!test(v); }, configurable: true });
    (members || '').split(' ').forEach(function (key) {
      if (key) Object.defineProperty(Class.prototype, key, { get: function () { return undefined; }, enumerable: true, configurable: true });
    });
    return Class;
  }
  adopt('History', w.history); adopt('Screen', w.screen); adopt('Performance', w.performance, w.EventTarget);
  adopt('VisualViewport', w.visualViewport, w.EventTarget);
  adopt('DOMImplementation', document.implementation);
  adopt('NetworkInformation', navigator.connection, w.EventTarget); adopt('Permissions', navigator.permissions);
  adopt('Clipboard', navigator.clipboard, w.EventTarget); adopt('StorageManager', navigator.storage);
  make('Location'); Object.defineProperty(w.Location, Symbol.hasInstance, { value: function (v) { return v === w.location; }, configurable: true });
  shape('NamedNodeMap', function (v) { return typeof v.getNamedItem === 'function'; });
  shape('Selection', function (v) { return typeof v.getRangeAt === 'function'; });
  shape('MediaQueryList', function (v) { return typeof v.media === 'string' && 'matches' in v; }, w.EventTarget);
  shape('MutationRecord', function (v) { return 'addedNodes' in v && 'removedNodes' in v; }, null, 'type target addedNodes removedNodes previousSibling nextSibling attributeName attributeNamespace oldValue');
  shape('IntersectionObserverEntry', function (v) { return 'intersectionRatio' in v; }, null, 'time rootBounds boundingClientRect intersectionRect isIntersecting intersectionRatio target');
  shape('ResizeObserverEntry', function (v) { return 'contentRect' in v && 'target' in v; }, null, 'target contentRect borderBoxSize contentBoxSize devicePixelContentBoxSize');
  shape('TreeWalker', function (v) { return typeof v.parentNode === 'function' && 'currentNode' in v; });
  shape('NodeIterator', function (v) { return typeof v.nextNode === 'function' && 'referenceNode' in v; });
  shape('StyleSheet', function (v) { return 'cssRules' in v && !('selectorText' in v); });
  shape('StyleSheetList', function (v) { return v === document.styleSheets; });
  shape('CSSRuleList', function (v) { return typeof v.length === 'number' && typeof v.item === 'function'; });
  var Rule = shape('CSSRule', function (v) { return 'cssText' in v && typeof v.type === 'number'; }, null, 'cssText parentRule parentStyleSheet type');
  [['CSSStyleRule', 1], ['CSSImportRule', 3], ['CSSMediaRule', 4], ['CSSFontFaceRule', 5], ['CSSKeyframesRule', 7], ['CSSKeyframeRule', 8],
    ['CSSSupportsRule', 12], ['CSSLayerBlockRule', 0], ['CSSContainerRule', 0], ['CSSPropertyRule', 0]].forEach(function (p) {
    shape(p[0], function (v) { return 'cssText' in v && v.type === p[1] && p[1] > 0; }, Rule);
  });
  [['STYLE_RULE', 1], ['CHARSET_RULE', 2], ['IMPORT_RULE', 3], ['MEDIA_RULE', 4], ['FONT_FACE_RULE', 5], ['PAGE_RULE', 6], ['KEYFRAMES_RULE', 7],
    ['KEYFRAME_RULE', 8], ['MARGIN_RULE', 9], ['NAMESPACE_RULE', 10], ['COUNTER_STYLE_RULE', 11], ['SUPPORTS_RULE', 12]].forEach(function (p) { Rule[p[0]] = p[1]; Rule.prototype[p[0]] = p[1]; });
  shape('CSSGroupingRule', function (v) { return 'cssRules' in v && 'cssText' in v; }, Rule);
  shape('CSSConditionRule', function (v) { return 'conditionText' in v; }, Rule);
  define('HTMLDocument', w.Document); define('XMLDocument', w.Document);
  shape('HTMLOptionsCollection', function (v) { return v instanceof w.HTMLCollection; });
  shape('HTMLFormControlsCollection', function (v) { return v instanceof w.HTMLCollection; });
  shape('RadioNodeList', function (v) { return v instanceof w.NodeList && 'value' in v; });
  shape('CanvasRenderingContext2D', function (v) { return typeof v.fillRect === 'function'; });
  shape('CanvasGradient', function (v) { return typeof v.addColorStop === 'function'; });
  shape('CanvasPattern', function (v) { return typeof v.setTransform === 'function' && typeof v.fillRect !== 'function'; });
  shape('TextMetrics', function (v) { return 'actualBoundingBoxAscent' in v; });
  ['PerformanceMark:mark', 'PerformanceMeasure:measure', 'PerformancePaintTiming:paint'].forEach(function (p) {
    p = p.split(':'); shape(p[0], function (v) { return v.entryType === p[1]; }, w.PerformanceEntry);
  });
  shape('PerformanceTiming', function (v) { return 'navigationStart' in v; });
  shape('PermissionStatus', function (v) { return 'state' in v && 'onchange' in v; }, w.EventTarget);
  shape('IdleDeadline', function (v) { return typeof v.timeRemaining === 'function'; });
  shape('AbstractRange', function (v) { return 'startContainer' in v; });
  shape('DOMStringList', function (v) { return typeof v.contains === 'function' && 'length' in v; });
  shape('DOMRectList', function (v) { return 'length' in v; });
  shape('MediaList', function (v) { return 'mediaText' in v; });
  define('StaticRange', class StaticRange { constructor(init) { Object.assign(this, init); } get collapsed() { return this.startContainer === this.endContainer && this.startOffset === this.endOffset; } });
  if (typeof w.ImageData !== 'function') define('ImageData', class ImageData {
    constructor(data, width, height) {
      if (typeof data === 'number') { height = width; width = data; data = new Uint8ClampedArray(width * height * 4); }
      this.data = data; this.width = width; this.height = height === undefined ? data.length / 4 / width : height; this.colorSpace = 'srgb';
    }
  });

  // Prototype of every built-in iterator (ECMAScript 27.1.4).
  var proto = Object.getPrototypeOf(Object.getPrototypeOf([][Symbol.iterator]()));
  var Iterator = function Iterator() { if (new.target === undefined || new.target === Iterator) throw new TypeError('Abstract class Iterator not directly constructable'); };
  if (proto && proto !== Object.prototype) Iterator.prototype = proto;
  Iterator.from = function (value) {
    var it = value && typeof value[Symbol.iterator] === 'function' ? value[Symbol.iterator]() : value;
    return it instanceof Iterator ? it : (function* () { for (var r; !(r = it.next()).done;) yield r.value; })();
  };
  define('Iterator', Iterator);

  class FontFace {
    constructor(family, source, descriptors) {
      this.family = String(family); descriptors = descriptors || {};
      this.style = descriptors.style || 'normal'; this.weight = descriptors.weight || 'normal'; this.stretch = descriptors.stretch || 'normal';
      this.unicodeRange = descriptors.unicodeRange || 'U+0-10FFFF'; this.display = descriptors.display || 'auto'; this.featureSettings = 'normal';
      this.status = 'unloaded'; this._source = source; var self = this;
      Object.defineProperty(this, '_source', { enumerable: false });
      this.loaded = new Promise(function (resolve) { Object.defineProperty(self, '_done', { value: resolve }); });
    }
    load() {
      if (this.status === 'unloaded') {
        this.status = 'loading';
        if (typeof this._source === 'string') {
          // The document's own font loading fetches and registers the face.
          var rule = document.createElement('style');
          rule.textContent = '@font-face{font-family:' + JSON.stringify(this.family) + ';src:' + this._source + ';font-style:' + this.style + ';font-weight:' + this.weight + ';unicode-range:' + this.unicodeRange + '}';
          document.head.appendChild(rule);
        }
        var self = this; Promise.resolve().then(function () { self.status = 'loaded'; self._done(self); });
      }
      return this.loaded;
    }
  }
  // Reflects an attribute. Without SMIL both values are the same.
  var texts = new WeakMap(), cache = new WeakMap(), Text = make('SVGAnimatedString');
  function read(v) { var t = texts.get(v); if (!t) throw new TypeError('Illegal invocation'); return t; }
  function attribute(t) { return t.name === 'href' && !t.element.hasAttribute('href') && t.element.hasAttribute('xlink:href') ? 'xlink:href' : t.name; }
  function current() { var t = read(this); return t.element.getAttribute(attribute(t)) || ''; }
  Object.defineProperty(Text.prototype, 'baseVal', { get: current, set: function (v) { var t = read(this); t.element.setAttribute(attribute(t), v); }, enumerable: true, configurable: true });
  Object.defineProperty(Text.prototype, 'animVal', { get: current, enumerable: true, configurable: true });
  [['SVGUseElement', 'href'], ['SVGAElement', 'href'], ['SVGAElement', 'target'], ['SVGImageElement', 'href']].forEach(function (p) {
    Object.defineProperty(w[p[0]].prototype, p[1], { get: function () {
      var known = cache.get(this); if (!known) cache.set(this, known = {});
      if (!known[p[1]]) { known[p[1]] = Object.create(Text.prototype); texts.set(known[p[1]], { element: this, name: p[1] }); }
      return known[p[1]];
    }, enumerable: true, configurable: true });
  });
  if (typeof w.FontFace !== 'function') define('FontFace', FontFace);
  if (document.fonts) adopt('FontFaceSet', document.fonts, w.EventTarget); else make('FontFaceSet');
})(window);
