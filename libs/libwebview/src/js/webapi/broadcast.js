(function (w) {
  'use strict';
  // Channels of one page (HTML, 9.5). Every page has an engine of its own, so
  // other tabs do not take part yet.
  var open = new Map(), later = w.setTimeout.bind(w), clone = w.structuredClone;
  function deliver(channel, type, data) {
    later(function () {
      if (!state.get(channel).closed) channel.dispatchEvent(new MessageEvent(type, { data: data, origin: w.location.origin }));
    }, 0);
  }
  var state = new WeakMap();
  class BroadcastChannel extends EventTarget {
    constructor(name) {
      if (arguments.length < 1) throw new TypeError("Failed to construct 'BroadcastChannel': 1 argument required, but only 0 present.");
      super();
      name = String(name); state.set(this, { name: name, closed: false, handlers: {} });
      if (!open.has(name)) open.set(name, new Set());
      open.get(name).add(this);
    }
    get name() { return state.get(this).name; }
    postMessage(message) {
      var own = state.get(this), self = this;
      if (own.closed) throw new DOMException("Failed to execute 'postMessage' on 'BroadcastChannel': Channel is closed", 'InvalidStateError');
      message = clone(message);
      open.get(own.name).forEach(function (other) { if (other !== self) deliver(other, 'message', clone(message)); });
    }
    close() {
      var own = state.get(this), peers = open.get(own.name); own.closed = true;
      if (peers) { peers.delete(this); if (!peers.size) open.delete(own.name); }
    }
  }
  ['message', 'messageerror'].forEach(function (type) {
    Object.defineProperty(BroadcastChannel.prototype, 'on' + type, {
      get: function () { return state.get(this).handlers[type] || null; },
      set: function (f) {
        var handlers = state.get(this).handlers;
        if (!(type in handlers)) this.addEventListener(type, function (event) { if (handlers[type]) return handlers[type].call(this, event); });
        handlers[type] = typeof f === 'function' ? f : null;
      }, enumerable: true, configurable: true
    });
  });
  Object.defineProperty(BroadcastChannel.prototype, Symbol.toStringTag, { value: 'BroadcastChannel', configurable: true });
  Object.defineProperty(w, 'BroadcastChannel', { value: BroadcastChannel, writable: true, enumerable: false, configurable: true });
})(globalThis);
