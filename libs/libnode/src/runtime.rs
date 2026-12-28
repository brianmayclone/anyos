use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use libjs::value::JsValue;
use libjs::vm::native_fn;

use crate::modules;
use crate::options::{NativeModulePolicy, NodeOptions};
use crate::resolver;

pub struct NodeRuntime {
    engine: libjs::JsEngine,
    options: NodeOptions,
    event_loop: libuv::EventLoop,
    policy: NativeModulePolicy,
}

impl NodeRuntime {
    pub fn new(options: NodeOptions) -> Self {
        let mut runtime = Self {
            engine: libjs::JsEngine::new(),
            event_loop: libuv::EventLoop::new(),
            policy: NativeModulePolicy::from_options(&options),
            options,
        };
        runtime.install_builtins();
        runtime
    }

    pub fn engine(&mut self) -> &mut libjs::JsEngine {
        &mut self.engine
    }

    pub fn eval(&mut self, source: &str) -> JsValue {
        self.engine.eval(source)
    }

    pub fn run_script(&mut self, path: &str, source: &str) -> JsValue {
        if self.options.argv.is_empty() {
            self.options.argv = vec![String::from("node"), String::from(path)];
        }
        let source = prepare_entry_source(path, source);
        self.install_process_object();
        let dirname = resolver::dirname(path);
        self.install_commonjs_globals(path, &dirname);
        self.install_import_meta(path);
        self.engine.eval_named(&source, Some(path))
    }

