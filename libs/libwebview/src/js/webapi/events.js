(function (w) {
  'use strict';
  // [name, parent, members with their defaults]
  var list = [
    ['ErrorEvent', 'Event', { message: '', filename: '', lineno: 0, colno: 0, error: undefined }],
    ['ProgressEvent', 'Event', { lengthComputable: false, loaded: 0, total: 0 }],
    ['SubmitEvent', 'Event', { submitter: null }],
    ['CloseEvent', 'Event', { wasClean: false, code: 0, reason: '' }],
    ['PageTransitionEvent', 'Event', { persisted: false }],
    ['HashChangeEvent', 'Event', { oldURL: '', newURL: '' }],
    ['StorageEvent', 'Event', { key: null, oldValue: null, newValue: null, url: '', storageArea: null }],
    ['PromiseRejectionEvent', 'Event', { promise: undefined, reason: undefined }],
    ['ClipboardEvent', 'Event', { clipboardData: null }],
    ['FormDataEvent', 'Event', { formData: undefined }],
    ['ToggleEvent', 'Event', { oldState: '', newState: '' }],
    ['BeforeUnloadEvent', 'Event', { returnValue: '' }],
    ['MediaQueryListEvent', 'Event', { media: '', matches: false }],
    ['SecurityPolicyViolationEvent', 'Event', { documentURI: '', blockedURI: '', violatedDirective: '', effectiveDirective: '', disposition: 'enforce', statusCode: 0 }],
    ['TrackEvent', 'Event', { track: null }],
    ['CompositionEvent', 'UIEvent', { data: '' }],
    ['DragEvent', 'MouseEvent', { dataTransfer: null }]
  ];
  list.forEach(function (entry) {
    var name = entry[0], Parent = w[entry[1]], members = entry[2];
    var Class = ({ [name]: class extends Parent {
      constructor(type, init) {
        super(type, init);
        for (var key in members) {
          var value = init && init[key] !== undefined ? init[key] : members[key];
          Object.defineProperty(this, key, { value: value, writable: true, enumerable: true, configurable: true });
        }
      }
    } })[name];
    define(name, Class);
  });
  class DataTransfer {
    constructor() { this.dropEffect = 'none'; this.effectAllowed = 'none'; this._data = {}; this.files = new w.FileList(); this.items = []; }
    get types() { return Object.keys(this._data); }
    getData(type) { return this._data[normal(type)] || ''; }
    setData(type, value) { this._data[normal(type)] = String(value); }
    clearData(type) { if (type === undefined) this._data = {}; else delete this._data[normal(type)]; }
    setDragImage() {}
  }
  define('DataTransfer', DataTransfer);
  function normal(type) { type = String(type).toLowerCase(); return type === 'text' ? 'text/plain' : type === 'url' ? 'text/uri-list' : type; }
  // A version supplied by the page stays.
  function define(name, value) { var old = Object.getOwnPropertyDescriptor(w, name); if (old && !old.get) return; Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
})(globalThis);
