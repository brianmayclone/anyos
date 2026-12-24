// Less common members of nodes and documents (DOM and HTML Standards).
(function (w) {
  'use strict';
  function method(target, members) {
    Object.getOwnPropertyNames(members).forEach(function (name) { Object.defineProperty(target, name, { value: members[name], writable: true, enumerable: true, configurable: true }); });
  }
  function getter(target, name, get, set) { Object.defineProperty(target, name, { get: get, set: set, enumerable: true, configurable: true }); }
  function part(node, offset, count) {
    var length = node.data.length; offset >>>= 0;
    if (offset > length) throw new DOMException('The offset is larger than the text', 'IndexSizeError');
    return Math.min(length, offset + (count >>> 0));
  }
  method(CharacterData.prototype, {
    substringData(offset, count) { return this.data.slice(offset, part(this, offset, count)); },
    appendData(text) { this.data += text; },
    insertData(offset, text) { this.replaceData(offset, 0, text); },
    deleteData(offset, count) { this.replaceData(offset, count, ''); },
    replaceData(offset, count, text) { var end = part(this, offset, count), old = this.data; this.data = old.slice(0, offset) + text + old.slice(end); },
  });
  method(Text.prototype, { splitText(offset) {
    part(this, offset, 0); var rest = this.ownerDocument.createTextNode(this.data.slice(offset));
    if (this.parentNode) this.parentNode.insertBefore(rest, this.nextSibling);
    this.data = this.data.slice(0, offset); return rest;
  } });
  getter(Text.prototype, 'wholeText', function () {
    if (this.nodeType !== 3) return undefined; var first = this, out = '';
    while (first.previousSibling && first.previousSibling.nodeType === 3) first = first.previousSibling;
    for (; first && first.nodeType === 3; first = first.nextSibling) out += first.data;
    return out;
  });
  var NAMES = { xml: 'http://www.w3.org/XML/1998/namespace', xmlns: 'http://www.w3.org/2000/xmlns/' };
  function element(node) { return node.nodeType === 1 ? node : node.nodeType === 9 ? node.documentElement : node.parentElement; }
  method(Node.prototype, {
    normalize() {
      var child = this.firstChild;
      while (child) {
        var next = child.nextSibling;
        if (child.nodeType === 3) {
          while (next && next.nodeType === 3) { child.data += next.data; next.remove(); next = child.nextSibling; }
          if (!child.data) child.remove();
        } else child.normalize();
        child = next;
      }
    },
    lookupNamespaceURI(prefix) {
      if (NAMES[prefix]) return NAMES[prefix];
      for (var node = element(this); node; node = node.parentElement) {
        if (!prefix && node.namespaceURI) return node.namespaceURI;
        var value = node.getAttribute(prefix ? 'xmlns:' + prefix : 'xmlns'); if (value !== null) return value || null;
      }
      return null;
    },
    isDefaultNamespace(uri) { return this.lookupNamespaceURI(null) === (uri || null); },
    lookupPrefix(uri) {
      for (var node = element(this); uri && node; node = node.parentElement) {
        var hit = Array.from(node.attributes).find(function (a) { return a.name.indexOf('xmlns:') === 0 && a.value === uri; }); if (hit) return hit.name.slice(6);
      }
      return null;
    },
  });
  function byNamespace(uri, name) { return Array.from(this.getElementsByTagName(name)).filter(function (e) { return uri === '*' || e.namespaceURI === (uri || null); }); }
  method(Element.prototype, {
    getElementsByTagNameNS: byNamespace,
    getAttributeNodeNS(uri, name) { return this.getAttributeNode(name); },
    scrollIntoViewIfNeeded(center) { this.scrollIntoView({ block: center === false ? 'nearest' : 'center' }); },
    getHTML() { return this.innerHTML; },
    moveBefore(node, before) { this.insertBefore(node, before); },
  });
  var html = HTMLElement.prototype;
  getter(html, 'outerText', function () { return this.innerText; }, function (text) { this.replaceWith(document.createTextNode(text)); });
  getter(html, 'tabIndex', function () {
    var value = parseInt(this.getAttribute('tabindex'), 10); if (!isNaN(value)) return value;
    return /^(BUTTON|INPUT|SELECT|TEXTAREA|IFRAME|SUMMARY)$/.test(this.tagName) || /^(A|AREA)$/.test(this.tagName) && this.hasAttribute('href') || this.isContentEditable ? 0 : -1;
  }, function (value) { this.setAttribute('tabindex', String(Math.trunc(value) || 0)); });
  getter(html, 'draggable', function () {
    var value = this.getAttribute('draggable'); return value === 'true' || value !== 'false' && (this.tagName === 'IMG' || this.tagName === 'A' && this.hasAttribute('href'));
  }, function (value) { this.setAttribute('draggable', String(!!value)); });
  function inherited(name, off, fallback) {
    return function () { for (var node = this; node; node = node.parentElement) { var value = node.getAttribute(name); if (value !== null) return value.toLowerCase() !== off; } return fallback; };
  }
  getter(html, 'spellcheck', inherited('spellcheck', 'false', true), function (value) { this.setAttribute('spellcheck', String(!!value)); });
  getter(html, 'translate', inherited('translate', 'no', true), function (value) { this.setAttribute('translate', value ? 'yes' : 'no'); });

  // Text for document.write waits here until its elements are complete.
  var buffer = '', anchor = null, held = [];
  var VOID = /^(area|base|br|col|embed|hr|img|input|link|meta|param|source|track|wbr)$/;
  function complete(text) {
    var open = [], tag = /<!--[\s\S]*?(-->|$)|<(\/?)([a-z][^\s\/>]*)((?:"[^"]*"|'[^']*'|[^'">])*)(>|$)/gi, match;
    while ((match = tag.exec(text))) {
      if (!match[3]) { if (!match[1]) return false; continue; }
      if (!match[5]) return false; var name = match[3].toLowerCase();
      if (match[2]) { var at = open.lastIndexOf(name); if (at >= 0) open.length = at; continue; }
      if (VOID.test(name) || /\/$/.test(match[4])) continue;
      if (/^(script|style|textarea|title|noscript|iframe)$/.test(name)) {
        var end = new RegExp('</' + name + '\\s*>', 'gi'); end.lastIndex = tag.lastIndex; if (!end.exec(text)) return false; tag.lastIndex = end.lastIndex; continue;
      }
      open.push(name);
    }
    return !open.length && text.lastIndexOf('<') <= text.lastIndexOf('>');
  }
  function revive(old) {
    var script = document.createElement('script'); Array.from(old.attributes).forEach(function (a) { script.setAttribute(a.name, a.value); });
    script.text = old.textContent; return script;
  }
  function place(node) {
    // Nothing visible belongs in the head: the parser would open the body.
    var at = anchor; anchor = node;
    if (at.parentNode === document.head && !/^(SCRIPT|STYLE|LINK|META|TITLE|BASE|NOSCRIPT|TEMPLATE)$/.test(node.nodeName) && !(node.nodeType === 3 && !node.data.trim()) && node.nodeType !== 8 && document.body) { document.body.insertBefore(node, document.body.firstChild); }
    else at.parentNode.insertBefore(node, at.nextSibling);
  }
  function flush(final) {
    if (!anchor || !anchor.parentNode || !buffer || !final && !complete(buffer)) return;
    var template = document.createElement('template'); template.innerHTML = buffer; buffer = '';
    Array.from(template.content.querySelectorAll('script')).forEach(function (old) { old.setAttribute('data-anyos-written', ''); });
    held.push.apply(held, Array.from(template.content.childNodes));
    release(final);
  }
  // What follows a script waits for it, as it does for the parser.
  function release(final) {
    while (held.length) {
      var node = held[0], script = node.nodeType === 1 && (node.matches('[data-anyos-written]') ? node : node.querySelector('[data-anyos-written]'));
      if (script && !final) return;
      held.shift();
      if (script === node && script) { script.removeAttribute('data-anyos-written'); 
        script = revive(script); script.__written = true;
        // What this script writes comes before the text that follows it.
        var rest = held, text = buffer; held = []; buffer = ''; place(script);
        for (var round = 0; round < 64 && (buffer || held.length); round++) { if (buffer) flush(true); else release(true); }
        held = rest; buffer = text;
      }
      else {
        place(node);
        if (script) Array.from(node.querySelectorAll('[data-anyos-written]')).forEach(function (old) { old.removeAttribute('data-anyos-written'); var fresh = revive(old); fresh.__written = true; old.replaceWith(fresh); });
      }
    }
  }
  method(Document.prototype, {
    write() {
      var text = Array.prototype.join.call(arguments, ''), script = this.__parserScript;
      if (this !== document) return;
      if (!script) {
        // Scripts without a place in the source text cannot write to a loading page.
        if (this.currentScript || this.readyState === 'loading') return;
        if (!this.__opened) this.open();
        var template = this.createElement('template'); template.innerHTML = text; this.body.appendChild(template.content); return;
      }
      if (!anchor) anchor = script;
      buffer += text; flush(false);
    },
    writeln() { this.write(Array.prototype.join.call(arguments, '') + '\n'); },
    open() { if (this === document && !this.__parserScript && !this.currentScript && this.readyState !== 'loading') { this.head.replaceChildren(); this.body.replaceChildren(); Object.defineProperty(this, '__opened', { value: true, writable: true, configurable: true, enumerable: false }); } return this; },
    close() { if (this.__opened) this.__opened = false; },
    __endWrite() {
      for (var round = 0; round < 64 && (buffer || held.length); round++) { if (buffer) flush(true); else release(true); }
      buffer = ''; held = []; anchor = null;
    },
    createAttribute(name) { var holder = document.createElement('i'); holder.setAttribute(name, ''); var attr = holder.getAttributeNode(name); return attr; },
    createAttributeNS(uri, name) { return this.createAttribute(name); },
    getElementsByTagNameNS: byNamespace,
  });
  var doc = Document.prototype;
  Object.defineProperty(doc, '__endWrite', { enumerable: false });
  function two(n) { return String(n).padStart(2, '0'); }
  var loaded = new Date();
  getter(doc, 'lastModified', function () { return two(loaded.getMonth() + 1) + '/' + two(loaded.getDate()) + '/' + loaded.getFullYear() + ' ' + two(loaded.getHours()) + ':' + two(loaded.getMinutes()) + ':' + two(loaded.getSeconds()); });
  ['charset', 'inputEncoding'].forEach(function (name) { getter(doc, name, function () { return this.characterSet; }); });
  getter(doc, 'dir', function () { return this.documentElement.dir; }, function (value) { this.documentElement.dir = value; });
  getter(doc, 'designMode', function () { return 'off'; }, function () {});
  getter(doc, 'prerendering', function () { return false; }); getter(doc, 'wasDiscarded', function () { return false; });
})(globalThis);
