// Older names of window functions, and small members of windows and documents.
(function (w) {
  'use strict';
  function define(target, name, value, enumerable) { Object.defineProperty(target, name, { value: value, writable: true, enumerable: !!enumerable, configurable: true }); }
  define(w, 'webkitURL', w.URL);
  define(w, 'webkitRequestAnimationFrame', w.requestAnimationFrame, true);
  define(w, 'webkitCancelAnimationFrame', w.cancelAnimationFrame, true);
  // Only windows that a script opened may be moved, and none can be opened.
  ['focus', 'moveTo', 'moveBy', 'resizeTo', 'resizeBy'].forEach(function (name) { define(w, name, { [name]() {} }[name], true); });
  define(w, 'crossOriginIsolated', false, true);
  define(w, 'originAgentCluster', false, true);

  // Pages cannot send notifications to the system, which is what a page sees
  // that was denied the permission (Notifications API, section 2.2).
  class Notification extends EventTarget {
    constructor(title, options) {
      if (!arguments.length) throw new TypeError("Failed to construct 'Notification': 1 argument required, but only 0 present.");
      super();
      options = options || {};
      this.title = String(title); this.body = String(options.body || ''); this.tag = String(options.tag || '');
      this.icon = String(options.icon || ''); this.data = options.data === undefined ? null : options.data;
      this.onclick = this.onclose = this.onerror = this.onshow = null;
      var self = this;
      setTimeout(function () { var event = new Event('error'); if (typeof self.onerror === 'function') self.onerror(event); self.dispatchEvent(event); }, 0);
    }
    close() {}
    static get permission() { return 'denied'; }
    static get maxActions() { return 0; }
    static requestPermission(callback) { if (typeof callback === 'function') callback('denied'); return Promise.resolve('denied'); }
  }
  define(w, 'Notification', Notification);

  define(Document.prototype, 'cloneNode', function cloneNode(deep) {
    var copy = document.implementation.createHTMLDocument('');
    copy.replaceChildren();
    if (deep) Array.from(this.childNodes).forEach(function (child) {
      if (child.nodeType === 10) child = document.implementation.createDocumentType(child.name, child.publicId, child.systemId);
      else child = copy.importNode(child, true);
      copy.appendChild(child);
    });
    return copy;
  }, true);

  // Like innerHTML, but shadow roots written in the text are attached.
  function parseInto(target, html) {
    target.innerHTML = html;
    Array.from(target.querySelectorAll('template[shadowrootmode]')).forEach(function (template) {
      var mode = template.getAttribute('shadowrootmode').toLowerCase(), host = template.parentNode;
      if (mode !== 'open' && mode !== 'closed' || host.nodeType !== 1 || host.shadowRoot) return;
      // Where no shadow tree is allowed, the template stays as it is.
      try { var root = host.attachShadow({ mode: mode, delegatesFocus: template.hasAttribute('shadowrootdelegatesfocus') }); } catch (refused) { return; }
      root.append(template.content);
      template.remove();
    });
  }
  [Element, ShadowRoot].forEach(function (owner) {
    define(owner.prototype, 'setHTMLUnsafe', function setHTMLUnsafe(html) { parseInto(this, String(html)); }, true);
  });
})(globalThis);
