// https://webassembly.github.io/spec/js-api/ and .../web-api/
(function (w) {
  'use strict';
  var run = w.__wasm, HANDLE = Symbol('module');
  function hide(target, name, value) { Object.defineProperty(target, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  class CompileError extends Error {}
  class LinkError extends Error {}
  class RuntimeError extends Error {}
  function bytes(source) {
    if (source instanceof ArrayBuffer) return new Uint8Array(source);
    if (ArrayBuffer.isView(source)) return new Uint8Array(source.buffer, source.byteOffset, source.byteLength);
    throw new TypeError('WebAssembly: the first argument must be an ArrayBuffer or a view of one');
  }
  function describe(value) {
    if (value === null || typeof value !== 'object' && typeof value !== 'function') throw new TypeError('WebAssembly: a descriptor object is needed');
    return value;
  }
  function count(value, name, most) {
    var number = Number(value);
    if (!(number > -1 && number <= most)) throw new TypeError('WebAssembly: ' + name + ' must be a number from 0 to ' + most);
    return Math.trunc(number);
  }
  // The sizes of a memory or a table. The largest one is -1 if there is none.
  function limits(type, most) {
    var max = type.maximum === undefined ? -1 : count(type.maximum, "property 'maximum'", 4294967295);
    if (type.initial === undefined) throw new TypeError("WebAssembly: property 'initial' is required");
    var min = count(type.initial, "property 'initial'", 4294967295);
    if (max >= 0 && min > max) throw new RangeError('WebAssembly: the initial size is larger than the maximum');
    if (min > most) throw new RangeError('WebAssembly: could not allocate memory');
    return [min, max];
  }
  function handle(module) {
    if (!(module instanceof Module) || !(HANDLE in module)) throw new TypeError('WebAssembly: a WebAssembly.Module is needed');
    return module[HANDLE];
  }
  class Module {
    constructor(source) {
      var made = run('compile', bytes(source));
      if (typeof made === 'string') throw new CompileError('WebAssembly.Module(): ' + made);
      hide(this, HANDLE, made);
    }
    static exports(module) { return run('exports', handle(module)); }
    static imports(module) { return run('imports', handle(module)); }
    static customSections(module, name) {
      if (name === undefined) throw new TypeError('WebAssembly.Module.customSections(): a name is needed');
      return run('sections', handle(module), String(name));
    }
  }
  class Instance {
    constructor(module, imports) {
      var made = handle(module);
      if (imports !== undefined) describe(imports);
      hide(this, 'exports', Object.freeze(run('instantiate', made, imports)));
      Object.defineProperty(this, 'exports', { writable: false, enumerable: true });
    }
  }
  class Memory {
    constructor(type) {
      describe(type);
      if (type.shared) throw new TypeError('WebAssembly.Memory(): shared memory is not supported');
      var size = limits(type, 65536);
      run('memory', this, size[0], size[1]);
    }
    get buffer() { return run('buffer', this); }
    grow(by) { return run('growMemory', this, count(by, 'the size', 4294967295)); }
  }
  class Table {
    constructor(type, value) {
      describe(type);
      var element = String(type.element);
      if (element !== 'anyfunc' && element !== 'externref') throw new TypeError("WebAssembly.Table(): property 'element' must be a reference type");
      var size = limits(type, 10000000);
      run('table', this, size[0], size[1], element, value === undefined && element === 'anyfunc' ? null : value);
    }
    get length() { return run('length', this); }
    get(index) { return run('get', this, count(index, 'the index', 4294967295)); }
    set(index, value) {
      index = count(index, 'the index', 4294967295);
      run('set', this, index, value, arguments.length > 1);
    }
    grow(by, value) { return run('growTable', this, count(by, 'the size', 4294967295), value, arguments.length > 1); }
  }
  class Global {
    constructor(type, value) {
      describe(type);
      run('global', this, String(type.value), !!type.mutable, value, arguments.length > 1 && value !== undefined);
    }
    get value() { return run('value', this); }
    set value(value) { run('setValue', this, value); }
    valueOf() { return run('value', this); }
  }
  // The bytes are copied right away, the page may change them afterwards.
  function compile(source) {
    var copy;
    try { copy = bytes(source).slice(); } catch (e) { return Promise.reject(e); }
    return Promise.resolve().then(function () { return new Module(copy); });
  }
  function start(module, imports) {
    return module.then(function (module) { return { module: module, instance: new Instance(module, imports) }; });
  }
  function load(source) {
    return Promise.resolve(source).then(function (response) {
      if (!(response instanceof Response)) throw new TypeError('WebAssembly: a Response is needed');
      var type = (response.headers.get('Content-Type') || '').split(';')[0].trim().toLowerCase();
      if (type !== 'application/wasm') throw new TypeError("WebAssembly: Incorrect response MIME type. Expected 'application/wasm'.");
      if (!response.ok) throw new TypeError('WebAssembly: HTTP status code is not ok');
      return response.arrayBuffer();
    }).then(function (buffer) { return new Module(buffer); });
  }
  var WebAssembly = {
    validate: function validate(source) { return typeof run('compile', bytes(source), true) !== 'string'; },
    compile: function (source) { return compile(source); },
    instantiate: function (source, imports) {
      if (source instanceof Module) return Promise.resolve().then(function () { return new Instance(source, imports); });
      return start(compile(source), imports);
    },
    compileStreaming: function (source) { return load(source); },
    instantiateStreaming: function (source, imports) { return start(load(source), imports); }
  };
  [Module, Instance, Memory, Table, Global, CompileError, LinkError, RuntimeError].forEach(function (type) {
    hide(WebAssembly, type.name, type);
    if (type.prototype instanceof Error) hide(type.prototype, 'name', type.name);
    else Object.defineProperty(type.prototype, Symbol.toStringTag, { value: 'WebAssembly.' + type.name, configurable: true });
  });
  Object.defineProperty(WebAssembly, Symbol.toStringTag, { value: 'WebAssembly', configurable: true });
  run('setup', LinkError, RuntimeError, Memory.prototype, Table.prototype, Global.prototype);
  hide(w, 'WebAssembly', WebAssembly);
})(globalThis);