    pub fn run_file(&mut self, path: &str) -> Result<JsValue, &'static str> {
        let source = anyos_std::fs::read_to_string(path).map_err(|_| "Could not read script")?;
        Ok(self.run_entry_file(path, &source))
    }

    pub fn run_entry_file(&mut self, path: &str, source: &str) -> JsValue {
        if self.options.argv.is_empty() {
            self.options.argv = vec![String::from("node"), String::from(path)];
        }
        let source = prepare_entry_source(path, source);
        self.install_process_object();
        let dirname = resolver::dirname(path);
        self.install_commonjs_globals(path, &dirname);
        self.install_import_meta(path);
        self.engine.run_named(&source, Some(path))
    }

    pub fn set_policy(&mut self, policy: NativeModulePolicy) {
        self.policy = policy;
        self.install_native_modules();
    }

    pub fn uv_loop(&mut self) -> &mut libuv::UvLoop {
        self.event_loop.uv_loop_mut()
    }

    pub fn event_loop(&mut self) -> &mut libuv::EventLoop {
        &mut self.event_loop
    }

    pub fn run_event_loop_once(&mut self) -> usize {
        self.engine.vm().drain_microtasks();
        let handled_io = modules::net::poll_servers(self.engine.vm())
            + modules::http::poll_servers(self.engine.vm());
        if handled_io > 0 {
            return handled_io;
        }
        let Some(wait_ms) = self.next_js_timer_delay_ms() else {
            return 0;
        };
        self.event_loop.schedule_timer(wait_ms as u64, 0);
        let fired_uv = self.event_loop.run(libuv::UvRunMode::Once);
        if fired_uv.is_empty() && wait_ms > 0 {
            return 0;
        }
        self.engine.vm().tick(wait_ms.max(1))
    }

    pub fn run_event_loop(&mut self) -> usize {
        let mut fired = 0usize;
        let mut rounds = 0u32;
        loop {
            self.engine.vm().drain_microtasks();
            if !self.has_pending_js_tasks() || rounds >= 10_000 {
                break;
            }
            fired += self.run_event_loop_once();
            rounds += 1;
        }
        self.engine.vm().drain_microtasks();
        fired
    }

    fn install_builtins(&mut self) {
        self.install_global_alias();
        self.install_process_object();
        self.install_require();
        self.install_native_modules();
    }

    fn install_global_alias(&mut self) {
        let global = JsValue::Object(self.engine.vm().globals.clone());
        self.engine.set_global("global", global.clone());
        self.engine.set_global("globalThis", global);
    }

    fn install_process_object(&mut self) {
        self.engine
            .register_module_object("node:process", modules::process_module(&self.options));
        let process = self.module("node:process");
        self.engine.set_global("process", process);
    }

    fn install_require(&mut self) {
        modules::commonjs::install(&mut self.engine, &self.options.cwd);
    }

    fn install_native_modules(&mut self) {
        let fs = modules::fs_module();
        self.engine.register_module_object("fs", fs.clone());
        self.engine.register_module_object("node:fs", fs);
        let fs_promises = modules::fs_promises_module();
        self.engine
            .register_module_object("fs/promises", fs_promises.clone());
        self.engine
            .register_module_object("node:fs/promises", fs_promises);
        let path = modules::path_module();
        self.engine.register_module_object("path", path.clone());
        self.engine.register_module_object("node:path", path);
        let path_posix = modules::path_posix_module();
        self.engine
            .register_module_object("path/posix", path_posix.clone());
        self.engine
            .register_module_object("node:path/posix", path_posix);
        let path_win32 = modules::path_win32_module();
        self.engine
            .register_module_object("path/win32", path_win32.clone());
        self.engine
            .register_module_object("node:path/win32", path_win32);
        let url = modules::url_module();
        self.engine.register_module_object("url", url.clone());
        self.engine.register_module_object("node:url", url);
        let web = modules::web_globals_module();
        self.engine.register_module_object("node:web", web.clone());
        self.engine.register_module_object("web", web);
        modules::web::install_globals(&mut self.engine);
        let querystring = modules::querystring_module();
        self.engine
            .register_module_object("querystring", querystring.clone());
        self.engine
            .register_module_object("node:querystring", querystring);
        let os = modules::os_module();
        self.engine.register_module_object("os", os.clone());
        self.engine.register_module_object("node:os", os);
        let constants = modules::constants_module();
        self.engine
            .register_module_object("constants", constants.clone());
        self.engine
            .register_module_object("node:constants", constants);
        let assert = modules::assert_module();
        self.engine.register_module_object("assert", assert.clone());
        self.engine.register_module_object("node:assert", assert);
        let assert_strict = modules::assert_strict_module();
        self.engine
            .register_module_object("node:assert/strict", assert_strict.clone());
        self.engine
            .register_module_object("assert/strict", assert_strict);
        let buffer = modules::buffer_module();
        self.engine.register_module_object("buffer", buffer.clone());
        self.engine.register_module_object("node:buffer", buffer);
        self.engine
            .set_global("Buffer", modules::buffer::buffer_global());
        let child_process = modules::child_process_module();
        self.engine
            .register_module_object("child_process", child_process.clone());
        self.engine
            .register_module_object("node:child_process", child_process);
        let crypto = modules::crypto_module();
        self.engine.register_module_object("crypto", crypto.clone());
        self.engine.register_module_object("node:crypto", crypto);
        let dns = modules::dns_module();
        self.engine.register_module_object("dns", dns.clone());
        self.engine.register_module_object("node:dns", dns);
        let dns_promises = modules::dns_promises_module();
        self.engine
            .register_module_object("dns/promises", dns_promises.clone());
        self.engine
            .register_module_object("node:dns/promises", dns_promises);
        let events = modules::events_module();
        self.engine.register_module_object("events", events.clone());
        self.engine.register_module_object("node:events", events);
        let diagnostics = self.engine.eval(include_str!("modules/diagnostics_channel.js"));
        self.engine.register_module_object("diagnostics_channel", diagnostics.clone());
        self.engine.register_module_object("node:diagnostics_channel", diagnostics);
        let util = modules::util_module();
        let deprecate = self.engine.eval(r#"(function (fn, message) {
            let warned = false;
            return function (...args) {
                if (!warned) {
                    warned = true;
                    console.warn('DeprecationWarning: ' + message);
                }
                return fn.apply(this, args);
            };
        })"#);
        util.set_property(String::from("deprecate"), deprecate);
        self.engine.register_module_object("util", util.clone());
        self.engine.register_module_object("node:util", util);
        let util_types = modules::util_types_module();
        self.engine
            .register_module_object("util/types", util_types.clone());
        self.engine
            .register_module_object("node:util/types", util_types);
        let stream = modules::stream_module();
        self.engine.register_module_object("stream", stream.clone());
        self.engine.register_module_object("node:stream", stream);
        let stream_promises = modules::stream_promises_module();
        self.engine
            .register_module_object("stream/promises", stream_promises.clone());
        self.engine
            .register_module_object("node:stream/promises", stream_promises);
        let stream_consumers = modules::stream_consumers_module();
        self.engine
            .register_module_object("stream/consumers", stream_consumers.clone());
        self.engine
            .register_module_object("node:stream/consumers", stream_consumers);
        let stream_web = modules::stream_web_module();
        self.engine
            .register_module_object("stream/web", stream_web.clone());
        self.engine
            .register_module_object("node:stream/web", stream_web);
        let zlib = modules::zlib_module();
        self.engine.register_module_object("zlib", zlib.clone());
        self.engine.register_module_object("node:zlib", zlib);
        let timers = modules::timers_module();
        self.engine.register_module_object("timers", timers.clone());
        self.engine.register_module_object("node:timers", timers);
        let timers_promises = modules::timers_promises_module();
        self.engine
            .register_module_object("timers/promises", timers_promises.clone());
        self.engine
            .register_module_object("node:timers/promises", timers_promises);
        let timers = self.module("node:timers");
        self.engine
            .set_global("setImmediate", timers.get_property("setImmediate"));
        self.engine
            .set_global("clearImmediate", timers.get_property("clearImmediate"));
        let tty = modules::tty_module();
        self.engine.register_module_object("tty", tty.clone());
        self.engine.register_module_object("node:tty", tty);
        let string_decoder = modules::string_decoder_module();
        self.engine
            .register_module_object("string_decoder", string_decoder.clone());
        self.engine
            .register_module_object("node:string_decoder", string_decoder);
        let net = modules::net_module();
        self.engine.register_module_object("net", net.clone());
        self.engine.register_module_object("node:net", net);
        let tls = modules::tls_module();
        self.engine.register_module_object("tls", tls.clone());
        self.engine.register_module_object("node:tls", tls);
        let node_module = modules::node_module_module();
        self.engine
            .register_module_object("module", node_module.clone());
        self.engine
            .register_module_object("node:module", node_module);
        let http = modules::http_module();
        self.engine.register_module_object("http", http.clone());
        self.engine
            .register_module_object("node:http", http.clone());
        self.engine.register_module_object("https", http.clone());
        self.engine.register_module_object("node:https", http);
        crate::native_builtins::install(&mut self.engine, &self.policy);
        self.engine
            .register_module_object("node:uv", modules::uv_module(self.event_loop.uv_loop()));
        self.install_node_error_extensions();
    }

    fn install_node_error_extensions(&mut self) {
        let error = self.engine.get_global("Error");
        error.set_property(
            String::from("captureStackTrace"),
            native_fn("captureStackTrace", error_capture_stack_trace),
        );
        error.set_property(String::from("stackTraceLimit"), JsValue::Number(10.0));
    }

    fn install_commonjs_globals(&mut self, filename: &str, dirname: &str) -> JsValue {
        let module = modules::commonjs_module(filename, dirname);
        self.install_commonjs_globals_from_module(filename, dirname, module.clone());
        let require = self.engine.get_global("require");
        require.set_property(String::from("main"), module.clone());
        module
    }

    fn install_commonjs_globals_from_module(
        &mut self,
        filename: &str,
        dirname: &str,
        module: JsValue,
    ) {
        let exports = module.get_property("exports");
        self.engine.set_global("module", module);
        self.engine.set_global("exports", exports);
        self.engine
            .set_global("__filename", JsValue::String(String::from(filename).into()));
        self.engine
            .set_global("__dirname", JsValue::String(String::from(dirname).into()));
    }

    fn install_import_meta(&mut self, filename: &str) {
        let import = JsValue::new_object();
        let meta = JsValue::new_object();
        meta.set_property(
            String::from("url"),
            JsValue::String(file_url_from_path(filename).into()),
        );
        import.set_property(String::from("meta"), meta);
        self.engine.set_global("import", import);
    }

    fn module(&mut self, name: &str) -> JsValue {
        self.engine
            .vm()
            .module_registry
            .get(name)
            .cloned()
            .unwrap_or(JsValue::Undefined)
    }

    fn has_pending_js_tasks(&mut self) -> bool {
        let vm = self.engine.vm();
        vm.event_loop.has_microtasks()
            || vm.event_loop.has_pending_timers()
            || modules::net::has_active_servers(vm)
            || modules::http::has_active_servers(vm)
    }

    fn next_js_timer_delay_ms(&mut self) -> Option<u32> {
        let timers = &self.engine.vm().event_loop.timers;
        timers
            .iter()
            .filter(|timer| !timer.cleared)
            .map(|timer| timer.delay_ms.saturating_sub(timer.elapsed_ms))
            .min()
            .or(Some(0))
    }
}

