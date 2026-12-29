(function (w) {
  'use strict';
  // Loads the parts of a module graph that are missing when import() runs.
  var tools = w.__moduleTools, fetchText = tools.fetch, register = tools.register, evaluate = tools.evaluate, done = tools.done;
  delete w.__moduleTools;
  var loading = new Map();
  function load(url) {
    var job = loading.get(url);
    if (!job) {
      job = (async function () {
        var known = register(url);
        if (known) return known;
        var response = await fetchText(url, { credentials: 'same-origin' });
        if (!response.ok) throw new TypeError('Failed to fetch dynamically imported module: ' + url);
        var type = (response.headers.get('content-type') || '').split(';')[0].trim();
        if (!/^(text|application)\/(x-)?(java|ecma)script$/i.test(type)) throw new TypeError('Expected a JavaScript module but the server responded with a MIME type of "' + type + '": ' + url);
        return register(url, await response.text(), response.url);
      })();
      loading.set(url, job);
      job.then(function () { loading.delete(url); }, function () { loading.delete(url); });
    }
    return job;
  }
  async function graph(url) {
    var seen = new Set([url]), wave = [url];
    while (wave.length) {
      var lists = await Promise.all(wave.map(load));
      wave = [];
      lists.forEach(function (list) { list.forEach(function (next) { if (!seen.has(next)) { seen.add(next); wave.push(next); } }); });
    }
  }
  Object.defineProperty(w, '__loadModule', { value: async function (url) {
    await graph(url);
    return evaluate(url);
  } });
  // For <script type="module">: errors while it runs are reported, but the
  // script still counts as loaded.
  Object.defineProperty(w, '__runModule', { value: async function (url, script, inline, parser) {
    try {
      if (url === null) throw new TypeError('The script has no usable address');
      await graph(url);
    } catch (error) {
      console.error(error);
      if (parser) return done(script, 'error');
      return setTimeout(function () { done(script, 'error'); }, 0);
    }
    try { await evaluate(url); } catch (error) { w.reportError(error); }
    if (!inline) done(script, 'load');
  } });
})(globalThis);
