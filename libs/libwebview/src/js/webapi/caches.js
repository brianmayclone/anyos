// https://w3c.github.io/ServiceWorker/#cache-objects
// Like the databases, the stored answers live as long as the page.
(function (w) {
  'use strict';
  var SECRET = {}, all = new Map();
  function define(name, value) { Object.defineProperty(w, name, { value: value, writable: true, enumerable: false, configurable: true }); }
  // Every method answers with a promise, also for wrong arguments.
  function promise(work) { return new Promise(function (good) { good(work()); }); }
  function ask(request, only) {
    if (!(request instanceof Request)) request = new Request(request);
    if (only && !/^https?:/.test(request.url)) throw new TypeError('Request scheme is unsupported');
    if (only && request.method !== 'GET') throw new TypeError("Request method '" + request.method + "' is unsupported");
    return request;
  }
  function plain(url, options) {
    url = url.split('#')[0];
    return options && options.ignoreSearch ? url.split('?')[0] : url;
  }
  function vary(response) { return (response.headers.get('Vary') || '').split(',').map(function (name) { return name.trim().toLowerCase(); }).filter(Boolean); }
  function fits(entry, request, options) {
    if (!(options && options.ignoreMethod) && request.method !== 'GET') return false;
    if (plain(entry.request.url, options) !== plain(request.url, options)) return false;
    return options && options.ignoreVary || vary(entry).every(function (name) {
      return name !== '*' && entry.request.headers.get(name) === request.headers.get(name);
    });
  }
  function answer(entry) {
    var made = new Response(entry.body && entry.body.slice(0), { status: entry.status, statusText: entry.statusText, headers: entry.headers });
    if (entry.url) Object.defineProperty(made, 'url', { value: entry.url, configurable: true, enumerable: true });
    if (entry.type) Object.defineProperty(made, 'type', { value: entry.type, configurable: true, enumerable: true });
    return made;
  }
  function select(cache, request, options) {
    if (request === undefined) return cache._.slice();
    request = ask(request);
    return cache._.filter(function (entry) { return fits(entry, request, options); });
  }
  function store(cache, request, response) {
    if (!(response instanceof Response)) throw new TypeError('A Response is needed');
    if (response.status === 206) throw new TypeError('Partial response (status code 206) is unsupported');
    if (vary(response).indexOf('*') >= 0) throw new TypeError('Vary header contains *');
    if (response.bodyUsed) throw new TypeError('Response body is already used');
    var empty = response.status === 204 || response.status === 205 || response.status === 304;
    return response.arrayBuffer().then(function (body) {
      return { request: request, status: response.status, statusText: response.statusText, headers: new Headers(response.headers), url: response.url, type: response.type, body: empty ? null : body };
    });
  }
  function keep(cache, entries) {
    entries.forEach(function (entry) {
      cache._ = cache._.filter(function (old) { return !fits(old, entry.request); });
      cache._.push(entry);
    });
  }
  class Cache {
    constructor(secret) {
      if (secret !== SECRET) throw new TypeError('Illegal constructor');
      Object.defineProperty(this, '_', { value: [], writable: true });
    }
    match(request, options) { var self = this; return promise(function () { var found = select(self, ask(request), options)[0]; return found && answer(found); }); }
    matchAll(request, options) { var self = this; return promise(function () { return select(self, request, options).map(answer); }); }
    keys(request, options) { var self = this; return promise(function () { return select(self, request, options).map(function (entry) { return entry.request; }); }); }
    add(request) { return this.addAll([request]); }
    addAll(requests) {
      var self = this;
      return promise(function () {
        return Promise.all(Array.from(requests).map(function (request) {
          request = ask(request, true);
          return w.fetch(request.clone()).then(function (response) {
            if (!response.ok) throw new TypeError('Request failed');
            return store(self, request, response);
          });
        })).then(function (entries) { keep(self, entries); });
      });
    }
    put(request, response) {
      var self = this;
      return promise(function () { return store(self, ask(request, true), response).then(function (entry) { keep(self, [entry]); }); });
    }
    delete(request, options) {
      var self = this;
      return promise(function () {
        var gone = select(self, ask(request), options);
        self._ = self._.filter(function (entry) { return gone.indexOf(entry) < 0; });
        return gone.length > 0;
      });
    }
  }
  class CacheStorage {
    constructor(secret) { if (secret !== SECRET) throw new TypeError('Illegal constructor'); }
    open(name) { return promise(function () { name = String(name); if (!all.has(name)) all.set(name, new Cache(SECRET)); return all.get(name); }); }
    has(name) { return promise(function () { return all.has(String(name)); }); }
    delete(name) { return promise(function () { return all.delete(String(name)); }); }
    keys() { return promise(function () { return Array.from(all.keys()); }); }
    match(request, options) {
      return promise(function () {
        request = ask(request);
        var found;
        all.forEach(function (cache, name) {
          if (!found && (!options || options.cacheName === undefined || options.cacheName === name)) found = select(cache, request, options)[0];
        });
        return found && answer(found);
      });
    }
  }
  [Cache, CacheStorage].forEach(function (type) {
    Object.defineProperty(type.prototype, Symbol.toStringTag, { value: type.name, configurable: true });
    define(type.name, type);
  });
  define('caches', new CacheStorage(SECRET));
})(globalThis);