fn js_string_literal(source: &str) -> String {
    let mut out = String::from("\"");
    for ch in source.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            ch if ch.is_control() => out.push(' '),
            ch => out.push(ch),
        }
    }
    out.push('"');
    out
}

fn file_url_from_path(path: &str) -> String {
    let normalized = resolver::normalize_path(path);
    if normalized.starts_with('/') {
        alloc::format!("file://{}", normalized)
    } else {
        alloc::format!("file:///{}", normalized)
    }
}

fn prepare_entry_source(path: &str, source: &str) -> String {
    let source = strip_hashbang(source);
    let import_meta = alloc::format!(
        "({{ url: {} }})",
        js_string_literal(&file_url_from_path(path))
    );
    source.replace("import.meta", &import_meta)
}

pub(crate) fn strip_hashbang(source: &str) -> String {
    if !source.starts_with("#!") {
        return String::from(source);
    }
    match source.find('\n') {
        Some(idx) => {
            let mut out = String::from("//");
            out.push_str(&source[2..idx]);
            out.push_str(&source[idx..]);
            out
        }
        None => String::from("//"),
    }
}

fn error_capture_stack_trace(_vm: &mut libjs::vm::Vm, args: &[JsValue]) -> JsValue {
    let Some(target) = args.first() else {
        return JsValue::Undefined;
    };
    let mut frames = Vec::new();
    for _ in 0..12 {
        frames.push(call_site_object());
    }
    target.set_property(String::from("stack"), JsValue::new_array(frames));
    JsValue::Undefined
}

