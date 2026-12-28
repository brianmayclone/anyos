// Each module retains its own require, including calls made after it returns.
(function (lookup, cwd, registered) {
    const cache = Object.create(null);
    const paths = new Map();
    const compile = Function;
    const parse = JSON.parse;
    function makeRequire(dir) {
        function directory() {
            return dir || globalThis.__dirname || cwd;
        }
        function load(id) {
            // Different callers can resolve the same name to different files.
            // A remembered path is only valid while its module is cached.
            const from = directory();
            if (!paths.has(from)) paths.set(from, new Map());
            const local = paths.get(from);
            const known = local.get(id);
            if (known && cache[known]) return cache[known].exports;
            if (known) local.delete(id);
            const file = lookup(id, from, cwd);
            if (!file.filename) return file.builtin;
            const name = file.filename;
            local.set(id, name);
            if (cache[name]) return cache[name].exports;
            const mod = { id: name, filename: name, path: file.path, exports: {}, loaded: false };
            // Cycles see the partially initialized exports. Failed modules can be retried.
            cache[name] = mod;
            try {
                if (file.json) {
                    mod.exports = parse(file.source);
                } else {
                    const localRequire = makeRequire(file.path);
                    // libjs lowers import() to this identifier. Bind it lexically
                    // so delayed imports keep the caller's directory.
                    const run = compile('exports', 'require', 'module', '__filename', '__dirname',
                                        '__dynamic_import__', file.source);
                    run.call(mod.exports, mod.exports, localRequire, mod, name, file.path,
                             importer(localRequire));
                }
                mod.loaded = true;
                return mod.exports;
            } catch (error) {
                local.delete(id);
                delete cache[name];
                throw error;
            }
        }
        load.resolve = function (id) { return lookup(id, directory(), cwd).filename || id; };
        load.cache = cache;
        if (dir) load.main = entry.main;
        return load;
    }
    const entry = makeRequire();
    // Let libjs handle registered namespaces and ES module sources. A file
    // imported from the entry script shares its CommonJS instance with require.
    const staticImport = globalThis.__import__;
    const dynamicImport = globalThis.__dynamic_import__;
    globalThis.__import__ = function (id) {
        return registered(id) ? staticImport(id) : entry(id);
    };
    function importer(load) {
        return function (id) {
            if (registered(id)) return dynamicImport(id);
            return Promise.resolve().then(() => load(id));
        };
    }
    globalThis.__dynamic_import__ = importer(entry);
    return entry;
})
