//! Exercise CommonJS with real files and a fresh runtime per case.
//! No package registry or external Node installation is needed.
#![cfg(feature = "host")]

use libnode::{NodeOptions, NodeRuntime};
use std::fs;

fn check(name: &str, files: &[(&str, &str)], source: &str, expected: &str) {
    let dir = std::env::temp_dir().join(format!("libnode-{}-{name}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    for (path, body) in files {
        let path = dir.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, body).unwrap();
    }
    let mut runtime = NodeRuntime::new(NodeOptions::default());
    let result = runtime.run_script(dir.join("main.js").to_str().unwrap(), source);
    fs::remove_dir_all(&dir).unwrap();
    if let Some(error) = runtime.engine().last_exception() {
        panic!("{}", error.get_property("stack").to_js_string());
    }
    assert_eq!(result.to_js_string(), expected);
}

#[test]
fn package_index_reexports_a_callable_and_empty_files_are_valid() {
    check(
        "package",
        &[
            ("node_modules/demo/package.json", r#"{"main":"."}"#),
            (
                "node_modules/demo/index.js",
                "module.exports = require('./lib/demo');",
            ),
            (
                "node_modules/demo/lib/demo.js",
                "module.exports = () => 42;",
            ),
            ("empty.js", ""),
        ],
        r#"const id = 'de' + 'mo';
           const path = require.resolve(id);
           const before = require.cache[path];
           const f = require(id);
           [path.endsWith('/demo/index.js'), typeof before, typeof f, f(),
            require.cache[path].loaded, typeof require('./empty')].join(':')"#,
        "true:undefined:function:42:true:object",
    );
}

#[test]
fn deferred_variable_require_uses_the_calling_modules_directory() {
    check(
        "nested",
        &[
            ("part.js", "exports.name = 'outer';"),
            ("sub/part.js", "exports.name = 'inner';"),
            (
                "sub/loader.js",
                "module.exports = id => require('./' + id);",
            ),
        ],
        r#"const load = require('./sub/loader');
           const a = load('part');
           let missing = false;
           try { load('absent'); } catch (e) { missing = e.message.includes('absent'); }
           [a.name, a === load('part'), missing].join(':')"#,
        "inner:true:true",
    );
}

#[test]
fn cycles_see_partial_exports_and_failed_modules_can_be_retried() {
    check(
        "cycles",
        &[
            ("a.js", "exports.value = 7; exports.b = require('./b');"),
            ("b.js", "module.exports = require('./a').value;"),
            (
                "retry.js",
                "if (!global.ready) throw Error('once'); module.exports = 9;",
            ),
        ],
        r#"try { require('./retry'); } catch (e) { global.ready = true; }
           require('./a').b + require('./retry')"#,
        "16",
    );
}

#[test]
fn node_builtins_used_by_web_frameworks() {
    check(
        "builtins",
        &[],
        r#"const dc = require('node:diagnostics_channel');
           const ch = dc.channel('test');
           let seen;
           function receive(value, key) { seen = key + value; }
           dc.subscribe('test', receive);
           ch.publish(5);
           ch.unsubscribe(receive);
           const f = require('util').deprecate(x => x + 1, 'old');
           [seen, ch.hasSubscribers, require('node:http').METHODS.includes('GET'),
            process.stderr.fd, f(4)].join(':')"#,
        "test5:false:true:2:5",
    );
}

#[test]
fn cached_exports_survive_source_removal_until_eviction() {
    check(
        "removed",
        &[("once.js", "module.exports = {};")],
        r#"const id = './once';
           const path = require.resolve(id);
           const one = require(id);
           require('fs').unlinkSync(path);
           const same = one === require(id);
           delete require.cache[path];
           let missing = false;
           try { require(id); } catch (e) { missing = e.message.includes('once'); }
           [same, missing].join(':')"#,
        "true:true",
    );
}

#[test]
fn imports_share_the_commonjs_instance() {
    check(
        "imports",
        &[("dep.js", "exports.answer = 42;")],
        r#"import { answer } from './dep.js';
           const dep = require('./dep.js');
           dep.answer = 43;
           const result = [answer];
           import('./dep.js').then(m => result.push(m.answer));
           result"#,
        "42,43",
    );
}

#[test]
fn package_entries_can_import_sibling_metadata() {
    let mut runtime = NodeRuntime::new(NodeOptions::default());
    let root = std::env::temp_dir().join(format!("node-packages-{}", std::process::id()));
    let modules = root.join("node_modules");
    fs::create_dir_all(modules.join("b")).unwrap();
    fs::write(modules.join("b/package.json"), r#"{"version":"2.1"}"#).unwrap();
    let value = runtime.run_script(
        modules.join("a/main.js").to_str().unwrap(),
        "import {version} from 'b/package.json'; version",
    );
    fs::remove_dir_all(&root).unwrap();
    assert_eq!(value.to_js_string(), "2.1");
}

#[test]
fn delayed_imports_use_the_calling_modules_directory() {
    check(
        "nested-import",
        &[
            ("part.js", "exports.name = 'outer';"),
            ("sub/part.js", "exports.name = 'inner';"),
            ("sub/loader.js", "module.exports = () => import('./part.js');"),
        ],
        r#"const result = [];
           const load = require('./sub/loader.js');
           load().then(m => result.push(m.name));
           import('./part.js').then(m => result.push(m.name));
           result"#,
        "inner,outer",
    );
}

#[test]
fn parent_imports_resolve_from_the_absolute_entry_directory() {
    let root = std::env::temp_dir().join(format!("node-parents-{}", std::process::id()));
    let sub = root.join("sub");
    let deep = sub.join("deep");
    fs::create_dir_all(&deep).unwrap();
    fs::write(root.join("part.js"), "exports.name = 'outer';").unwrap();
    fs::write(sub.join("part.js"), "exports.name = 'inner';").unwrap();
    fs::write(deep.join("part.js"), "exports.name = 'deep';").unwrap();
    fs::write(
        deep.join("loader.js"),
        "module.exports = () => import('../../part.js');",
    )
    .unwrap();

    let absolute = sub.join("main.js");
    for (cwd, script) in [
        (&sub, "main.js"),
        (&sub, absolute.to_str().unwrap()),
        (&root, "sub/main.js"),
        (&deep, "../main.js"),
    ] {
        let options = NodeOptions {
            cwd: cwd.to_str().unwrap().into(),
            ..NodeOptions::default()
        };
        let mut runtime = NodeRuntime::new(options);
        let value = runtime.run_script(
            script,
            r#"const id = '../part.js';
               const ref = require(id);
               const result = [ref.name, require('./part.js').name];
               import(id).then(m => result.push(m === ref));
               require('./deep/loader.js')().then(m => result.push(m === ref));
               result"#,
        );
        assert_eq!(value.to_js_string(), "outer,inner,true,true", "{script}");
    }
    let mut runtime = NodeRuntime::new(NodeOptions {
        cwd: deep.to_str().unwrap().into(),
        ..NodeOptions::default()
    });
    let result = runtime.run_script("main.js", "require.resolve('../../part.js')");
    assert_eq!(
        result.to_js_string(),
        root.join("part.js").to_str().unwrap()
    );
    fs::remove_dir_all(root).unwrap();
}