fn call_site_object() -> JsValue {
    let site = JsValue::new_object();
    site.set_property(
        String::from("getFileName"),
        native_fn("getFileName", call_site_file_name),
    );
    site.set_property(
        String::from("getLineNumber"),
        native_fn("getLineNumber", call_site_line_number),
    );
    site.set_property(
        String::from("getColumnNumber"),
        native_fn("getColumnNumber", call_site_column_number),
    );
    site.set_property(
        String::from("getFunctionName"),
        native_fn("getFunctionName", call_site_function_name),
    );
    site.set_property(
        String::from("isEval"),
        native_fn("isEval", call_site_is_eval),
    );
    site.set_property(
        String::from("getEvalOrigin"),
        native_fn("getEvalOrigin", call_site_eval_origin),
    );
    site.set_property(
        String::from("toString"),
        native_fn("toString", call_site_to_string),
    );
    site
}

fn call_site_file_name(_vm: &mut libjs::vm::Vm, _args: &[JsValue]) -> JsValue {
    JsValue::String(String::from("<anonymous>").into())
}

fn call_site_line_number(_vm: &mut libjs::vm::Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Number(1.0)
}

fn call_site_column_number(_vm: &mut libjs::vm::Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Number(1.0)
}

fn call_site_function_name(_vm: &mut libjs::vm::Vm, _args: &[JsValue]) -> JsValue {
    JsValue::String(String::new().into())
}

fn call_site_is_eval(_vm: &mut libjs::vm::Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Bool(false)
}

fn call_site_eval_origin(_vm: &mut libjs::vm::Vm, _args: &[JsValue]) -> JsValue {
    JsValue::String(String::new().into())
}

