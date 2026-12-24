// WHATWG Streams: writable and transform streams, pipes. The readable side is
// native (window/readable.rs).
(function (w) {
  'use strict';
  function define(name, value) { var old = Object.getOwnPropertyDescriptor(w, name); if (old && !old.get) return; Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  var native = w.__streams, Readable = native.Stream, STATE = Symbol('state'), CLOSE = {};
  function nothing() {}
  // These rejections are reported elsewhere too.
  function quiet(promise) { promise.then(undefined, nothing); return promise; }
  function rejected(error) { return quiet(Promise.reject(error)); }
  function defer() {
    var d = { done: false };
    d.promise = new Promise(function (resolve, reject) {
      d.resolve = function (value) { d.done = true; resolve(value); };
      d.reject = function (error) { d.done = true; reject(error); };
    });
    return d;
  }
  // The method of a page's object, called later with that object.
  function method(object, name) {
    var f = object == null ? undefined : object[name];
    if (f === undefined) return null;
    if (typeof f !== 'function') throw new TypeError("'" + name + "' is not a function");
    return function () { return f.apply(object, arguments); };
  }
  function attempt(f, a, b) { if (!f) return Promise.resolve(); try { return Promise.resolve(f(a, b)); } catch (error) { return Promise.reject(error); } }
  function limit(strategy, standard) {
    var value = strategy == null ? undefined : strategy.highWaterMark;
    if (value === undefined) return standard;
    value = +value;
    if (!(value >= 0)) throw new RangeError('Invalid highWaterMark');
    return value;
  }
  function keep(object, state) { Object.defineProperty(object, STATE, { value: state }); return state; }
  function state(object, type) {
    var s = object == null ? undefined : object[STATE];
    if (!s || !(object instanceof type)) throw new TypeError('Illegal invocation');
    return s;
  }

  // Writable streams (5.4, 5.5).
  function closing(s) { return !!(s.closeRequest || s.closeRunning); }
  function room(s) { return s.state === 'errored' || s.state === 'erroring' ? null : s.state === 'closed' ? 0 : s.limit - s.total; }
  function pressure(s, on) {
    if (s.writer && on !== s.full) { if (on) s.writer.ready = defer(); else s.writer.ready.resolve(); }
    s.full = on;
  }
  function refuse(writer, name, error) { if (writer[name].done) writer[name] = defer(); writer[name].reject(error); quiet(writer[name].promise); }
  function forget(s) { s.write = s.close = s.abort = s.size = null; }
  function open(s, start, limit) {
    s.state = 'writable'; s.error = undefined; s.writer = null; s.queue = []; s.total = 0; s.limit = limit; s.started = false; s.writes = [];
    s.writing = s.closeRequest = s.closeRunning = s.aborting = null; s.full = limit <= 0;
    s.signal = new AbortController();
    s.controller = Object.create(WritableStreamDefaultController.prototype); keep(s.controller, s);
    Promise.resolve(start ? start(s.controller) : undefined).then(function () { s.started = true; advance(s); }, function (error) { s.started = true; broken(s, error); });
  }
  function advance(s) {
    if (!s.started || s.writing) return;
    if (s.state === 'erroring') { errored(s); return; }
    if (s.state !== 'writable' || !s.queue.length || s.closeRunning) return;
    var next = s.queue[0], run;
    if (next === CLOSE) {
      s.closeRunning = s.closeRequest; s.closeRequest = null; s.queue.shift();
      run = attempt(s.close); forget(s);
      run.then(function () {
        s.closeRunning.resolve(); s.closeRunning = null;
        if (s.state === 'erroring') { s.error = undefined; if (s.aborting) { s.aborting.end.resolve(); s.aborting = null; } }
        s.state = 'closed';
        if (s.writer) s.writer.closed.resolve();
      }, function (error) {
        s.closeRunning.reject(error); s.closeRunning = null;
        if (s.aborting) { s.aborting.end.reject(error); s.aborting = null; }
        broken(s, error);
      });
      return;
    }
    s.writing = s.writes.shift();
    attempt(s.write, next.chunk, s.controller).then(function () {
      s.writing.resolve(); s.writing = null;
      if (s.queue.length) { s.total -= s.queue.shift().size; if (!s.queue.length) s.total = 0; }
      if (!closing(s) && s.state === 'writable') pressure(s, room(s) <= 0);
      advance(s);
    }, function (error) {
      if (s.state === 'writable') forget(s);
      s.writing.reject(error); s.writing = null; broken(s, error);
    });
  }
  function broken(s, error) { if (s.state === 'writable') startError(s, error); else if (s.state === 'erroring') errored(s); }
  function startError(s, error) {
    s.state = 'erroring'; s.error = error;
    if (s.writer) refuse(s.writer, 'ready', error);
    if (!s.writing && !s.closeRunning && s.started) errored(s);
  }
  function errored(s) {
    var abort = s.abort, request = s.aborting, writes = s.writes;
    s.state = 'errored'; s.queue = []; s.total = 0; s.writes = []; s.aborting = null; forget(s);
    writes.forEach(function (d) { d.reject(s.error); });
    function settle() {
      if (s.closeRequest) { s.closeRequest.reject(s.error); s.closeRequest = null; }
      if (s.writer) refuse(s.writer, 'closed', s.error);
    }
    if (!request) return settle();
    if (request.late) { request.end.reject(s.error); return settle(); }
    attempt(abort, request.reason).then(function () { request.end.resolve(); settle(); }, function (error) { request.end.reject(error); settle(); });
  }
  function errorIfNeeded(s, error) { if (s.state === 'writable') { forget(s); startError(s, error); } }
  function abortStream(s, reason) {
    if (s.state === 'closed' || s.state === 'errored') return Promise.resolve();
    s.signal.abort(reason);
    if (s.state === 'closed' || s.state === 'errored') return Promise.resolve();
    if (s.aborting) return s.aborting.end.promise;
    var late = s.state === 'erroring', request = s.aborting = { end: defer(), reason: late ? undefined : reason, late: late };
    if (!late) startError(s, reason);
    return request.end.promise;
  }
  function closeStream(s) {
    if (s.state === 'closed' || s.state === 'errored' || closing(s)) return rejected(new TypeError('Cannot close a stream that is closed, closing or errored'));
    var end = s.closeRequest = defer();
    if (s.writer && s.full && s.state === 'writable') s.writer.ready.resolve();
    s.queue.push(CLOSE); advance(s);
    return end.promise;
  }
  function writeChunk(writer, chunk) {
    var s = writer.stream, size = 1;
    if (s.size) { try { size = +s.size.call(undefined, chunk); } catch (error) { errorIfNeeded(s, error); } }
    if (writer.stream !== s) return rejected(new TypeError('This writer was released'));
    if (s.state === 'errored' || s.state === 'erroring') return rejected(s.error);
    if (closing(s) || s.state === 'closed') return rejected(new TypeError('Cannot write to a stream that is closed or closing'));
    var end = defer(); s.writes.push(end);
    if (!(size >= 0) || size === Infinity) { errorIfNeeded(s, new RangeError('The size of a chunk must be a finite, non-negative number')); return end.promise; }
    s.queue.push({ chunk: chunk, size: size }); s.total += size;
    pressure(s, room(s) <= 0); advance(s);
    return end.promise;
  }
  class WritableStreamDefaultController {
    constructor() { throw new TypeError('Illegal constructor'); }
    get signal() { return state(this, WritableStreamDefaultController).signal.signal; }
    error(reason) { errorIfNeeded(state(this, WritableStreamDefaultController), reason); }
  }
  class WritableStream {
    constructor(sink, strategy) {
      var s = {}, start;
      if (sink === null) throw new TypeError('The sink of a WritableStream is not an object');
      if (sink !== undefined && sink.type !== undefined) throw new RangeError('Invalid type');
      s.size = strategy == null || strategy.size === undefined ? null : strategy.size;
      if (s.size && typeof s.size !== 'function') throw new TypeError("'size' is not a function");
      var high = limit(strategy, 1);
      start = method(sink, 'start'); s.write = method(sink, 'write'); s.close = method(sink, 'close'); s.abort = method(sink, 'abort');
      keep(this, s); open(s, start, high);
    }
    get locked() { return !!state(this, WritableStream).writer; }
    getWriter() { return new WritableStreamDefaultWriter(this); }
    abort(reason) { var s = this[STATE]; return s && !s.writer ? abortStream(s, reason) : rejected(new TypeError('Cannot abort a locked stream')); }
    close() { var s = this[STATE]; return s && !s.writer ? closeStream(s) : rejected(new TypeError('Cannot close a locked stream')); }
  }
  function own(sink, high, size, start) {
    var stream = Object.create(WritableStream.prototype), s = keep(stream, sink);
    s.size = size; open(s, start, high);
    return stream;
  }
  class WritableStreamDefaultWriter {
    constructor(stream) {
      var s = state(stream, WritableStream);
      if (s.writer) throw new TypeError('WritableStream already locked');
      var me = keep(this, { stream: s, ready: defer(), closed: defer() });
      s.writer = me;
      if (s.state === 'writable') { if (closing(s) || !s.full) me.ready.resolve(); }
      else if (s.state === 'closed') { me.ready.resolve(); me.closed.resolve(); }
      else { refuse(me, 'ready', s.error); if (s.state === 'errored') refuse(me, 'closed', s.error); }
    }
    get closed() { return this[STATE].closed.promise; }
    get ready() { return this[STATE].ready.promise; }
    get desiredSize() { var me = state(this, WritableStreamDefaultWriter); if (!me.stream) throw new TypeError('This writer was released'); return room(me.stream); }
    write(chunk) { var me = this[STATE]; return me && me.stream ? writeChunk(me, chunk) : rejected(new TypeError('This writer was released')); }
    close() { var me = this[STATE]; return me && me.stream ? closeStream(me.stream) : rejected(new TypeError('This writer was released')); }
    abort(reason) { var me = this[STATE]; return me && me.stream ? abortStream(me.stream, reason) : rejected(new TypeError('This writer was released')); }
    releaseLock() {
      var me = state(this, WritableStreamDefaultWriter), error;
      if (!me.stream) return;
      error = new TypeError('This writer was released');
      refuse(me, 'ready', error); refuse(me, 'closed', error);
      me.stream.writer = null; me.stream = null;
    }
  }

  // Transform streams (6.2 to 6.4).
  function transform(target, callbacks, high, size, readHigh, readSize) {
    var t = { callbacks: callbacks, full: undefined, change: null, finish: null }, begin = defer();
    t.controller = Object.create(TransformStreamDefaultController.prototype); keep(t.controller, t);
    function run(chunk) { return attempt(callbacks.transform || function (c) { put(t, c); }, chunk, t.controller).then(undefined, function (error) { failBoth(t, error); throw error; }); }
    function end(f, argument, done) {
      if (t.finish) return t.finish.promise;
      var d = t.finish = defer(), work = attempt(f, argument);
      callbacks.transform = callbacks.flush = callbacks.cancel = nothing;
      work.then(function () { done(d); }, function (error) {
        if (done === cancelled) { errorIfNeeded(t.sink, error); unblock(t); } else t.source.error(error);
        d.reject(error);
      });
      return d.promise;
    }
    function ended(finish) { return function (d) { var failure = native.failure(t.source); if (failure) d.reject(failure[0]); else { finish(); d.resolve(); } }; }
    var why;
    function cancelled(d) { if (t.sink.state === 'errored') d.reject(t.sink.error); else { errorIfNeeded(t.sink, why); unblock(t); d.resolve(); } }
    t.writable = own({
      write: function (chunk) {
        if (!t.full) return run(chunk);
        return t.change.promise.then(function () { if (t.sink.state === 'erroring') throw t.sink.error; return run(chunk); });
      },
      close: function () { return end(callbacks.flush, t.controller, ended(function () { if (native.open(t.source)) t.source.close(); })); },
      abort: function (reason) { return end(callbacks.cancel, reason, ended(function () { t.source.error(reason); })); }
    }, high, size, function () { return begin.promise; });
    t.sink = t.writable[STATE];
    t.readable = new Readable({
      start: function (c) { t.source = c; return begin.promise; },
      pull: function () { block(t, false); return t.change.promise; },
      cancel: function (reason) { why = reason; return end(callbacks.cancel, reason, cancelled); }
    }, { highWaterMark: readHigh, size: readSize || undefined });
    block(t, true);
    keep(target, t);
    begin.resolve(callbacks.start ? callbacks.start(t.controller) : undefined);
  }
  function block(t, on) { if (t.change) t.change.resolve(); t.change = defer(); t.full = on; }
  function unblock(t) { if (t.full) block(t, false); }
  function failBoth(t, error) { t.source.error(error); errorIfNeeded(t.sink, error); unblock(t); }
  function put(t, chunk) {
    if (!native.open(t.source)) throw new TypeError('The readable side is closed');
    try { t.source.enqueue(chunk); } catch (error) { errorIfNeeded(t.sink, error); unblock(t); throw error; }
    if (!native.wants(t.source) && !t.full) block(t, true);
  }
  class TransformStreamDefaultController {
    constructor() { throw new TypeError('Illegal constructor'); }
    get desiredSize() { return state(this, TransformStreamDefaultController).source.desiredSize; }
    enqueue(chunk) { put(state(this, TransformStreamDefaultController), chunk); }
    error(reason) { failBoth(state(this, TransformStreamDefaultController), reason); }
    terminate() { var t = state(this, TransformStreamDefaultController); if (native.open(t.source)) t.source.close(); errorIfNeeded(t.sink, new TypeError('The stream was terminated')); unblock(t); }
  }
  function strategySize(strategy) { var size = strategy == null ? undefined : strategy.size; if (size !== undefined && typeof size !== 'function') throw new TypeError("'size' is not a function"); return size || null; }
  class TransformStream {
    constructor(transformer, writableStrategy, readableStrategy) {
      if (transformer === null) throw new TypeError('The transformer is not an object');
      if (transformer !== undefined && (transformer.readableType !== undefined || transformer.writableType !== undefined)) throw new RangeError('Invalid type');
      transform(this, { start: method(transformer, 'start'), transform: method(transformer, 'transform'), flush: method(transformer, 'flush'), cancel: method(transformer, 'cancel') },
        limit(writableStrategy, 1), strategySize(writableStrategy), limit(readableStrategy, 0), strategySize(readableStrategy));
    }
    get readable() { return state(this, TransformStream).readable; }
    get writable() { return state(this, TransformStream).writable; }
  }

  class CountQueuingStrategy { constructor(init) { this.highWaterMark = +init.highWaterMark; } get size() { return one; } }
  class ByteLengthQueuingStrategy { constructor(init) { this.highWaterMark = +init.highWaterMark; } get size() { return byteLength; } }
  function one() { return 1; }
  function byteLength(chunk) { return chunk.byteLength; }

  class TextDecoderStream {
    constructor(label, options) {
      var decoder = new TextDecoder(label === undefined ? 'utf-8' : label, options);
      transform(this, {
        transform: function (chunk, c) { var text = decoder.decode(chunk, { stream: true }); if (text) c.enqueue(text); },
        flush: function (c) { var text = decoder.decode(); if (text) c.enqueue(text); }
      }, 1, null, 0, null);
      this[STATE].decoder = decoder;
    }
    get encoding() { return this[STATE].decoder.encoding; }
    get fatal() { return this[STATE].decoder.fatal; }
    get ignoreBOM() { return this[STATE].decoder.ignoreBOM; }
    get readable() { return this[STATE].readable; }
    get writable() { return this[STATE].writable; }
  }
  class TextEncoderStream {
    constructor() {
      var encoder = new TextEncoder(), high = '';
      transform(this, {
        transform: function (chunk, c) {
          var text = high + String(chunk), last = text.charCodeAt(text.length - 1);
          high = '';
          // Half of a pair waits for the other half.
          if (last >= 0xd800 && last < 0xdc00) { high = text.slice(-1); text = text.slice(0, -1); }
          if (text) c.enqueue(encoder.encode(text));
        },
        flush: function (c) { if (high) c.enqueue(new Uint8Array([0xef, 0xbf, 0xbd])); }
      }, 1, null, 0, null);
    }
    get encoding() { return 'utf-8'; }
    get readable() { return this[STATE].readable; }
    get writable() { return this[STATE].writable; }
  }

  // Members of ReadableStream that are built on readers.
  var getReader = Readable.prototype.getReader;
  function isLocked(stream) { return stream.locked; }
  function pipe(source, target, options) {
    var o = options || {}, keepOpen = !!o.preventClose, keepTarget = !!o.preventAbort, keepSource = !!o.preventCancel, signal = o.signal;
    var reader = getReader.call(source), writer = new WritableStreamDefaultWriter(target), me = writer[STATE], s = me.stream;
    return new Promise(function (resolve, reject) {
      var over = false, reading = false, drained = false, last = Promise.resolve();
      function leave(failed, error) {
        writer.releaseLock(); reader.releaseLock();
        if (signal) signal.removeEventListener('abort', onAbort);
        if (failed) reject(error); else resolve();
      }
      function stop(action, failed, error) {
        if (over) return;
        over = true;
        function go() { if (!action) leave(failed, error); else action().then(function () { leave(failed, error); }, function (e) { leave(true, e); }); }
        if (s.state === 'writable' && !closing(s)) last.then(go, go); else go();
      }
      function finished() { stop(keepOpen ? null : function () { return closing(s) || s.state === 'closed' ? Promise.resolve() : s.state === 'errored' ? rejected(s.error) : closeStream(s); }, false); }
      function onAbort() {
        var error = signal.reason;
        stop(function () {
          var work = [];
          if (!keepTarget) work.push(s.state === 'writable' ? abortStream(s, error) : Promise.resolve());
          if (!keepSource) work.push(reader.cancel(error));
          return Promise.all(work);
        }, true, error);
      }
      function next() {
        if (over || s.state !== 'writable') return;
        if (drained) return finished();
        if (room(s) <= 0) { me.ready.promise.then(next, nothing); return; }
        reading = true;
        reader.read().then(function (item) {
          reading = false;
          if (over) return;
          if (item.done) return finished();
          last = quiet(writeChunk(me, item.value));
          next();
        }, nothing);
      }
      if (signal) { if (signal.aborted) { onAbort(); return; } signal.addEventListener('abort', onAbort); }
      reader.closed.then(function () { drained = true; if (!reading) finished(); }, function (error) { stop(keepTarget ? null : function () { return abortStream(s, error); }, true, error); });
      me.closed.promise.then(function () { targetGone(new TypeError('The target is closed')); }, targetGone);
      function targetGone(error) { stop(keepSource ? null : function () { return reader.cancel(error); }, true, error); }
      if (closing(s)) targetGone(new TypeError('The target is closing')); else next();
    });
  }
  function tee(stream) {
    var reader = getReader.call(stream), reading = false, again = false, gone = [false, false], why = [], end = defer(), controls = [];
    function pull() {
      if (reading) { again = true; return; }
      reading = true;
      reader.read().then(function (item) {
        if (item.done) {
          reading = false;
          controls.forEach(function (c, i) { if (!gone[i] && native.open(c)) c.close(); });
          if (!gone[0] || !gone[1]) end.resolve();
          return;
        }
        again = false;
        controls.forEach(function (c, i) { if (!gone[i] && native.open(c)) c.enqueue(item.value); });
        reading = false;
        if (again) pull();
      }, function () { reading = false; });
    }
    var branches = [0, 1].map(function (i) {
      return new Readable({
        start: function (c) { controls[i] = c; }, pull: pull,
        cancel: function (reason) { gone[i] = true; why[i] = reason; if (gone[1 - i]) end.resolve(reader.cancel(why)); return end.promise; }
      });
    });
    reader.closed.then(undefined, function (error) { controls.forEach(function (c) { c.error(error); }); if (!gone[0] || !gone[1]) end.resolve(); });
    return branches;
  }
  function values(options) {
    var reader = getReader.call(this), stay = !!(options && options.preventCancel), ongoing = null, over = false;
    function queue(step) { return ongoing = ongoing ? ongoing.then(step, step) : step(); }
    var iterator = Object.create(asyncIterator);
    iterator.next = function () {
      return queue(function () {
        if (over) return Promise.resolve({ value: undefined, done: true });
        return reader.read().then(function (item) { if (item.done) { over = true; reader.releaseLock(); } return item; }, function (error) { over = true; reader.releaseLock(); throw error; });
      });
    };
    iterator.return = function (value) {
      return queue(function () {
        if (over) return Promise.resolve({ value: value, done: true });
        over = true;
        var end = stay ? Promise.resolve() : reader.cancel(value);
        reader.releaseLock();
        return end.then(function () { return { value: value, done: true }; });
      });
    };
    return iterator;
  }
  var asyncIterator = {};
  asyncIterator[Symbol.asyncIterator] = function () { return this; };
  function from(source) {
    var make = source[Symbol.asyncIterator] || source[Symbol.iterator];
    if (typeof make !== 'function') throw new TypeError('The value is not iterable');
    var iterator = make.call(source);
    return new Readable({
      pull: function (c) { return Promise.resolve(iterator.next()).then(function (item) { if (item.done) return c.close(); return Promise.resolve(item.value).then(function (value) { c.enqueue(value); }); }); },
      cancel: function (reason) { if (typeof iterator.return === 'function') return iterator.return(reason); }
    }, { highWaterMark: 0 });
  }
  // All bytes of a body in one buffer.
  function drain(stream) {
    var reader = getReader.call(stream), parts = [], size = 0;
    function next(item) {
      if (!item.done) {
        if (!(item.value instanceof Uint8Array)) { var error = new TypeError('A body stream must deliver Uint8Array chunks'); reader.cancel(error); throw error; }
        parts.push(item.value); size += item.value.byteLength;
        return reader.read().then(next);
      }
      var all = new Uint8Array(size), at = 0;
      parts.forEach(function (part) { all.set(part, at); at += part.byteLength; });
      return all.buffer;
    }
    return reader.read().then(next);
  }
  function member(target, name, value) { Object.defineProperty(target, name, { value: value, writable: true, enumerable: typeof name === 'string', configurable: true }); }
  member(Readable.prototype, 'pipeTo', function pipeTo(target, options) {
    if (!(target instanceof WritableStream) || !target[STATE]) return rejected(new TypeError('The target is not a WritableStream'));
    if (isLocked(this) || isLocked(target)) return rejected(new TypeError('Cannot pipe a locked stream'));
    try { return pipe(this, target, options); } catch (error) { return rejected(error); }
  });
  member(Readable.prototype, 'pipeThrough', function pipeThrough(pair, options) {
    if (pair == null || !(pair.readable instanceof Readable) || !(pair.writable instanceof WritableStream)) throw new TypeError('The transform needs a readable and a writable stream');
    if (isLocked(this) || isLocked(pair.writable)) throw new TypeError('Cannot pipe a locked stream');
    quiet(pipe(this, pair.writable, options));
    return pair.readable;
  });
  member(Readable.prototype, 'tee', function () { return tee(this); });
  member(Readable.prototype, 'values', values);
  member(Readable.prototype, Symbol.asyncIterator, values);
  member(Readable, 'from', from);
  [WritableStream, WritableStreamDefaultWriter, WritableStreamDefaultController, TransformStream, TransformStreamDefaultController,
    ByteLengthQueuingStrategy, CountQueuingStrategy, TextEncoderStream, TextDecoderStream].forEach(function (type) {
    Object.defineProperty(type.prototype, Symbol.toStringTag, { value: type.name, configurable: true });
    define(type.name, type);
  });
  define('__streamDrain', drain);
  define('__streamTee', tee);
})(globalThis);
