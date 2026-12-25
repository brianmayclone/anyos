// The popover attribute (HTML 6.12): boxes above the page that open by script
// or by a button, and close by a click beside them or the escape key.
(function (w) {
  'use strict';
  var proto = w.HTMLElement.prototype, native = w.__popover, invokers = new WeakMap(), soon = new WeakMap();
  // Open popovers that a click beside them closes, the innermost last.
  var open = [];
  function kind(node) {
    var value = node.getAttribute('popover');
    if (value === null) return null;
    value = value.toLowerCase();
    return value === '' || value === 'auto' ? 'auto' : value === 'hint' ? 'hint' : 'manual';
  }
  function shown(node) { return node.matches(':popover-open'); }
  function check(node) {
    if (!(node instanceof w.HTMLElement)) throw new TypeError('Illegal invocation');
    if (kind(node) === null) throw new w.DOMException('The element has no popover attribute.', 'NotSupportedError');
  }
  function event(type, from, to, cancelable, source) {
    var made = new w.ToggleEvent(type, { oldState: from, newState: to, cancelable: cancelable });
    Object.defineProperty(made, 'source', { value: source || null, configurable: true });
    return made;
  }
  // Changes of one turn are told together.
  function tell(node, from, to, source) {
    var waiting = soon.get(node);
    if (waiting) { waiting.to = to; return; }
    waiting = { from: from, to: to };
    soon.set(node, waiting);
    w.setTimeout(function () { soon.delete(node); node.dispatchEvent(event('toggle', waiting.from, waiting.to, false, source)); }, 0);
  }
  function around(outer, node) {
    for (; node; node = node.parentNode || node.host) if (node === outer) return true;
    return false;
  }
  // Whether `node` lies in an open popover or was opened from inside of it.
  function belongs(outer, node) {
    for (var turns = 0; node && turns < 100; turns++) {
      if (around(outer, node)) return true;
      var last = null;
      open.forEach(function (other) { if (other !== outer && around(other, node)) last = other; });
      node = last ? invokers.get(last) : invokers.get(node);
    }
    return false;
  }
  function closeOthers(node) {
    open.slice().reverse().forEach(function (other) { if (!node || !belongs(other, node)) hide(other); });
  }
  function show(node, invoker) {
    check(node);
    if (shown(node)) return;
    if (!node.isConnected) throw new w.DOMException('The element is not connected.', 'InvalidStateError');
    if (invoker) invokers.set(node, invoker); else invokers.delete(node);
    if (!node.dispatchEvent(event('beforetoggle', 'closed', 'open', true, invoker)) || kind(node) === null || shown(node) || !node.isConnected) return;
    if (kind(node) !== 'manual') { closeOthers(node); open.push(node); }
    native(node, true);
    tell(node, 'closed', 'open', invoker);
    var first = node.hasAttribute('autofocus') ? node : node.querySelector('[autofocus]');
    if (first) first.focus();
  }
  function hide(node) {
    if (!shown(node)) return;
    open.slice(open.indexOf(node) + 1 || open.length).reverse().forEach(function (other) { if (belongs(node, other)) hide(other); });
    node.dispatchEvent(event('beforetoggle', 'open', 'closed', false));
    if (!shown(node)) return;
    var at = open.indexOf(node);
    if (at >= 0) open.splice(at, 1);
    native(node, false);
    tell(node, 'open', 'closed');
  }
  function method(name, fn) { Object.defineProperty(proto, name, { value: fn, writable: true, enumerable: true, configurable: true }); }
  method('showPopover', function showPopover(options) { show(this, options && options.source); });
  method('hidePopover', function hidePopover() { check(this); hide(this); });
  method('togglePopover', function togglePopover(options) {
    var force = typeof options === 'object' && options ? options.force : options;
    check(this);
    if (shown(this)) { if (force !== true) hide(this); } else if (force !== false) show(this, options && options.source);
    return shown(this);
  });
  Object.defineProperty(proto, 'popover', {
    get: function popover() { return kind(this); },
    set: function popover(value) { if (value === null || value === undefined) this.removeAttribute('popover'); else this.setAttribute('popover', value); },
    enumerable: true, configurable: true
  });
  function target(button) {
    if (button.disabled || !/^(button|input)$/.test(button.localName)) return null;
    var id = button.getAttribute('popovertarget'), found = id ? button.getRootNode().getElementById(id) : null;
    return found && kind(found) !== null ? found : null;
  }
  [w.HTMLButtonElement, w.HTMLInputElement].forEach(function (owner) {
    Object.defineProperty(owner.prototype, 'popoverTargetElement', {
      get: function () { return target(this); },
      set: function (node) { if (node && node.id) this.setAttribute('popovertarget', node.id); else this.removeAttribute('popovertarget'); },
      enumerable: true, configurable: true
    });
    Object.defineProperty(owner.prototype, 'popoverTargetAction', {
      get: function () { var value = String(this.getAttribute('popovertargetaction')).toLowerCase(); return value === 'show' || value === 'hide' ? value : 'toggle'; },
      set: function (value) { this.setAttribute('popovertargetaction', value); },
      enumerable: true, configurable: true
    });
  });
  // What the browser does by itself: before a click, after it, on escape.
  Object.defineProperty(w, '__popoverInput', { value: function (what, node) {
    open = open.filter(function (other) { return other.isConnected && shown(other); });
    if (what === 'escape') { var top = open[open.length - 1]; if (top) hide(top); return !!top; }
    var button = node.closest && node.closest('[popovertarget]'), wanted = button && target(button);
    if (what === 'beside') { if (!wanted) closeOthers(node); return false; }
    if (!wanted) return false;
    var action = button.popoverTargetAction;
    if (shown(wanted)) { if (action !== 'show') hide(wanted); } else if (action !== 'hide') show(wanted, button);
    return true;
  }, configurable: true });
})(globalThis);