fn call_site_to_string(_vm: &mut libjs::vm::Vm, _args: &[JsValue]) -> JsValue {
    JsValue::String(String::from("<anonymous>:1:1").into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::format;

    #[test]
    fn process_global_is_installed() {
        let mut runtime = NodeRuntime::new(NodeOptions::default());
        let value = runtime.eval("process.platform");
        let expected = if cfg!(all(feature = "host", target_os = "linux")) {
            "linux"
        } else if cfg!(all(feature = "host", target_os = "macos")) {
            "darwin"
        } else if cfg!(all(feature = "host", target_os = "windows")) {
            "win32"
        } else {
            "anyos"
        };
        assert_eq!(value.to_js_string(), expected);
    }

    #[test]
    fn require_resolves_builtin_modules() {
        let mut runtime = NodeRuntime::new(NodeOptions::default());
        let value = runtime.eval("require('node:process').versions.node");
        assert_eq!(value.to_js_string(), crate::VERSION);
    }

    #[test]
    fn require_reports_missing_modules() {
        let mut runtime = NodeRuntime::new(NodeOptions::default());
        runtime.eval("require('missing-package')");
        assert!(runtime.engine().last_exception().is_some());
    }

    #[test]
    fn commonjs_globals_are_installed_for_scripts() {
        let mut runtime = NodeRuntime::new(NodeOptions::default());
        let value = runtime.run_script("/tmp/app/main.js", "__dirname + ':' + __filename");
        assert_eq!(value.to_js_string(), "/tmp/app:/tmp/app/main.js");
    }

    #[test]
    fn require_loads_relative_commonjs_file() {
        let dir = format!("/tmp/libnode-test-{}", libuv::UvLoop::new().now_ms);
        let _ = anyos_std::fs::mkdir(&dir);
        let dep = format!("{}/dep.js", dir);
        let main = format!("{}/main.js", dir);
        anyos_std::fs::write_bytes(&dep, b"module.exports.answer = 42;").unwrap();

        let mut runtime = NodeRuntime::new(NodeOptions::default());
        let value = runtime.run_script(&main, "require('./dep').answer");
        assert_eq!(value.to_js_string(), "42");

        let _ = anyos_std::fs::unlink(&dep);
        let _ = anyos_std::fs::unlink(&dir);
    }

    #[test]
    fn require_loads_json_file_as_exports() {
        let dir = format!("/tmp/libnode-json-test-{}", libuv::UvLoop::new().now_ms);
        let _ = anyos_std::fs::mkdir(&dir);
        let dep = format!("{}/data.json", dir);
        let main = format!("{}/main.js", dir);
        anyos_std::fs::write_bytes(&dep, br#"{"name":"anyOS","answer":42}"#).unwrap();

        let mut runtime = NodeRuntime::new(NodeOptions::default());
        let value = runtime.run_script(&main, "require('./data.json').name");
        assert_eq!(value.to_js_string(), "anyOS");

        let _ = anyos_std::fs::unlink(&dep);
        let _ = anyos_std::fs::unlink(&dir);
    }

    #[test]
    fn require_resolve_and_cache_are_exposed() {
        let dir = format!("/tmp/libnode-resolve-test-{}", libuv::UvLoop::new().now_ms);
        let _ = anyos_std::fs::mkdir(&dir);
        let dep = format!("{}/dep.js", dir);
        let main = format!("{}/main.js", dir);
        anyos_std::fs::write_bytes(&dep, b"module.exports.answer = 42;").unwrap();

        let mut runtime = NodeRuntime::new(NodeOptions::default());
        let resolved = runtime.run_script(&main, "require.resolve('./dep')");
        let filename = resolved.to_js_string();
        assert!(filename.ends_with("/dep.js"));
        let cached = runtime.eval(
            "const path = require.resolve('./dep'); const before = require.cache[path]; \
             require('./dep'); typeof before + ':' + require.cache[path].loaded",
        );
        assert_eq!(cached.to_js_string(), "undefined:true");

        let _ = anyos_std::fs::unlink(&dep);
        let _ = anyos_std::fs::unlink(&dir);
    }

    #[test]
    fn node_event_loop_runs_timeout_callbacks() {
        let mut runtime = NodeRuntime::new(NodeOptions::default());
        runtime.eval("let done = 0; setTimeout(function(){ done = 7; }, 1);");
        assert_eq!(runtime.run_event_loop(), 1);
        let value = runtime.eval("done");
        assert_eq!(value.to_js_string(), "7");
    }

    #[test]
    fn buffer_module_exposes_global_buffer() {
        let mut runtime = NodeRuntime::new(NodeOptions::default());
        let value = runtime.eval("Buffer.from('abc').toString()");
        assert_eq!(value.to_js_string(), "abc");

        let value = runtime.eval("require('node:buffer').Buffer.isBuffer(Buffer.alloc(2))");
        assert_eq!(value.to_js_string(), "true");
    }

    #[test]
    fn events_module_dispatches_listeners() {
        let mut runtime = NodeRuntime::new(NodeOptions::default());
        let value = runtime.eval(
            "let E = require('events').EventEmitter; \
             let e = new E(); let total = 0; \
             e.on('add', function(v){ total = total + v; }); \
             e.once('add', function(v){ total = total + (v * 10); }); \
             e.emit('add', 2); e.emit('add', 3); total",
        );
        assert_eq!(value.to_js_string(), "25");
    }

    #[test]
    fn timers_module_forwards_to_runtime_timers() {
        let mut runtime = NodeRuntime::new(NodeOptions::default());
        runtime.eval(
            "let timers = require('node:timers'); \
             let done = 0; timers.setTimeout(function(){ done = 9; }, 1);",
        );
        assert_eq!(runtime.run_event_loop(), 1);
        let value = runtime.eval("done");
        assert_eq!(value.to_js_string(), "9");
    }

    #[test]
    fn os_path_and_assert_basics_are_available() {
        let mut runtime = NodeRuntime::new(NodeOptions::default());
        let value = runtime.eval(
            "let os = require('node:os'); \
             let path = require('node:path'); \
             let assert = require('node:assert/strict'); \
             assert.strictEqual(os.platform(), 'anyos'); \
             path.relative('/a/b', '/a/c/d') + ':' + path.parse('/a/b.txt').name",
        );
        assert_eq!(value.to_js_string(), "../c/d:b");
    }
}
