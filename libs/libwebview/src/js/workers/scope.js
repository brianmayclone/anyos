// Turns the window of a new engine into the global object of a worker.
(function (w) {
  'use strict';
  var native = w.__workers, codec = w.__workerCodec, doc = w.document;
  function hidden(target, name, value) { Object.defineProperty(target, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  function illegal() { throw new TypeError('Illegal constructor'); }
  class WorkerGlobalScope extends EventTarget { constructor() { illegal(); } }
  class DedicatedWorkerGlobalScope extends WorkerGlobalScope { constructor() { illegal(); } }
  class WorkerNavigator { constructor() { illegal(); } }
  class WorkerLocation { constructor() { illegal(); } }
  [WorkerGlobalScope, DedicatedWorkerGlobalScope, WorkerNavigator, WorkerLocation].forEach(function (c) {
    Object.defineProperty(c.prototype, Symbol.toStringTag, { value: c.name, configurable: true });
    hidden(w, c.name, c);
  });
  // Interfaces of documents do not exist here.
  var gone = /^(HTML|SVG|CSS(?!$)|Document|Window$|Element|Node|Attr$|Text$|Comment$|CharacterData$|CDATA|Processing|Shadow|Mutation|Range$|AbstractRange$|StaticRange$|Selection$|TreeWalker$|NamedNodeMap$|DOMImplementation$|DOMParser$|XMLSerializer$|XMLDocument$|XPath|History$|Location$|Navigator$|Screen$|Storage$|Intersection|Resize|UIEvent$|MouseEvent$|KeyboardEvent$|FocusEvent$|PointerEvent$|TouchEvent$|WheelEvent$|InputEvent$|Image$|Audio$|Option$|MediaQuery|StyleSheet|CustomElement|CanvasRendering)/;
  Object.getOwnPropertyNames(w).forEach(function (name) { if (gone.test(name)) native('hide', name); });
  ['document', 'parent', 'top', 'frames', 'opener', 'frameElement', 'length', 'localStorage', 'sessionStorage', 'alert', 'confirm',
    'prompt', 'print', 'open', 'close', 'stop', 'focus', 'blur', 'history', 'screen', 'visualViewport', 'customElements', 'getSelection',
    'getComputedStyle', 'matchMedia', 'scroll', 'scrollTo', 'scrollBy', 'scrollX', 'scrollY', 'pageXOffset', 'pageYOffset', 'innerWidth',
    'innerHeight', 'outerWidth', 'outerHeight', 'screenX', 'screenY', 'screenLeft', 'screenTop', 'devicePixelRatio', 'moveTo', 'moveBy',
    'resizeTo', 'resizeBy', 'postMessage', 'onmessage', 'onload', 'external', 'clientInformation', 'menubar', 'toolbar', 'locationbar',
    'personalbar', 'scrollbars', 'statusbar', 'status', 'event', 'gbar_', 'ScheduleJSWork', 'clarity', 'renderClarity', 'getRequestUUID',
    'getCookie', 'getParameterByName', 'clearEventListeners', 'requestIdleCallback', 'cancelIdleCallback'
  ].forEach(function (name) { native('hide', name); });
  Object.setPrototypeOf(w, DedicatedWorkerGlobalScope.prototype);
  hidden(w, 'name', native('name'));
  function put(name, value) { Object.defineProperty(w, name, { value: value, writable: true, enumerable: true, configurable: true }); }
  put('postMessage', function postMessage(message, options) { codec.checkTransfer(options); native('send', codec.encode(message)); });
  put('close', function close() { native('close'); });
  put('importScripts', function importScripts() {
    for (var i = 0; i < arguments.length; i++) native('import', String(arguments[i]));
  });
  ['message', 'messageerror'].forEach(function (type) { put('on' + type, null); });
  w.addEventListener('error', function (event) {
    if (!event.defaultPrevented) native('fail', String(event.message || ''), String(event.filename || ''), +event.lineno || 0);
  });
  hidden(w, '__receive', function (data) {
    var event = new MessageEvent('message', { data: codec.decode(data) });
    if (typeof w.onmessage === 'function') {
      try { w.onmessage.call(w, event); } catch (error) { w.reportError(error); }
    }
    w.dispatchEvent(event);
  });
})(globalThis);
