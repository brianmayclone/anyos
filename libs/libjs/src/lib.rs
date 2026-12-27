//! libjs — JavaScript engine for anyOS.
//!
//! A complete ECMAScript-compatible JavaScript engine with:
//! - Lexer/tokenizer
//! - Recursive descent parser (full ES2020+ syntax)
//! - AST (Abstract Syntax Tree) representation
//! - Bytecode compiler (AST → opcodes)
//! - Stack-based virtual machine with prototype chains
//! - Built-in objects: Object, Array, String, Number, Math, JSON, console
//! - Async/await and Promise support
//!
//! # Usage
//! ```rust
//! use libjs::JsEngine;
//!
//! let mut engine = JsEngine::new();
//! let result = engine.eval("1 + 2");
//! assert_eq!(result.to_number(), 3.0);
//!
//! engine.eval("var x = 'hello'; console.log(x + ' world');");
//! for msg in engine.console_output() {
//!     // prints: "hello world"
//! }
//! ```

#![cfg_attr(not(feature = "host"), no_std)]

extern crate alloc;

/// One-based source line and zero-based call depth. Invoked synchronously
/// on the interpreter thread, never via JavaScript-visible bindings.
pub type StatementHook = alloc::boxed::Box<dyn FnMut(u32, usize) + Send>;

/// Whether a diagnostic environment variable is set. Calls check several of
/// them, so the environment is searched only once per site.
#[cfg(feature = "host")]
#[macro_export]
macro_rules! debug_flag {
    ($name:literal) => {{
        static SET: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
        *SET.get_or_init(|| std::env::var_os($name).is_some())
    }};
}

pub mod ast;
pub mod bytecode;
pub mod collection;
pub mod compiler;
pub mod lexer;
#[cfg(target_arch = "x86_64")]
mod native;
pub(crate) mod name;
pub mod parser;
pub mod library;
pub mod prepared;
pub mod regexp;
pub mod table;
pub mod text;
pub mod token;
pub mod units;
pub mod value;
pub mod vm;

use alloc::string::String;
use alloc::vec::Vec;

pub use bytecode::Chunk;
pub use value::JsValue;
pub use vm::Vm;

/// High-level JavaScript engine interface.
pub struct JsEngine {
    vm: Vm,
}

impl JsEngine {
    /// Create a new JavaScript engine instance.
    pub fn new() -> Self {
        JsEngine { vm: Vm::new() }
    }

    /// Evaluate JavaScript source code and return the result.
    pub fn eval(&mut self, source: &str) -> JsValue {
        self.eval_named(source, None)
    }

    /// Evaluate JavaScript source code with a source name used in stack traces.
    pub fn eval_named(&mut self, source: &str, name: Option<&str>) -> JsValue {
        self.execute_source(source, name, true)
    }

    /// Evaluate a script of a page. Its code may come from the library.
    pub fn eval_shared(&mut self, source: &str) -> JsValue {
        if self.vm.library.is_none() || self.vm.debug_hook.is_some() {
            return self.eval(source);
        }
        match self.vm.shared_code(source, library::Kind::Value) {
            Ok(chunk) => self.vm.execute_shared(chunk),
            Err(message) => {
                self.vm.last_exception = Some(self.vm.make_syntax_error(&message));
                JsValue::Undefined
            }
        }
    }

    /// Execute JavaScript as a classic script with a source name used in stack traces.
    ///
    /// Unlike `eval_named`, this uses normal script compilation instead of eval
    /// completion semantics. Entrypoints and CommonJS modules should use this path.
    pub fn run_named(&mut self, source: &str, name: Option<&str>) -> JsValue {
        self.execute_source(source, name, false)
    }

    /// Evaluate with statement callbacks confined to this compilation.
    pub fn eval_debug(&mut self, source: &str, script: u32, hook: StatementHook) -> JsValue {
        let previous = self.vm.debug_hook.replace((script, hook));
        let result = self.execute_source(source, None, true);
        self.vm.debug_hook = previous;
        result
    }

    fn execute_source(&mut self, source: &str, name: Option<&str>, is_eval: bool) -> JsValue {
        if name.is_none() && self.vm.debug_hook.is_none() && prepared::is_kept(source) {
            return match prepared::Prepared::with_result(source, is_eval).into_chunk() {
                Ok(chunk) => self.vm.execute(chunk),
                Err(message) => {
                    self.vm.last_exception = Some(self.vm.make_syntax_error(&message));
                    JsValue::Undefined
                }
            };
        }
        // Tokenize
        let mut parser = parser::Parser::from_source(source);
        #[cfg(feature = "host")]
        if std::env::var_os("LIBJS_DEBUG_PARSE").is_some() {
            if let Some(last) = parser.tokens().last() {
                std::eprintln!(
                    "[libjs-parse] tokens={} last_span={}..{} line={}",
                    parser.tokens().len(),
                    last.span.start,
                    last.span.end,
                    last.span.line
                );
            }
        }

        // Parse
        parser.debug_script = self.vm.debug_hook.as_ref().map(|(id, _)| *id);
        let program = parser.parse_program();
        #[cfg(feature = "host")]
        if std::env::var_os("LIBJS_DEBUG_PARSE").is_some() {
            std::eprintln!(
                "[libjs-parse] source_bytes={} stmts={} remaining_tokens={} errors={}",
                source.len(),
                program.body.len(),
                parser.remaining_tokens(),
                parser.errors.len()
            );
            if let Some(err) = parser.errors.first() {
                std::eprintln!("[libjs-parse] first_error={}", err);
            }
            if std::env::var_os("LIBJS_DEBUG_AST").is_some() {
                for (idx, stmt) in program.body.iter().take(8).enumerate() {
                    let detail = match stmt {
                        ast::Stmt::Expr(expr) => ast::expr_summary(expr, 0),
                        other => ast::stmt_variant_name(other).into(),
                    };
                    std::eprintln!("[libjs-ast] stmt#{} {}", idx, detail);
                }
            }
        }

        // If there were parse errors, store a SyntaxError as last_exception
        if !parser.errors.is_empty() {
            let err = self.vm.make_syntax_error(&parser.errors[0]);
            self.vm.last_exception = Some(err);
            return JsValue::Undefined;
        }

        // Compile
        let mut compiler = compiler::Compiler::new();
        let mut chunk = if is_eval {
            compiler.compile_eval(&program)
        } else {
            compiler.compile(&program)
        };
        if let Some(name) = name {
            chunk.name = Some(alloc::string::String::from(name).into());
        }
        #[cfg(feature = "host")]
        if std::env::var_os("LIBJS_DEBUG_PARSE").is_some() {
            std::eprintln!(
                "[libjs-parse] chunk_ops={} constants={}",
                chunk.code.len(),
                chunk.constants.len()
            );
            debug_chunk_functions(&chunk, 0, 6);
            if std::env::var_os("LIBJS_DEBUG_BYTECODE").is_some() {
                debug_chunk_ops(&chunk, "top", 96);
            }
        }

        // Execute
        self.vm.execute(chunk)
    }

    /// Set a global variable in the engine.
    pub fn set_global(&mut self, name: &str, value: JsValue) {
        self.vm.set_global(name, value);
    }

    /// Get a global variable from the engine.
    pub fn get_global(&mut self, name: &str) -> JsValue {
        self.vm.get_global(name)
    }

    /// Register a native function as a global.
    pub fn register_native(&mut self, name: &str, func: fn(&mut Vm, &[JsValue]) -> JsValue) {
        self.vm.register_native(name, func);
    }

    /// Get console output messages.
    pub fn console_output(&self) -> &[String] {
        &self.vm.console_output
    }

    /// Clear console output.
    pub fn clear_console(&mut self) {
        self.vm.console_output.clear();
    }

    /// Set a maximum execution step count.
    ///
    /// The default VM limit is unbounded; hosts can opt into a finite limit for
    /// diagnostics or controlled test execution.
    pub fn set_step_limit(&mut self, limit: u64) {
        self.vm.set_step_limit(limit);
    }

    /// Access the underlying VM directly.
    pub fn vm(&mut self) -> &mut Vm {
        &mut self.vm
    }

    /// Returns the last unhandled exception, if any (set during the most recent eval()).
    pub fn last_exception(&self) -> Option<&JsValue> {
        self.vm.last_exception.as_ref()
    }

    /// Clear the last unhandled exception.
    pub fn clear_last_exception(&mut self) {
        self.vm.last_exception = None;
    }

    /// Whether the ECMAScript microtask queue still has Promise jobs to run.
    pub fn has_pending_microtasks(&self) -> bool {
        self.vm.event_loop.has_microtasks()
    }

    /// Compile JavaScript source without executing it.
    pub fn compile(&self, source: &str) -> Chunk {
        let mut parser = parser::Parser::from_source(source);
        let program = parser.parse_program();
        let mut compiler = compiler::Compiler::new();
        compiler.compile(&program)
    }

    /// Register a module by its source code.
    ///
    /// When JS code executes `import { x } from 'specifier'`, the engine
    /// will compile and execute this source, cache the resulting exports,
    /// and return the namespace object.
    pub fn register_module_source(&mut self, specifier: &str, source: &str) {
        // Aliases of the same module share one interned allocation so the
        // VM's alias scans can compare by Rc pointer.
        let interned = self
            .vm
            .module_sources
            .values()
            .find(|existing| existing.as_str() == source)
            .cloned()
            .unwrap_or_else(|| alloc::rc::Rc::new(String::from(source)));
        self.vm
            .module_sources
            .insert(String::from(specifier), interned);
    }

    /// Register a pre-built module namespace object.
    ///
    /// Useful for native/host modules (e.g. `fs`, `path`, `http`).
    pub fn register_module_object(&mut self, specifier: &str, namespace: JsValue) {
        self.vm
            .module_registry
            .insert(String::from(specifier), namespace);
    }
}

#[cfg(feature = "host")]
fn debug_chunk_functions(chunk: &bytecode::Chunk, depth: usize, remaining: usize) {
    if remaining == 0 {
        return;
    }
    for (idx, constant) in chunk.constants.iter().enumerate() {
        if let bytecode::Constant::Function(func) = constant {
            let indent = "  ".repeat(depth);
            std::eprintln!(
                "[libjs-parse] {}fn_const#{} name={} ops={} constants={} locals={} params={} strict={} generator={} async={} upvalues={:?} local_names={:?}",
                indent,
                idx,
                func.name.as_ref().map_or("<anon>", |n| n.as_str()),
                func.code.len(),
                func.constants.len(),
                func.local_names.len(),
                func.param_count,
                func.strict,
                func.is_generator,
                func.is_async,
                func.upvalue_names,
                func.local_names
            );
            if std::env::var_os("LIBJS_DEBUG_BYTECODE").is_some() && func.code.len() > 1000 {
                let mut label = String::from("fn:");
                label.push_str(func.name.as_ref().map_or("<anon>", |n| n.as_str()));
                debug_chunk_ops(func, &label, 96);
            }
            debug_chunk_functions(func, depth + 1, remaining - 1);
        }
    }
}

#[cfg(feature = "host")]
fn debug_chunk_ops(chunk: &bytecode::Chunk, label: &str, limit: usize) {
    for (idx, op) in chunk.code.iter().take(limit).enumerate() {
        std::eprintln!("[libjs-bytecode] {} {:04}: {:?}", label, idx, op);
    }
}

#[cfg(test)]
mod tests {
    use super::{JsEngine, JsValue};
    use alloc::string::String;

    #[test]
    fn data_views_hold_big_integers_and_half_floats() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            const v = new DataView(new ArrayBuffer(9)), out = [];
            v.setBigInt64(1, -2n); out.push(v.getBigInt64(1), v.getBigUint64(1), v.getUint8(8));
            v.setBigUint64(0, (1n << 64n) + 258n, true); out.push(v.getBigUint64(0, true), v.getUint8(0));
            for (const n of [1, -2.5, 65504, 65520, 5.960464477539063e-8, 0.1, NaN, 1.00048828125, 2047.9999, -0]) {
                v.setFloat16(0, n); out.push(Object.is(v.getFloat16(0), -0) ? '-0' : v.getFloat16(0));
            }
            let n = 5n; n |= ~0n << 3n; out.push(n, ~0n, ~-1n, ~5n, ~5);
            for (const f of [() => v.setBigInt64(0, 1), () => v.getBigInt64(2), () => v.getFloat16(8)])
                try { f(); out.push('ok') } catch (e) { out.push(e.name) }
            out.join(' ')
        "#);
        assert_eq!(value.to_js_string(), "-2 18446744073709551614 254 258 2 \
            1 -2.5 65504 Infinity 5.960464477539063e-8 0.0999755859375 NaN 1 2048 -0 \
            -3 -1 0 -6 -6 TypeError RangeError RangeError");
    }

    #[test]
    fn data_view_inheritance_preserves_shared_bytes_and_offsets() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            class Reader extends DataView {
                constructor(buf) { super(buf, 1, 8); this.offset = 2; }
                pos() { return this.byteOffset + this.offset; }
            }
            class Writer extends DataView {}
            class Bytes extends Uint8Array { first() { return this[1]; } }
            const bytes = new Bytes(10);
            const view = new Reader(bytes.buffer);
            const writer = new Writer(bytes.buffer, 1, 8);
            writer.setUint32(0, 0xabcdef10);
            const values = [view instanceof Reader, view instanceof DataView,
                bytes instanceof Bytes, bytes instanceof Uint8Array, view.pos(),
                bytes.first(), view.getUint16(0, true), view.getUint32(0)];
            view.setFloat64(0, -0.5, true);
            values.push(writer.getFloat64(0, true));
            try { view.setUint16(7, 42); } catch(e) { values.push(e.name); }
            try { view.getInt8(-1); } catch(e) { values.push(e.name); }
            values.push(bytes[9]);
            values.join("|")
        "#);
        assert_eq!(
            value.to_js_string(),
            "true|true|true|true|3|171|52651|2882400016|-0.5|RangeError|RangeError|0"
        );
    }

    #[test]
    fn asynchronous_generators_queue_requests_and_close_their_sources() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            globalThis.log = [];
            async function* count(n) {
                try { for (let i = 0; i < n; i++) yield Promise.resolve(i); } finally { log.push('closed'); }
            }
            async function* outer() { yield 'a'; const r = yield* count(2); log.push(typeof r); return 'end'; }
            (async () => {
                for await (const v of count(5)) { log.push(v); if (v === 1) break; }
                for await (const v of [Promise.resolve('s'), 't']) log.push(v);
                const it = outer();
                const all = await Promise.all([it.next(), it.next(), it.next(), it.next(), it.next()]);
                log.push(all.map(r => r.value + ':' + r.done).join(' '));
                try { for await (const v of (async function* () { throw new Error('bad'); })()) {} }
                catch (e) { log.push(e.message); }
            })();
        "#);
        assert_eq!(
            engine.eval("log.join('|')").to_js_string(),
            "0|1|closed|s|t|closed|undefined|a:false 0:false 1:false end:true undefined:true|bad"
        );
    }

    #[test]
    fn generators_know_themselves_and_their_arguments() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            const walk = function* self(list, ...rest) {
                for (const x of list) Array.isArray(x) ? yield* self(x) : yield x;
                if (rest.length) yield arguments.length;
            };
            const G = function* () {}; G.prototype.hi = () => 'hi';
            [[...walk([1, [2, [3]]], 0, 0)].join(), G().hi(), G() instanceof G].join('|')
        "#);
        assert_eq!(value.to_js_string(), "1,2,3,3|hi|true");
    }

    #[test]
    fn expression_flags_and_typed_array_copies_follow_the_specification() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            const flags = Object.getOwnPropertyDescriptor(RegExp.prototype, 'flags').get;
            const own = Object.getOwnPropertyNames(/a/g).join();
            const get = Object.getOwnPropertyDescriptor({ get a() { return 1; } }, 'a');
            const stack = {}; Error.captureStackTrace(stack);
            [flags.call({ global: true, sticky: true }), /a\/b/gi.source, own, 'set' in get, typeof stack.stack,
             new Uint8Array([3, 1, 2]).toSorted().join(''), new Int8Array(new Set([1, 2])).with(0, 7).join('')].join('|')
        "#);
        assert_eq!(value.to_js_string(), "gy|a\\/b|lastIndex|true|string|123|72");
    }

    #[test]
    fn uncaught_errors_end_the_script_and_leave_eval_as_exceptions() {
        for bad in ["missing.call()", "undefined_fn()", "nothing()", "new nothing()", "JSON.parse('{')",
                    "null.x", "new (class { constructor() { nothing(); } })()", "({get a() { nothing(); }}).a"] {
            let mut engine = JsEngine::new();
            engine.eval("globalThis.log = ''; var nothing, missing = {};");
            engine.eval(&alloc::format!("log += 'a'; {bad}; log += 'b';"));
            assert_eq!(engine.eval("log").to_js_string(), "a", "{bad}");
            let source = alloc::format!("try {{ (0, eval)({bad:?}); log += 'c'; }} catch (e) {{ log += e instanceof Error; }} log");
            assert_eq!(engine.eval(&source).to_js_string(), "atrue", "{bad}");
            // A native caller sees the exception of its callback too.
            let source = alloc::format!("try {{ [1].forEach(() => {{ {bad}; log += 'd'; }}); log += 'e'; }} catch (e) {{ log += 'x'; }} log");
            assert_eq!(engine.eval(&source).to_js_string(), "atruex", "{bad}");
        }
    }

    #[test]
    fn nullish_reflection_throws_instead_of_repeating_the_end_of_a_chain() {
        let mut engine = JsEngine::new();
        for method in ["getPrototypeOf", "getOwnPropertyDescriptors"] {
            for arg in ["null", "undefined", ""] {
                let script = alloc::format!(
                    "try {{ Object.{method}({arg}); }} catch (e) {{ globalThis.caught = e.name; }} caught"
                );
                assert_eq!(engine.eval("globalThis.caught = 'none'").to_js_string(), "none");
                assert_eq!(engine.eval(&script).to_js_string(), "TypeError", "{script}");
            }
        }
        assert!(engine.eval("Object.getPrototypeOf(Object.prototype) === null").to_boolean());
    }

    #[test]
    fn reentrant_bytecode_preserves_the_native_caller_receiver() {
        let mut engine = JsEngine::new();
        let callback = engine.eval("(function(){ const f = () => 1; f(...[]); return this; })");
        let ctor = engine.eval("(class { constructor() { this.value = Math.max(...[2, 4]); } })");
        let vm = engine.vm();
        let caller = JsValue::new_object();
        let target = JsValue::new_object();
        vm.current_this = caller.clone();
        let value = vm.call_value(&callback, &[], target.clone());
        assert!(value.strict_eq(&target));
        assert!(vm.current_this.strict_eq(&caller));
        let instance = vm.construct_value(&ctor, &[], &ctor).unwrap();
        assert_eq!(instance.get_property("value").to_number(), 4.0);
        assert!(vm.current_this.strict_eq(&caller));
        vm.construct_into(&ctor, &[], target.clone());
        assert_eq!(target.get_property("value").to_number(), 4.0);
        assert!(vm.current_this.strict_eq(&caller));
    }

    #[test]
    fn derived_classes_keep_their_own_super_and_computed_keys_after_slot_reuse() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            function verify() {
                class A {
                    constructor() { this.field = "a"; }
                    label() { return "A"; }
                }
                class B {
                    constructor() { this.field = "b"; }
                    label() { return "B"; }
                }
                let First, Second;
                {
                    First = class extends A {
                        ["first"] = 1;
                        getLabel() { return super.label(); }
                    };
                }
                {
                    Second = class extends B {
                        ["second"] = 2;
                        constructor() { super(); }
                        getLabel() { return super.label(); }
                    };
                }
                const x = new First(), y = new Second();
                return [x.field, x.first, x.getLabel(), y.field, y.second, y.getLabel()].join("/");
            }
            verify()
        "#);
        assert_eq!(value.to_js_string(), "a/1/A/b/2/B");
    }

    #[test]
    fn template_expressions_belong_to_the_code_around_them() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            class A { p() { return 'p' } get g() { return 'g' } }
            const u = (s, ...v) => s.raw.join('|') + v.join();
            class B extends A {
                a() { return `${super.p()}${`<${super.g}>`}` }
                b() { return u`x${super.p()}\n${[1].map(() => super.g)}` }
                constructor() { `${super()}`; this.z = `${new.target === B}` }
            }
            const b = new B;
            console.log(b.a(), b.b(), b.z);
            console.log(`\${1}${'}'}${"`"}${/[}/]/.source}${{ a: '{' }.a}${/* } */ 2}`, `${{ valueOf: () => 1, toString: () => 'text' }}`);
            console.log(`a
b`.length, (function () { return `${arguments.length}${this.k}` }).call({ k: 'k' }, 1, 2), `${(x => { return x })(3)}`);
            try { `${Symbol()}` } catch (e) { console.log(e.name) }
            (async () => console.log(`${await Promise.resolve(5)}`))();
            console.log([...(function* () { `${yield 1}` })()].join(), `${1, 2}`, `${'\u00e4'}`);
        "#);
        assert_eq!(engine.console_output(), [
            "p<g> x|\\n|p,g true", "${1}}`[}/]{2 text", "3 2k 3", "TypeError", "1 2 \u{e4}", "5",
        ]);
        let mut parser = crate::parser::Parser::from_source("`${1 2}`");
        parser.parse_program();
        assert_eq!(parser.errors.len(), 1);
    }

    #[test]
    fn super_method_calls_preserve_receiver_key_order_and_spreads() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            let order = "";
            function key() { order += "k"; return "sum"; }
            function args() { order += "a"; return [3, 5]; }
            class Parent { sum(x, y) { return this.base + x + y; } }
            class Child extends Parent {
                sum() { return -1; }
                run() {
                    this.base = 11;
                    return [super[key()](...args()), super.sum(...args()),
                            super["sum"](1, 2), order].join("|");
                }
            }
            new Child().run()
        "#);
        assert_eq!(value.to_js_string(), "19|19|14|kaa");
    }

    #[test]
    fn splitting_long_multiline_text_honors_captures_empty_matches_and_limit() {
        let mut e = JsEngine::new();
        let value = e.eval(r#"
            const s = "hello\r\n".repeat(4000) + "Ω";
            [s.split(/\r?\n/).length, s.split(/\r?\n/)[4000], 'ab'.split(/(?:)/).join('-'),
                'x-y-z'.split(/(-)/,3).join(''), ''.split(/(?:)/).length, 'x,'.split(/,/).length].join('|')
        "#);
        assert_eq!(value.to_js_string(),"4001|Ω|a-b|x-y|0|2");
    }

    #[test]
    fn proxy_assignments_invoke_the_set_trap_for_named_and_computed_keys() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            const events = [];
            const p = new Proxy({}, {
                set(target, key, value) {
                    if (key === "readonly") return false;
                    if (key === "fail") throw "trap error";
                    events.push(key);
                    target[key] = value * 2;
                    return true;
                }
            });
            p.x = 2;
            let name = "y";
            p[name] = 3;
            let caught = false;
            try { p.fail = 9; } catch (e) { caught = e === "trap error"; }
            let strict = false;
            try { (function(){ "use strict"; p.readonly = true; })(); } catch (e) { strict = true; }
            caught && strict && p.x === 4 && p.y === 6 && events.join(",") === "x,y"
        "#);
        assert!(value.to_boolean());
    }

    #[test]
    fn proxy_own_keys_and_primitive_conversion_preserve_user_code() {
        let mut e = JsEngine::new();
        let result = e.eval(r#"
            const source = new Proxy({}, { ownKeys(){ return ["name"]; },
                getOwnPropertyDescriptor(){ return {enumerable:true, configurable:true}; } });
            const outer = new Proxy(source, {ownKeys:Reflect.ownKeys});
            Object.keys(outer).join() === "name" && /^ok$/.test({toString(){return 'ok';}})
                && unescape(escape("Ä /+=😀")) === "Ä /+=😀" && unescape("%uzzzz") === "%uzzzz"
        "#);
        assert!(result.to_boolean());
    }

    #[test]
    fn slice_preserves_utf16_offsets_and_optional_end() {
        let mut e = JsEngine::new();
        let result = e.eval(r#"
            const source = "0123456789".repeat(9000);
            source.slice(84000,84003) === "012" && source.charCodeAt(84001) === 49 &&
                "abcde".slice(-2.8,undefined) === "de" && "a😀z".slice(1,3) === "😀" &&
                "a😀z".slice(-1) === "z" && "abc".slice(-0.2) === "abc"
        "#);
        assert!(result.to_boolean());
    }

    #[test]
    fn local_scans_keep_utf16_offsets_and_invalidate_on_reassignment() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function exercise(text) {
                const before = text.length;
                const first = text.charCodeAt(2048), next = text.charCodeAt(2049);
                const end = text.charCodeAt(text.length), length = text.length;
                const old = text.charCodeAt((text = "B".repeat(4096), 0));
                const changed = text.charCodeAt(0);
                return [before,first,next,end,length,old,changed,text.length,text.slice(2,4)].join(",");
            }
            exercise("Ä".repeat(2048) + "😀")
        "#);
        assert_eq!(result.to_js_string(), "2050,55357,56832,NaN,2050,196,66,4096,BB");
    }

    #[test]
    fn local_scans_respect_method_replacement() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function exercise(text) {
                const first = text.charCodeAt(0);
                String.prototype.charCodeAt = String.prototype.charCodeAt.bind("B");
                return first + text.charCodeAt(0);
            }
            exercise("A".repeat(2048))
        "#);
        assert_eq!(result.to_number(), 131.0);
    }

    #[test]
    fn captured_string_scan_preserves_alias_writes_and_argument_order() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function exercise(text) {
                function first() { return text.charCodeAt(0); }
                function replace(value) { text = value; return 0; }
                function sliceAndReplace() { return text.slice(replace("C".repeat(4096)), 2); }
                const a = first();
                text = "B".repeat(4096);
                const b = first(), c = sliceAndReplace(), d = first();
                replace("😀".repeat(2048));
                return [a,b,c,d,first(),text.slice(0,2)].join(",");
            }
            exercise("A".repeat(4096))
        "#);
        assert_eq!(result.to_js_string(), "65,66,BB,67,55357,😀");
    }

    #[test]
    fn captured_string_scan_observes_overrides_getters_and_bound_methods() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function scanner(text) {
                return function() { return text.charCodeAt(0); };
            }
            const read = scanner("A".repeat(4096));
            const native = String.prototype.charCodeAt;
            const a = read();
            String.prototype.charCodeAt = native.bind("B");
            const b = read();
            String.prototype.charCodeAt = function() { return 67; };
            const c = read();
            let hits = 0;
            Object.defineProperty(String.prototype, "charCodeAt", {
                get() { hits++; return native; }
            });
            [a,b,c,read(),hits].join(",");
        "#);
        assert_eq!(result.to_js_string(), "65,66,67,65,1");
    }

    #[test]
    fn typed_array_intrinsic_and_iterable_filter() {
        let mut e = JsEngine::new();
        let v = e.eval(r#"
            const Base=Object.getPrototypeOf(Uint8Array);
            const bytes=Uint32Array.from([1,2,3]).filter(x=>x>1).map(x=>2*x);
            let sum=0;
            for (const n of bytes) sum+=n;
            bytes instanceof Base && bytes instanceof Uint32Array && !(bytes instanceof Uint8Array) && sum===10
        "#);
        assert!(v.to_boolean());
    }

    #[test]
    fn enumeration_respects_index_order_insertion_and_recreation() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            const obj = {z:1, b:2, a:3, 10:4, 2:5, "01":6};
            Object.defineProperty(obj,"z",{value:0});
            delete obj.b;
            obj.b = 4;
            Object.keys(obj).join(',')
        "#);
        assert_eq!(value.to_js_string(), "2,10,z,a,01,b");
    }

    #[test]
    fn typed_array_from_and_sort_use_numeric_order_and_the_original_view() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            const bytes = Uint32Array.from([7,3,11], function(n,i){return this.scale*n+i}, {scale:2});
            const view = bytes.subarray(1);
            view.sort((a,b) => b-a);
            const first = bytes[1];
            bytes.sort();
            [first,bytes[0],bytes[1], bytes[2]].join(',')
        "#);
        assert_eq!(value.to_js_string(), "24,7,14,24");
    }

    #[test]
    fn legacy_proto_accessor_preserves_the_derived_class() {
        let mut engine = JsEngine::new();
        assert!(engine.eval("class A { type(){ return this.__proto__.constructor; } } class B extends A {} new B().type() === B").to_boolean());
    }

    #[test]
    fn named_function_with_contextual_keyword_does_not_consume_following_statements() {
        let mut engine = JsEngine::new();
        let result = engine.eval("const convert = function from(x) { return x + 1; }; const after = convert(2); after");
        assert_eq!(result.to_number(), 3.);
    }

    #[test]
    fn char_code_at_uses_utf16_indices_after_ascii_prefix() {
        let mut engine = JsEngine::new();
        let result = engine.eval("const s = 'a😀z'; [0,1,2,3,4].map(i => s.charCodeAt(i)).join(',')");
        assert_eq!(result.to_js_string(), "97,55357,56832,122,NaN");
    }

    #[test]
    fn array_iterators_expose_a_real_prototype_with_next() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var it = [1].values(); \
             Object.getPrototypeOf(it) !== null && \
             typeof Object.getPrototypeOf(it).next === 'function'",
        );
        assert!(result.to_boolean());
    }

    #[test]
    fn iterable_collections_can_be_cloned_by_their_inherited_constructor() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            function clone(source) {
                const entries = [];
                for (const item of source) entries.push(item);
                return new source.constructor(entries);
            }
            const set = clone(new Set([4, 8]));
            const map = clone(new Map([["foo", 42]]));
            [set.constructor === Set, map.constructor === Map, set.has(8), map.get("foo"),
             Object.keys(Set.prototype).includes("constructor"),
             Object.keys(Map.prototype).includes("constructor")].join("|")
        "#);
        assert_eq!(value.to_js_string(), "true|true|true|42|false|false");
    }

    #[test]
    fn map_iterators_expose_a_real_prototype_with_next() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var it = new Map([[1, 2]]).entries(); \
             Object.getPrototypeOf(it) !== null && \
             typeof Object.getPrototypeOf(it).next === 'function'",
        );
        assert!(result.to_boolean());
    }

    #[test]
    fn reflect_construct_forwards_arguments_through_derived_constructors() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            function Base(config, label) { this.label = config.prefix + label; }
            function Derived() { return Reflect.construct(Base, arguments, Derived); }
            var trace = "";
            try {
                var value = new Derived({prefix: "menu:"}, "open");
                trace = value.label + ":" + (value instanceof Derived);
            } catch (e) { trace = e.name; }
        "#);
        assert_eq!(engine.eval("trace").to_js_string(), "menu:open:true");
    }

    #[test]
    fn reflect_construct_reads_array_like_properties_in_order_and_forwards_errors() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var trace = "";
            var args = {
                get length() { trace += "L"; return 2; },
                get 0() { trace += "0"; return 41; },
                get 1() { trace += "1"; return 1; }
            };
            function Sum(a, b) { this.value = a + b; }
            var sum = Reflect.construct(Sum, args).value;
            function fail() { throw new Error("constructor"); }
            try { Reflect.construct(fail, []); } catch (e) { trace += ":" + e.message; }
            try { Reflect.construct(Sum, {get length() { throw new Error("length"); }}); }
            catch (e) { trace += ":" + e.message; }
            try { Reflect.construct(Sum); } catch (e) { trace += ":" + e.name; }
            try { Reflect.construct(Sum, args, {}); } catch (e) { trace += ":" + e.name; }
        "#);
        assert_eq!(engine.eval("sum").to_js_string(), "42");
        assert_eq!(engine.eval("trace").to_js_string(), "L01:constructor:length:TypeError:TypeError");
    }

    #[test]
    fn new_bound_constructor_forwards_prefix_and_prototype() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function Listener(a,b,c) { this.data = a + b.params + c; }
            Listener.prototype.read = function() { return this.data; };
            var ignored = {};
            var Bound = Listener.bind.apply(Listener, [ignored, 'a', {params:'b'}]);
            var Again = Bound.bind(null, 'c');
            function Other() {}
            var instance = new Again();
            var explicit = Reflect.construct(Bound, ['d'], Other);
            [instance.read(), instance instanceof Listener && instance instanceof Again, ignored.data === undefined,
             explicit.data, explicit instanceof Other].join('/');
        "#);
        assert_eq!(result.to_js_string(), "abc/true/true/abd/true");
    }

    #[test]
    fn function_call_bind_uncurries_native_methods() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var replace = Function.prototype.call.bind(String.prototype.replace); \
             var replace2 = Function.call.bind(String.prototype.replace); \
             replace('a.b', /\\./g, '#') + ':' + replace2('c.d', /\\./g, '#')",
        );
        assert_eq!(result.to_js_string(), "a#b:c#d");
    }

    #[test]
    fn function_call_reference_survives_closure_uncurry() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var uncurry = (function() { \
                 var call = Function.prototype.call; \
                 return function(fn, thisArg, a, b) { return call.call(fn, thisArg, a, b); }; \
             })(); \
             uncurry(String.prototype.replace, 'a.b', /\\./g, '#')",
        );
        assert_eq!(result.to_js_string(), "a#b");
    }

    #[test]
    fn es_module_named_reexport_copies_exports() {
        let mut engine = JsEngine::new();
        engine.register_module_source("./dep.js", "const value = 42; export { value as _ };");
        engine.register_module_source("./bar.js", "export { _ as alias } from './dep.js';");
        let result = engine.eval("var m = __import__('./bar.js'); m.alias");
        assert_eq!(result.to_number(), 42.0);
    }

    #[test]
    fn es_module_top_level_names_do_not_pollute_script_globals() {
        let mut engine = JsEngine::new();
        engine.register_module_source(
            "./chunk.js",
            "function $(value) { return value + 1; } const P = { ok: 7 }; export { P as configValuesSerialized };",
        );
        let result = engine.eval(
            "function $(e) { return Object.entries(e).length; } \
             var ns = __import__('./chunk.js'); \
             $(ns.configValuesSerialized)",
        );
        assert_eq!(result.to_number(), 1.0);
    }

    #[test]
    fn es_module_exported_function_captures_exported_const_in_destructuring_default() {
        let mut engine = JsEngine::new();
        engine.register_module_source(
            "./metric-ui.js",
            "export const COLORS = ['blue']; \
             export function render(viewParams) { \
                 let { colors = COLORS } = viewParams; \
                 return colors[0]; \
             }",
        );
        let result = engine.eval("var ns = __import__('./metric-ui.js'); ns.render({})");
        assert_eq!(result.to_js_string(), "blue");
    }

    #[test]
    fn dynamic_import_keeps_entry_bundle_helper_binding() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        engine.register_module_source(
            "./route.js",
            "function $(value) { return value; } const P = { ok: 7 }; export { P as configValuesSerialized };",
        );
        let result = engine.eval(
            "function $(e) { return Object.entries(e).length; } \
             async function run() { \
                 const ns = await import('./route.js'); \
                 return $(ns.configValuesSerialized); \
             } \
             var seen = 'pending'; \
             run().then(v => { seen = v; }); \
             seen",
        );
        assert_eq!(result.to_js_string(), "pending");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "1");
    }

    #[test]
    fn object_entries_sees_frozen_null_proto_vike_export_values() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "function render() {} \
             const exports = Object.freeze(Object.defineProperty( \
               { __proto__: null, onRenderClient: render }, \
               Symbol.toStringTag, \
               { value: 'Module' } \
             )); \
             Object.entries(exports).map(function(entry) { return entry[0]; }).join(',') + \
               ':' + typeof exports.onRenderClient",
        );
        assert_eq!(result.to_js_string(), "onRenderClient:function");
    }

    #[test]
    fn module_import_preserves_frozen_vike_export_values_entries() {
        let mut engine = JsEngine::new();
        engine.register_module_source(
            "./route.js",
            "function o() {} \
             const i = Object.freeze(Object.defineProperty( \
               { __proto__: null, onRenderClient: o }, \
               Symbol.toStringTag, \
               { value: 'Module' } \
             )); \
             const P = { onRenderClient: { valueSerialized: { exportValues: i } } }; \
             export { P as configValuesSerialized };",
        );
        let result = engine.eval(
            "const ns = __import__('./route.js'); \
             const exports = ns.configValuesSerialized.onRenderClient.valueSerialized.exportValues; \
             Object.entries(exports).map(function(entry) { return entry[0]; }).join(',') + \
               ':' + typeof exports.onRenderClient",
        );
        assert_eq!(result.to_js_string(), "onRenderClient:function");
    }

    #[test]
    fn optional_object_skips_nested_method_and_spread_arguments() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            let count = 0;
            const source = {info:{player:{n:7, run(x) { return this.n+x; }}}};
            function read(value) { return value?.info.player.run(...[++count]); }
            let threw = false;
            try { read({}); } catch (e) { threw = e instanceof TypeError; }
            [read(null) === undefined, count, read(source), count, threw].join("|")
        "#);
        assert_eq!(value.to_js_string(), "true|0|8|1|true");
    }

    #[test]
    fn optional_method_skips_trailing_properties_and_arguments() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            let count = 0;
            const api = {
                n: 6,
                get(x) { return {value: this.n + x, plus(y) { return this.value + y; }}; },
                empty() {}
            };
            const missing = api.absent?.(++count).then(++count);
            const skipped = api["absent"]?.().value;
            const actual = api.get?.(...[4]).plus(2);
            const direct = api["get"]?.(5).value;
            let threw = false;
            try { api.empty?.().value; } catch (error) { threw = error instanceof TypeError; }
            [missing === undefined, skipped === undefined, count, actual, direct, threw].join("|")
        "#);
        assert_eq!(value.to_js_string(), "true|true|0|12|11|true");
    }

    #[test]
    fn optional_call_short_circuits_following_member_chain() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var env; \
             var value = env?.split(',').map(function(v) { return v.trim(); }); \
             value === undefined",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert!(result.to_boolean());
    }

    #[test]
    fn optional_call_continuation_still_runs_for_present_base() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var env = ' a, b '; \
             env?.split(',').map(function(v) { return v.trim(); }).join('|')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "a|b");
    }

    #[test]
    fn loop_heads_bind_the_variables_of_their_function() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        let result = engine.eval(
            "(function () { var read = () => [k, v, w, u, d].join(); for (var k in { x: 1 }); for (var v of [4, 5]); \
             for (var { w } of [{ w: 6 }]); for (var [u, d = 8] of [[7]]); return read() + '|' + [k, v, w, u, d].join(); })()",
        );
        assert_eq!(result.to_js_string(), "x,5,6,7,8|x,5,6,7,8");
    }

    #[test]
    fn module_loop_heads_bind_module_variables() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        engine.register_module_source(
            "./loops.js",
            "for (var a = [], i = 0; i < 3; ++i) a[i] = i; for (var k in { x: 1 }); for (var v of [4, 5]); \
             for (var { w } of [{ w: 6 }]); \
             function read() { return [a.length, i, k, v, w].join(); } export { read, a as list };",
        );
        let result = engine.eval("var ns = __import__('./loops.js'); ns.read() + ns.list.length + typeof globalThis.a + typeof globalThis.k");
        assert_eq!(result.to_js_string(), "3,3,x,5,63undefinedundefined");
    }

    #[test]
    fn module_static_imports_all_named_aliases_before_execution() {
        let mut engine = JsEngine::new();
        engine.register_module_source(
            "./helper.js",
            "const exports = Object.freeze(Object.defineProperty( \
               { __proto__: null, Header: 1 }, \
               Symbol.toStringTag, \
               { value: 'Module' } \
             )); \
             export { exports as t };",
        );
        engine.register_module_source(
            "./entry.js",
            "import { t as m } from './helper.js'; \
             export { m as value };",
        );
        let result = engine.eval("var ns = __import__('./entry.js'); ns.value.Header");
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_number(), 1.0);
    }

    #[test]
    fn module_static_imports_are_instantiated_before_top_level_code() {
        let mut engine = JsEngine::new();
        engine.register_module_source("./dep.js", "const value = 42; export { value };");
        engine.register_module_source(
            "./entry.js",
            "const seen = value; import { value } from './dep.js'; export { seen };",
        );
        let result = engine.eval("var ns = __import__('./entry.js'); ns.seen");
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_number(), 42.0);
    }

    #[test]
    fn class_method_body_is_not_executed_during_module_instantiation() {
        let mut engine = JsEngine::new();
        engine.register_module_source(
            "./entry.js",
            "class Player { \
                 getMediaKeysPromise() { const e = undefined; e.mediaKeys; } \
             } \
             const ok = 1; \
             export { ok };",
        );
        let result = engine.eval("var ns = __import__('./entry.js'); ns.ok");
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_number(), 1.0);
    }

    #[test]
    fn named_class_expression_name_is_visible_inside_methods() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var C = class Inner { \
                 static getName() { return Inner.name; } \
                 getSelf() { return Inner; } \
             }; \
             C.getName() + ':' + (new C()).getSelf().name + ':' + (typeof Inner)",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "Inner:Inner:undefined");
    }

    #[test]
    fn focus_like_named_class_expression_static_singleton() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var m6 = class ve { \
                 static _instance = null; \
                 static getInstance() { \
                     return ve._instance || (ve._instance = new ve); \
                 } \
             }; \
             m6.getInstance() instanceof m6",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "true");
    }

    #[test]
    fn focus_like_named_class_expression_static_singleton_in_module() {
        let mut engine = JsEngine::new();
        engine.register_module_source(
            "./entry.js",
            "var h6 = class {}; \
             var m6 = class ve { \
                 static _instance = null; \
                 _initialized = false; \
                 constructor() {} \
                 static getInstance() { \
                     return typeof window > 'u' || typeof document > 'u' || typeof IntersectionObserver > 'u' \
                         ? new h6 \
                         : (ve._instance || (ve._instance = new ve), ve._instance); \
                 } \
             }; \
             globalThis.window = {}; \
             globalThis.document = {}; \
             globalThis.IntersectionObserver = function() {}; \
             var g6 = m6.getInstance(); \
             export { g6, m6 };",
        );
        let result = engine.eval("var ns = __import__('./entry.js'); ns.g6 instanceof ns.m6");
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "true");
    }

    #[test]
    fn focus_like_var_declarator_order_with_named_class_expression() {
        let mut engine = JsEngine::new();
        engine.register_module_source(
            "./entry.js",
            "globalThis.window = {}; \
             globalThis.document = {}; \
             globalThis.IntersectionObserver = function() {}; \
             var d4 = 1, \
                 m6 = class ve { \
                     static _instance = null; \
                     _initialized = false; \
                     constructor() {} \
                     static getInstance() { \
                         return typeof window > 'u' || typeof document > 'u' || typeof IntersectionObserver > 'u' \
                             ? new h6 \
                             : (ve._instance || (ve._instance = new ve), ve._instance); \
                     } \
                 }, \
                 h6 = class {}, \
                 g6 = m6.getInstance(); \
             export { g6, m6 };",
        );
        let result = engine.eval("var ns = __import__('./entry.js'); ns.g6 instanceof ns.m6");
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "true");
    }

    #[test]
    fn named_class_expression_self_binding_in_assignment_expression() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var m6, g6; \
             m6 = class ve { \
                 static _instance = null; \
                 static getInstance() { return ve._instance || (ve._instance = new ve); } \
             }; \
             g6 = m6.getInstance(); \
             g6 instanceof m6",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "true");
    }

    #[test]
    fn hls_like_class_method_body_is_not_executed_during_module_instantiation() {
        let mut engine = JsEngine::new();
        engine.register_module_source(
            "./entry.js",
            "class Base { constructor(prefix, logger) { this.prefix = prefix; this.logger = logger; } } \
             class Eme extends Base { \
                 constructor(hls) { \
                     super('eme', hls.logger); \
                     this.hls = hls; \
                     this.config = hls.config; \
                     this.keySystemAccessPromises = {}; \
                     this.onMediaEncrypted = event => { \
                         const { initDataType, initData } = event; \
                         this.keyFormatPromise.then(format => { \
                             const id = initDataType + format; \
                             this.getKeySystemSelectionPromise([id]).then(({ keySystem, mediaKeys }) => ({ keySystem, mediaKeys })); \
                         }); \
                     }; \
                 } \
                 requestMediaKeySystemAccess(keySystem, config) { \
                     const { requestMediaKeySystemAccessFunc } = this.config; \
                     if (typeof requestMediaKeySystemAccessFunc !== 'function') { \
                         return Promise.reject(new Error('no eme')); \
                     } \
                     return requestMediaKeySystemAccessFunc(keySystem, config); \
                 } \
                 getMediaKeysPromise(keySystem, audio, video) { \
                     const record = this.keySystemAccessPromises[keySystem]; \
                     let access = record == null ? void 0 : record.keySystemAccess; \
                     if (!access) { \
                         access = this.requestMediaKeySystemAccess(keySystem, { audio, video }); \
                         const entry = this.keySystemAccessPromises[keySystem] = { keySystemAccess: access }; \
                         return access.catch(error => {}).then(session => { \
                             entry.mediaKeys = session.createMediaKeys().then(keys => keys); \
                             entry.mediaKeys.catch(error => {}); \
                             return entry.mediaKeys; \
                         }); \
                     } \
                     return access.then(() => record.mediaKeys); \
                 } \
             } \
             const ns = Object.freeze(Object.defineProperty({ __proto__: null, Eme }, Symbol.toStringTag, { value: 'Module' })); \
             export { ns as a };",
        );
        let result = engine.eval("var ns = __import__('./entry.js'); typeof ns.a.Eme");
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "function");
    }

    #[test]
    fn module_aliases_share_one_evaluated_namespace() {
        let mut engine = JsEngine::new();
        let source = "globalThis.count = (globalThis.count || 0) + 1; const value = count; export { value };";
        engine.register_module_source("./entry.js", source);
        engine.register_module_source("https://example.test/entry.js", source);
        let result = engine.eval(
            "var a = __import__('./entry.js'); \
             var b = __import__('https://example.test/entry.js'); \
             a.value + ':' + b.value + ':' + globalThis.count",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "1:1:1");
    }

    #[test]
    fn module_loader_intrinsics_ignore_window_shadow_properties() {
        let mut engine = JsEngine::new();
        let window = JsValue::new_object();
        window.set_property(String::from("__import__"), JsValue::Undefined);
        engine.set_global("window", window);
        engine.register_module_source("./dep.js", "const value = 7; export { value };");
        engine.register_module_source(
            "./entry.js",
            "import { value } from './dep.js'; export { value };",
        );
        let result = engine.eval("var ns = __import__('./entry.js'); ns.value");
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_number(), 7.0);
    }

    #[test]
    fn module_static_imports_survive_vite_object_spread_bundle_shape() {
        let mut engine = JsEngine::new();
        engine.register_module_source("./loader.js", "function y() {} export { y as _ };");
        engine.register_module_source(
            "./define.js",
            "var o = Object.defineProperty, _ = (t, e) => { \
                 for (var r in e) o(t, r, { get: e[r], enumerable: true }); \
             }; \
             export { _ };",
        );
        engine.register_module_source(
            "./exports.js",
            "function y(islands, o) { return o.Header(); } export { y as h };",
        );
        engine.register_module_source(
            "./widgets.js",
            "var r = function() { return 9; }; \
             const a = Object.freeze(Object.defineProperty( \
               { __proto__: null, Header: r }, \
               Symbol.toStringTag, \
               { value: 'Module' } \
             )); \
             export { a as t };",
        );
        engine.register_module_source(
            "./entry.js",
            "const __vite__mapDeps=(i,m=__vite__mapDeps,d=(m.f||(m.f=['x'])))=>i.map(i=>d[i]);\
             import{_ as t}from'./loader.js';\
             import{_ as s}from'./define.js';\
             import{h as a}from'./exports.js';\
             import{t as m}from'./widgets.js';\
             var r = {}; s(r, { HeadlineOnlyBlock: () => 1 }); \
             function z(o) { return a(o.islands, { ...r, ...m }); } \
             export { z as r };",
        );
        let result = engine.eval("var ns = __import__('./entry.js'); ns.r({ islands: {} });");
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_number(), 9.0);
    }

    #[test]
    fn dynamic_import_through_vite_preload_wrapper_resolves_namespace() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        engine.register_module_source(
            "./route.js",
            "const P = { ok: 7 }; export { P as configValuesSerialized };",
        );
        let result = engine.eval(
            "var seen = 'pending'; \
             const preload = (loader) => Promise.resolve().then(() => loader().catch((err) => { throw err; })); \
             async function run() { \
                 const ns = await preload(() => import('./route.js')); \
                 seen = ns.configValuesSerialized.ok; \
             } \
             run(); \
             seen",
        );
        assert_eq!(result.to_js_string(), "pending");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "7");
    }

    #[test]
    fn dynamic_import_through_vite_preload_with_deps_resolves_namespace() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        engine.register_module_source(
            "./route.js",
            "const P = { ok: 11 }; export { P as configValuesSerialized };",
        );
        let result = engine.eval(
            "var seen = 'pending'; \
             var document = { \
                 getElementsByTagName() { return []; }, \
                 querySelector() { return null; }, \
                 createElement() { return { addEventListener(){}, setAttribute(){} }; }, \
                 head: { appendChild(){} } \
             }; \
             var window = { dispatchEvent() { return true; } }; \
             function Event() { this.defaultPrevented = false; } \
             function preload(loader, deps) { \
                 let i = Promise.resolve(); \
                 if (deps && deps.length > 0) { \
                     let settleAll = function(items) { \
                         return Promise.all(items.map(item => Promise.resolve(item).then( \
                             value => ({ status: 'fulfilled', value }), \
                             reason => ({ status: 'rejected', reason }) \
                         ))); \
                     }; \
                     document.getElementsByTagName('link'); \
                     const nonce = document.querySelector('meta[property=csp-nonce]'); \
                     i = settleAll(deps.map(dep => { \
                         const link = document.createElement('link'); \
                         link.rel = 'modulepreload'; \
                         link.as = 'script'; \
                         link.href = dep; \
                         document.head.appendChild(link); \
                         return undefined; \
                     })); \
                 } \
                 function onError(err) { throw err; } \
                 return i.then(results => { \
                     for (const result of results || []) { \
                         if (result.status === 'rejected') onError(result.reason); \
                     } \
                     return loader().catch(onError); \
                 }); \
             } \
             async function run() { \
                 const ns = await preload(() => import('./route.js'), ['dep-a.js', 'dep-b.js']); \
                 seen = ns.configValuesSerialized.ok; \
             } \
             run(); \
             seen",
        );
        assert_eq!(result.to_js_string(), "pending");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "11");
    }

    #[test]
    fn promise_reads_then_now_and_calls_it_in_a_job() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var steps = [];
            const t = {get then() {
                steps.push("get");
                return function(resolve) {
                    steps.push(this === t ? "call" : "bad");
                    resolve(7);
                };
            }};
            Promise.resolve(t).then(v => steps.push(v));
            steps.push("sync");
            Promise.resolve().then(() => steps.push("first"));
        "#);
        assert_eq!(engine.eval("steps.join(',')").to_js_string(), "get,sync,call,first,7");
    }

    #[test]
    fn promise_thenable_rejections_and_first_resolution_win() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var getter = "", call = "", adopted = "";
            Promise.resolve({get then() {throw "getter"}}).catch(e => getter = e);
            Promise.resolve({then() {throw "call"}}).catch(e => call = e);
            new Promise((ok, fail) => {
                ok({then(resolve, reject) {
                    resolve({then(next) {next("first")}});
                    reject("second");
                    throw "late";
                }});
                fail("third");
            }).then(v => adopted = v, e => adopted = e);
        "#);
        assert_eq!(
            engine.eval("[getter, call, adopted].join(',')").to_js_string(),
            "getter,call,first",
        );
    }

    #[test]
    fn await_assimilates_plain_thenable() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        let result = engine.eval(
            "var seen = 'pending'; \
             const thenable = { then(resolve) { resolve({ ok: 13 }); } }; \
             async function run() { const value = await thenable; seen = value.ok; } \
             run(); \
             seen",
        );
        assert_eq!(result.to_js_string(), "pending");
        assert_eq!(engine.eval("seen").to_js_string(), "13");
    }

    #[test]
    fn finally_waits_for_cleanup_before_forwarding_results() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var trace = '', finish;
            const cleanup = new Promise(r => finish = r);
            Promise.resolve('a').finally(() => { trace += 'f'; return cleanup; })
                .then(v => trace += v);
            Promise.reject('b').finally(() => Promise.reject('c'))
                .catch(reason => trace += reason);
            trace += 'x';
        "#);
        assert_eq!(engine.eval("trace").to_js_string(), "xfc");
        engine.eval("finish()");
        assert_eq!(engine.eval("trace").to_js_string(), "xfca");
    }

    #[test]
    fn promise_combinators_wait_for_reactions_and_keep_input_order() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var trace = [], resolve, reject;
            const later = new Promise(r => resolve = r);
            const failure = new Promise((_, r) => reject = r);
            Promise.any([failure, Promise.reject("second")])
                .catch(e => trace.push(e.name + ":" + e.errors.join(",")));
            Promise.any([later, Promise.reject("no")])
                .then(v => trace.push("any:" + v), () => trace.push("failed"));
            Promise.allSettled([later, failure, {then(r){r("ok")}}])
                .then(a => trace.push(a.map(x => x.status + ":" + (x.reason || x.value)).join(",")));
            Promise.race([Promise.resolve("race")]).then(v => trace.push(v));
            Promise.resolve().then(() => { trace.push("job"); reject("first"); resolve("late"); });
            Promise.allSettled([]).then(a => trace.push(a.length));
            Promise.any([]).catch(e => trace.push("empty:" + e.errors.length));
            Promise.race([]).then(() => trace.push("bad"));
        "#);
        assert_eq!(engine.eval("trace.join('|')").to_js_string(),
                   "job|0|empty:0|race|AggregateError:first,second|any:late|fulfilled:late,rejected:first,fulfilled:ok");
    }

    #[test]
    fn omitted_promise_handlers_take_a_reaction_job() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var trace = '', resolve, reject;
            Promise.resolve('a').then().then(v => trace += v);
            Promise.reject('b').then(0, null).catch(v => trace += v);
            new Promise(r => resolve = r).then(null).then(v => trace += v);
            new Promise((_, r) => reject = r).then().catch(v => trace += v);
            resolve('c');
            reject('d');
            Promise.resolve().then(() => trace += 'x');
        "#);
        assert_eq!(engine.eval("trace").to_js_string(), "xabcd");
    }

    #[test]
    fn await_defers_even_settled_values_without_reentering_siblings() {
        let mut engine = JsEngine::new();
        let initial = engine.eval(r#"
            var trace = '', depth = 0, peak = 0;
            async function render(n) {
                depth++;
                peak = Math.max(peak, depth);
                if (n) Promise.resolve().then(() => render(n - 1));
                trace += 'a';
                const value = await Promise.resolve(n);
                trace += 'b';
                return value;
            }
            function mount(n) {
                render(n);
                depth--;
            }
            async function plain() { trace += 'x'; await 0; trace += 'y'; }
            plain();
            mount(1);
            trace += 'z';
            trace
        "#);
        assert_eq!(initial.to_js_string(), "xaz");
        assert_eq!(engine.eval("trace + '/' + peak").to_js_string(), "xazyabb/1");
    }

    #[test]
    fn await_preserves_nested_catches_without_capturing_caller() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var trace = '';
            async function child() {
                try { await 1; await Promise.reject('child'); }
                catch (e) { trace += e; }
            }
            try { child(); throw 'caller'; } catch (e) { trace += e; }
        "#);
        assert_eq!(engine.eval("trace").to_js_string(), "callerchild");
    }

    #[test]
    fn await_never_advances_timers_or_calls_an_overridden_then() {
        let mut engine = JsEngine::new();
        let initial = engine.eval(r#"
            var trace = '';
            const value = Promise.resolve('ready');
            value.then = function() { trace += 'wrong'; };
            async function run() {
                trace += await value;
                const delayed = new Promise(resolve => setTimeout(() => resolve('timer'), 5));
                trace += await delayed;
            }
            run();
            trace
        "#);
        assert_eq!(initial.to_js_string(), "");
        assert_eq!(engine.eval("trace").to_js_string(), "ready");
        engine.vm().tick(5);
        assert_eq!(engine.eval("trace").to_js_string(), "readytimer");
    }

    #[test]
    fn dynamic_async_expression_supports_promises_and_scope() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var Ctor = Object.getPrototypeOf(async function () {}).constructor;
            var run = new Ctor("scope", "with (scope) { return isOpen; }");
            var trace = "";
            run({isOpen: true}).catch(() => false).then(value => trace += value);
            run({}).catch(error => trace += ":" + error.name);
        "#);
        assert_eq!(engine.eval("trace").to_js_string(), ":ReferenceErrortrue");
        assert_eq!(engine.eval("Ctor.name").to_js_string(), "AsyncFunction");
        assert!(engine.eval("run.constructor === Ctor").to_boolean());
        assert!(engine.eval("Object.getPrototypeOf(Ctor) === Function").to_boolean());
        assert!(engine.eval("typeof AsyncFunction === 'undefined'").to_boolean());
        assert!(engine.eval("run.prototype === undefined").to_boolean());
        assert!(engine.eval("!run.hasOwnProperty('prototype')").to_boolean());
        assert!(engine.eval(
            "var failed = false; try { new run({}); } catch (e) { failed = e.name === 'TypeError'; } failed"
        ).to_boolean());
        assert!(engine.eval("new Function('return 42')() === 42").to_boolean());
    }

    #[test]
    fn with_scope_observes_proxy_bindings_in_expressions_and_closures() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var Ctor = Object.getPrototypeOf(async function () {}).constructor;
            var state = {isOpen: true};
            var scope = new Proxy({}, {
                has(_, key) { return key in state; },
                get(_, key) { return state[key]; },
                set(_, key, value) { state[key] = value; return true; }
            });
            var run = new Ctor("scope", "with (scope) { isOpen = !isOpen; return () => isOpen; }");
            var trace = "";
            run(scope).then(read => {
                trace += read();
                state.isOpen = true;
                trace += read();
            }).catch(error => trace += error.name);
        "#);
        assert_eq!(engine.eval("trace").to_js_string(), "falsetrue");
        assert_eq!(engine.eval("typeof isOpen").to_js_string(), "undefined");
    }

    #[test]
    fn with_scope_assigns_through_setters() {
        let mut engine = JsEngine::new();
        engine.eval("var log = []; class Box { get size() { return 1 } set size(v) { log.push(v, this === box) } }
            var box = new Box; with (box) { size = 5; } log.push(box.size, Object.keys(box).length);");
        assert_eq!(engine.eval("log.join()").to_js_string(), "5,true,1,0");
    }

    #[test]
    fn with_scope_respects_exclusions_and_abrupt_traps() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var title = "outside", trace = "";
            var scope = {title: "inside"};
            scope[Symbol.unscopables] = {title: true};
            with (scope) { trace += title; }
            var fail = new Proxy({}, {has() { throw new Error("trap"); }});
            try { with (fail) { title = "changed"; } }
            catch (e) { trace += ":" + e.message; }
            var denied = new Proxy({title: 1}, { set() { return false; } });
            with (denied) { title = "wrong"; }
        "#);
        assert_eq!(engine.eval("trace").to_js_string(), "outside:trap");
        assert_eq!(engine.eval("title").to_js_string(), "outside");
    }

    #[test]
    fn implicit_async_return_settles_without_an_extra_await() {
        let mut engine = JsEngine::new();
        engine.eval(r#"
            var trace = '';
            async function empty() {}
            empty().then(() => trace += 'a');
            Promise.resolve().then(() => trace += 'b');
        "#);
        assert_eq!(engine.eval("trace").to_js_string(), "ab");
    }

    #[test]
    fn async_pending_await_returns_chainable_promise_to_caller() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        let result = engine.eval(
            "var seen = 'pending'; \
             var savedResolve; \
             async function load() { \
                 await new Promise(resolve => { savedResolve = resolve; }); \
                 return 23; \
             } \
             load().then(value => { seen = value; }).catch(() => { seen = 'rejected'; }); \
             seen",
        );
        assert_eq!(result.to_js_string(), "pending");
        let result = engine.eval("savedResolve(); seen");
        assert_eq!(result.to_js_string(), "pending");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "23");
    }

    #[test]
    fn object_literal_arrow_return_can_build_vike_page_entry() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        let result = engine.eval(
            "var page = { \
                 loadVirtualFilePageEntry: () => ({ \
                     moduleId: 'virtual:test', \
                     moduleExportsPromise: Promise.resolve({ configValuesSerialized: { ok: 9 } }) \
                 }) \
             }; \
             async function run(e) { \
                 const { moduleId, moduleExportsPromise } = e.loadVirtualFilePageEntry(); \
                 const ns = await moduleExportsPromise; \
                 return ns.configValuesSerialized.ok; \
             } \
             var seen = 'pending'; \
             run(page).then(v => { seen = v; }); \
             seen",
        );
        assert_eq!(result.to_js_string(), "pending");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "9");
    }

    #[test]
    fn async_function_return_value_settles_then_chain() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var seen = 'pending'; \
             async function run() { return 9; } \
             run().then(v => { seen = v; }); \
             seen",
        );
        assert_eq!(result.to_js_string(), "pending");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "9");
    }

    #[test]
    fn async_function_returned_promise_is_fulfilled() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "async function run() { return 9; } \
             var p = run(); \
             typeof p.then + ':' + p.__state + ':' + p.__value",
        );
        assert_eq!(result.to_js_string(), "function:fulfilled:9");
    }

    #[test]
    fn object_destructuring_reads_arrow_return_object() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var page = { load: () => ({ moduleId: 'x', moduleExportsPromise: 9 }) }; \
             const { moduleId, moduleExportsPromise } = page.load(); \
             moduleId + ':' + moduleExportsPromise",
        );
        assert_eq!(result.to_js_string(), "x:9");
    }

    #[test]
    fn object_destructuring_alias_reads_arrow_return_object() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var page = { load: () => ({ moduleId: 'x', moduleExportsPromise: 9 }) }; \
             const { moduleId: a, moduleExportsPromise: r } = page.load(); \
             a + ':' + r",
        );
        assert_eq!(result.to_js_string(), "x:9");
    }

    #[test]
    fn vike_page_entry_survives_promise_all_hydration_merge() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        engine.register_module_source(
            "./route.js",
            "function renderClient() {} \
             const exports = Object.freeze(Object.defineProperty( \
               { __proto__: null, onRenderClient: renderClient }, \
               Symbol.toStringTag, \
               { value: 'Module' } \
             )); \
             const configValuesSerialized = { \
               onRenderClient: { \
                 type: 'standard', \
                 definedAtData: { filePathToShowToUser: '+onRenderClient.tsx' }, \
                 valueSerialized: { type: 'plus-file', exportValues: exports } \
               } \
             }; \
             export { configValuesSerialized };",
        );
        let result = engine.eval(
            "function deserializeConfig(serialized) { \
                 const out = {}; \
                 Object.entries(serialized).forEach(([name, entry]) => { \
                     const values = entry.valueSerialized.exportValues; \
                     let value; \
                     Object.entries(values).forEach(([exportName, exportValue]) => { \
                         if (exportName === 'default' || exportName === name) value = exportValue; \
                     }); \
                     out[name] = { value }; \
                 }); \
                 return out; \
             } \
             var page = { \
                 configValues: {}, \
                 loadVirtualFilePageEntry: () => ({ \
                     moduleId: 'virtual:vike:test', \
                     moduleExportsPromise: Promise.resolve().then(() => import('./route.js')) \
                 }) \
             }; \
             async function loadPageEntry(p) { \
                 const { moduleExportsPromise } = p.loadVirtualFilePageEntry(); \
                 const ns = await moduleExportsPromise; \
                 Object.assign(p.configValues, deserializeConfig(ns.configValuesSerialized)); \
                 return p; \
             } \
             async function merge() { \
                 const loaded = (await Promise.all([loadPageEntry(page), undefined]))[0]; \
                 return typeof loaded.configValues.onRenderClient.value; \
             } \
             var seen = 'pending'; \
             merge().then(v => { seen = v; }); \
             seen",
        );
        assert_eq!(result.to_js_string(), "pending");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "function");
    }

    #[test]
    fn vike_plus_file_deserialization_populates_exports() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        let result = engine.eval(
            "function renderClient() {} \
             const exportValues = Object.freeze(Object.defineProperty( \
               { __proto__: null, onRenderClient: renderClient }, \
               Symbol.toStringTag, \
               { value: 'Module' } \
             )); \
             const serialized = { \
               onRenderClient: { \
                 type: 'standard', \
                 definedAtData: { filePathToShowToUser: '+onRenderClient.tsx' }, \
                 valueSerialized: { type: 'plus-file', exportValues } \
               } \
             }; \
             function unpackValue(entry, name, definedAt) { \
                 if (entry.type === 'plus-file') { \
                     const values = entry.exportValues; \
                     let value; \
                     const sideExports = []; \
                     Object.entries(values).forEach(([exportName, exportValue]) => { \
                         if (exportName !== 'default' && exportName !== name) { \
                             sideExports.push({ configName: exportName, configValue: { type: 'standard', value: exportValue, definedAtData: definedAt } }); \
                         } else { \
                             value = exportValue; \
                         } \
                     }); \
                     return { value, sideExports }; \
                 } \
                 return { value: entry.value, sideExports: [] }; \
             } \
             function deserializeConfig(input) { \
                 const out = {}; \
                 Object.entries(input).forEach(([name, cfg]) => { \
                     const unpacked = unpackValue(cfg.valueSerialized, name, cfg.definedAtData); \
                     out[name] = { value: unpacked.value, definedAtData: cfg.definedAtData, type: cfg.type }; \
                 }); \
                 return out; \
             } \
             function buildRuntimeConfig(configValues) { \
                 const config = {}; \
                 const exportsAll = {}; \
                 Object.entries(configValues).forEach(([name, cfg]) => { \
                     const value = cfg.value; \
                     config[name] = config[name] ?? value; \
                     exportsAll[name] = exportsAll[name] ?? []; \
                     exportsAll[name].push({ exportValue: value, filePath: cfg.definedAtData.filePathToShowToUser, _fileType: null, _isFromDefaultExport: null }); \
                 }); \
                 return { config, exportsAll }; \
             } \
             function buildPageContext(pageConfig) { \
                 const runtime = buildRuntimeConfig(pageConfig.configValues); \
                 const exports = {}; \
                 Object.entries(runtime.exportsAll).forEach(([name, entries]) => { \
                     entries.forEach(({ exportValue }) => { exports[name] = exports[name] ?? exportValue; }); \
                 }); \
                 return { config: runtime.config, exports, exportsAll: runtime.exportsAll }; \
             } \
             function copyDescriptors(target, source) { \
                 Object.defineProperties(target, Object.getOwnPropertyDescriptors(source)); \
             } \
             const pageConfig = { configValues: deserializeConfig(serialized) }; \
             const pageContext = {}; \
             copyDescriptors(pageContext, buildPageContext(pageConfig)); \
             ('onRenderClient' in pageContext.exports) + ':' + typeof pageContext.exports.onRenderClient",
        );
        assert_eq!(result.to_js_string(), "true:function");
    }

    #[test]
    fn try_cleanup_preserves_escaped_block_and_catch_bindings() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function exercise(fail) {
                const queue = [];
                try {
                    const item = "first";
                    queue.push(function() { return item; });
                    if (fail) throw "second";
                } catch (reason) {
                    queue.push(function() { return reason; });
                } finally {
                    queue.push(() => "last");
                }
                return queue.map(cb => cb()).join(",");
            }
            function exceptional() {
                let read;
                try {
                    try {
                        let item = 9;
                        read = () => item;
                        throw 3;
                    } finally {}
                } catch (_) { return read(); }
            }
            function genuine() {
                try { const read = () => item; read(); let item = 1; }
                catch (error) { return error.name; }
            }
            exercise(false) + "/" + exercise(true) + "/" + exceptional() + "/" + genuine()
        "#);
        assert_eq!(result.to_js_string(), "first,last/first,second,last/9/ReferenceError");
    }

    #[test]
    fn block_functions_are_hoisted_inside_their_lexical_scope() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function run() {
                "use strict";
                const output = [];
                const record = x => output.push("outer" + x);
                try {
                    const prefix = "inner";
                    for (const x of [1,2]) record(x);
                    function record(x) { output.push(prefix + x); }
                } catch (e) {
                    output.push(message());
                    function message() { return "error"; }
                } finally {
                    finish();
                    function finish() { output.push("done"); }
                }
                record(3);
                return output.join(",");
            }
            run()
        "#);
        assert_eq!(result.to_js_string(), "inner1,inner2,done,outer3");
    }

    #[test]
    fn block_functions_support_forward_calls_and_sloppy_legacy_bindings() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function run(take) {
                if (take) {
                    var value = start();
                    function start() { return next() + 1; }
                    function next() { return 7; }
                }
                return typeof start + ":" + String(value);
            }
            run(true) + "/" + run(false)
        "#);
        assert_eq!(result.to_js_string(), "function:8/undefined:undefined");
    }

    #[test]
    fn vike_server_routing_hydration_keeps_on_render_client() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        engine.register_module_source(
            "./route.js",
            "function onRenderClient() {} \
             const exportValues = Object.freeze(Object.defineProperty( \
               { __proto__: null, onRenderClient }, \
               Symbol.toStringTag, \
               { value: 'Module' } \
             )); \
             const configValuesSerialized = { \
               onRenderClient: { \
                 type: 'standard', \
                 definedAtData: { filePathToShowToUser: '+onRenderClient.tsx' }, \
                 valueSerialized: { type: 'plus-file', exportValues } \
               } \
             }; \
             export { configValuesSerialized };",
        );
        let result = engine.eval(
            "function copyDescriptors(target, source) { \
                 if (source) Object.defineProperties(target, Object.getOwnPropertyDescriptors(source)); \
             } \
             function deserialize(input) { \
                 const out = {}; \
                 Object.entries(input).forEach(([name, cfg]) => { \
                     let value; \
                     Object.entries(cfg.valueSerialized.exportValues).forEach(([exportName, exportValue]) => { \
                         if (exportName === 'default' || exportName === name) value = exportValue; \
                     }); \
                     out[name] = { value, type: cfg.type, definedAtData: cfg.definedAtData }; \
                 }); \
                 return out; \
             } \
             function runtime(configValues) { \
                 const config = {}; \
                 const exportsAll = {}; \
                 Object.entries(configValues).forEach(([name, cfg]) => { \
                     const value = cfg.value; \
                     config[name] = config[name] ?? value; \
                     exportsAll[name] = exportsAll[name] ?? []; \
                     exportsAll[name].push({ exportValue: value, filePath: cfg.definedAtData.filePathToShowToUser, _fileType: null, _isFromDefaultExport: null }); \
                 }); \
                 return { config, exportsAll }; \
             } \
             function buildPageContext(pageFiles, pageConfig, globalConfig) { \
                 const exportsAll = {}; \
                 pageFiles.forEach(file => { \
                     Object.entries(file.fileExports || {}).forEach(([exportName, exportValue]) => { \
                         exportsAll[exportName] = exportsAll[exportName] ?? []; \
                         exportsAll[exportName].push({ exportValue, filePath: file.filePath, _fileType: file.fileType, _isFromDefaultExport: false }); \
                     }); \
                 }); \
                 const rt = runtime({ ...globalConfig.configValues, ...pageConfig.configValues }); \
                 Object.assign(exportsAll, rt.exportsAll); \
                 const exports = {}; \
                 const pageExports = {}; \
                 Object.entries(exportsAll).forEach(([name, entries]) => { \
                     entries.forEach(({ exportValue, _fileType, _isFromDefaultExport }) => { \
                         exports[name] = exports[name] ?? exportValue; \
                         if (_fileType === '.page' && !_isFromDefaultExport) pageExports[name] = pageExports[name] ?? exportValue; \
                     }); \
                 }); \
                 return { config: rt.config, exports, exportsAll, pageExports }; \
             } \
             async function va(page) { \
                 if ('isPageEntryLoaded' in page) return page; \
                 const { moduleExportsPromise } = page.loadVirtualFilePageEntry(); \
                 const ns = await moduleExportsPromise; \
                 Object.assign(page.configValues, deserialize(ns.configValuesSerialized)); \
                 copyDescriptors(page, { isPageEntryLoaded: true }); \
                 return page; \
             } \
             function relevant(files, pageId) { return files.filter(f => f.pageId === pageId || f.isDefaultPageFile); } \
             function selected(configs, pageId) { const matches = configs.filter(p => p.pageId === pageId); return matches[0] ?? null; } \
             async function Ea(pageId, files, configs, globalConfig) { \
                 const n = relevant(files, pageId); \
                 const i = selected(configs, pageId); \
                 let loaded; \
                 loaded = (await Promise.all([i && va(i, false), ...n.map(s => s.loadFile?.())]))[0]; \
                 const out = {}; \
                 copyDescriptors(out, buildPageContext(n, loaded, globalConfig)); \
                 copyDescriptors(out, { _pageFilesLoaded: n }); \
                 return out; \
             } \
             function de(ctx, name) { return (name in ctx.exports) ? ctx.exports[name] : null; } \
             const D = {}; \
             function makeGlobal(entry) { \
                 const pageConfigs = entry.pageConfigsSerialized.map(p => ({ ...p, configValues: deserialize(p.configValuesSerialized) })); \
                 const pageConfigGlobal = { configValues: deserialize(entry.pageConfigGlobalSerialized.configValuesSerialized) }; \
                 return { _pageFilesAll: entry.pageFilesList, _pageConfigs: pageConfigs, _pageConfigGlobal: pageConfigGlobal, _globalConfigPublic: { config: {}, exports: {}, exportsAll: {} } }; \
             } \
             async function createGlobal(entry) { D.globalContext = makeGlobal(entry); return D.globalContext; } \
             async function qa(entry) { delete D.globalContextPromise; D.entry = entry; await (D.globalContextPromise = createGlobal(entry)); } \
             async function Xa() { return await D.globalContextPromise; } \
             async function nr(ctx) { const loaded = await Ea(ctx.pageId, ctx._pageFilesAll, ctx._globalContext._pageConfigs, ctx._globalContext._pageConfigGlobal); copyDescriptors(ctx, loaded); return ctx; } \
             async function ar() { const global = await Xa(); const ctx = { pageId: '/page', _globalContext: global, _pageFilesAll: global._pageFilesAll }; await nr(ctx); return ctx; } \
             async function Sr() { const ctx = await ar(); seen = typeof de(ctx, 'onRenderClient'); } \
             const entry = { \
                 pageConfigsSerialized: [{ \
                     pageId: '/page', \
                     loadVirtualFilePageEntry: () => ({ moduleExportsPromise: Promise.resolve().then(() => import('./route.js')) }), \
                     configValuesSerialized: {} \
                 }], \
                 pageConfigGlobalSerialized: { configValuesSerialized: {} }, \
                 pageFilesList: [{ pageId: '/page', filePath: '/src/+Page.client.tsx', fileType: '.page.client', isDefaultPageFile: false }] \
             }; \
             var seen = 'pending'; \
             qa(entry); \
             Sr(); \
             seen",
        );
        assert_eq!(result.to_js_string(), "pending");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "function");
    }

    #[test]
    fn vike_on_render_client_hook_runner_accepts_undefined_return() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        let result = engine.eval(
            "var seen = 'pending'; \
             function assert(cond, msg) { if (!cond) throw new Error(msg); } \
             async function He(hooks, ctx, makeCtx) { \
                 if (!hooks.length) return []; \
                 const runtimeCtx = makeCtx(ctx); \
                 return await Promise.all(hooks.map(async hook => { \
                     const hookReturn = await Be(() => hook.hookFn(runtimeCtx), hook, runtimeCtx); \
                     return { ...hook, hookReturn }; \
                 })); \
             } \
             async function Ga(hook, ctx, makeCtx) { \
                 const results = await He([hook], ctx, makeCtx); \
                 const { hookReturn } = results[0]; \
                 assert(hookReturn === undefined, 'hook returned a value'); \
                 seen = 'ok'; \
             } \
             function Be(run, hook, ctx) { \
                 let resolve, reject; \
                 const promise = new Promise((res, rej) => { resolve = res; reject = rej; }); \
                 (async () => { \
                     try { resolve(await run()); } catch (err) { reject(err); } \
                 })(); \
                 return promise; \
             } \
             const hook = { \
                 hookName: 'onRenderClient', \
                 hookFilePath: '+onRenderClient.tsx', \
                 hookTimeout: { error: null, warning: null }, \
                 hookFn(ctx) { seen = ctx.marker; } \
             }; \
             Ga(hook, { marker: 'called' }, ctx => ctx).catch(err => { seen = err.message; }); \
             seen",
        );
        assert_eq!(result.to_js_string(), "called");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "ok");
    }

    #[test]
    fn legacy_iterator_alias_keeps_corejs_iterate_compatible() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        let result = engine.eval(
            "function collect(iterable) { \
                 const method = iterable[Symbol.iterator] || iterable['@@iterator']; \
                 if (typeof method !== 'function') throw new TypeError('Target is not iterable'); \
                 const iterator = method.call(iterable); \
                 const out = []; \
                 for (;;) { \
                     const step = iterator.next(); \
                     if (step.done) break; \
                     out.push(step.value); \
                 } \
                 return out; \
             } \
             Symbol.iterator = '__core_js_private_iterator__'; \
             const arr = collect([1, 2]).join(','); \
             const str = collect('ab').join(','); \
             const map = new Map(); \
             map.set('k', 'v'); \
             const entry = collect(map)[0]; \
             const set = new Set(); \
             set.add(7); \
             arr + '|' + str + '|' + entry[0] + ':' + entry[1] + '|' + collect(set)[0]",
        );
        assert_eq!(result.to_js_string(), "1,2|a,b|k:v|7");
    }

    #[test]
    fn promise_all_accepts_result_from_polyfilled_array_map() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        let result = engine.eval(
            "var seen = 'pending'; \
             var bind3 = function(fn, that) { return function(a, b, c) { return fn.call(that, a, b, c); }; }; \
             var toObject = function(value) { return Object(value); }; \
             var indexedObject = function(value) { return Object(value); }; \
             var toLength = function(value) { return value >>> 0; }; \
             var arraySpeciesCreate = function(original, length) { return new Array(length); }; \
             var push = [].push; \
             var createMethod = function(TYPE) { \
                 var IS_MAP = TYPE == 1, IS_FILTER = TYPE == 2, IS_SOME = TYPE == 3; \
                 var IS_EVERY = TYPE == 4, IS_FIND_INDEX = TYPE == 6, IS_FILTER_OUT = TYPE == 7; \
                 var NO_HOLES = TYPE == 5 || IS_FIND_INDEX; \
                 return function(self, callbackfn, that, specificCreate) { \
                     for (var value, result, O = toObject(self), selfIndexed = indexedObject(O), bound = bind3(callbackfn, that), length = toLength(selfIndexed.length), index = 0, create = specificCreate || arraySpeciesCreate, target = IS_MAP ? create(self, length) : IS_FILTER || IS_FILTER_OUT ? create(self, 0) : undefined; length > index; index++) { \
                         if ((NO_HOLES || index in selfIndexed) && (result = bound(value = selfIndexed[index], index, O), TYPE)) { \
                             if (IS_MAP) target[index] = result; \
                             else if (result) switch (TYPE) { case 3: return true; case 5: return value; case 6: return index; case 2: push.call(target, value); } \
                             else switch (TYPE) { case 4: return false; case 7: push.call(target, value); } \
                         } \
                     } \
                     return IS_FIND_INDEX ? -1 : IS_SOME || IS_EVERY ? IS_EVERY : target; \
                 }; \
             }; \
             Array.prototype.map = function(callbackfn) { \
                 return createMethod(1)(this, callbackfn, arguments.length > 1 ? arguments[1] : undefined); \
             }; \
             Promise.all = function(iterable) { \
                 return new Promise(function(resolve, reject) { \
                     var out = []; \
                     var pending = 1; \
                     var index = 0; \
                     for (var i = 0; i < iterable.length; i++) { \
                         var slot = index++; \
                         pending++; \
                         out.push(undefined); \
                         Promise.resolve(iterable[i]).then(function(value) { \
                             out[slot] = value; \
                             if (--pending === 0) resolve(out); \
                         }, reject); \
                     } \
                     if (--pending === 0) resolve(out); \
                 }); \
             }; \
             async function run() { \
                 var hooks = [{ hookFn: function(ctx) { seen = ctx.marker; } }]; \
                 var result = await Promise.all(hooks.map(async function(hook) { \
                     var hookReturn = await hook.hookFn({ marker: 'called' }); \
                     return { hookReturn: hookReturn }; \
                 })); \
                 seen = Array.isArray(result) + '|' + result.length + '|' + result[0].hookReturn; \
             } \
             run().catch(function(err) { seen = err.message; }); \
             seen",
        );
        assert_eq!(result.to_js_string(), "called");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "true|1|undefined");
    }

    #[test]
    fn errors_in_async_functions_reject_their_promise() {
        // How it fails, and whether the caller has a handler.
        for body in ["throw 'no'", "fail()", "[1].forEach(fail)", "await fail()", "for (const x of [1]) fail()",
            "try { fail() } finally { log += 'f' }", "try { fail() } catch (e) { throw e }", "await 1; fail()"] {
            for call in ["try { p = run() } catch (e) { log += 'thrown' }", "p = run()", "p = (() => run())()",
                "try { p = [1].map(run)[0] } catch (e) { log += 'thrown' }"] {
                let mut engine = JsEngine::new();
                engine.set_step_limit(1_000_000);
                engine.eval(&alloc::format!(
                    "var log = '', p; function fail() {{ throw 'no' }} async function run() {{ {body} }} \
                     function outer() {{ {call}; log += typeof p.then; p.then(() => log += 'fulfilled', e => log += e) }} outer()"));
                let log = engine.eval("log").to_js_string();
                assert_eq!(log.replace('f', "").replace("unction", ""), "no", "{body} / {call}: {log}");
            }
        }
        let mut engine = JsEngine::new();
        engine.eval("var log = ''; async function inner() { throw 'a' } \
            async function outer() { try { await inner(); log += 'x' } catch (e) { log += e; throw 'b' } } \
            outer().catch(e => log += e); (async ({ x }) => {})().catch(e => log += e.name)");
        assert_eq!(engine.eval("log").to_js_string(), "aTypeErrorb");
    }

    #[test]
    fn async_map_callback_rejection_does_not_escape_synchronously() {
        let mut engine = JsEngine::new();
        engine.set_step_limit(1_000_000);
        let result = engine.eval(
            "var seen = 'pending'; \
             var mapped = [1].map(async function() { \
                 await Promise.reject('boom'); \
             }); \
             seen = Array.isArray(mapped) + '|' + mapped.length + '|' + (typeof mapped[0].then); \
             Promise.all(mapped).then(function() { seen = 'fulfilled'; }, function(err) { seen = err; }); \
             seen",
        );
        assert_eq!(result.to_js_string(), "true|1|function");
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "boom");
    }

    #[test]
    fn regexp_symbol_replace_is_callable() {
        let mut engine = JsEngine::new();
        let result = engine.eval("/\\./[Symbol.replace]('a.b', '#')");
        assert_eq!(result.to_js_string(), "a#b");
    }

    #[test]
    fn regexp_symbol_match_is_callable() {
        let mut engine = JsEngine::new();
        let result = engine.eval("/o+/[Symbol.match]('fooo')[0]");
        assert_eq!(result.to_js_string(), "ooo");
    }

    #[test]
    fn template_literals_decode_cursor_sequences_and_unicode() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            r#"const col = 24;
               `\x1b[${col}G` === "\u001b[24G" &&
               `\u{1f642}\u00e4\b\f\v` === "🙂ä\b\f\v" &&
               `\\x1b` === "\\x1b""#,
        );
        assert!(result.to_boolean());
    }

    #[test]
    fn object_boxes_symbols_with_their_intrinsic_prototype() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            r#"const sym = Symbol("test"), boxed = Object(sym);
               typeof Symbol.iterator === "symbol" && String(sym) === "Symbol(test)" &&
               boxed instanceof Symbol && !(boxed instanceof String) &&
               Object.prototype.toString.call(boxed) === "[object Symbol]" &&
               boxed.valueOf() === sym && boxed.description === "test" &&
               Object("str") instanceof String && Object(true) instanceof Boolean &&
               Object(1) instanceof Number && Object(boxed) === boxed"#,
        );
        assert!(result.to_boolean());
    }

    #[test]
    fn symbol_prototype_description_is_available() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "'description' in Symbol.prototype && \
             Symbol('surf').description === 'surf' && \
             Symbol().description === undefined",
        );
        assert!(result.to_boolean());
    }

    #[test]
    fn named_function_expression_does_not_create_a_global_binding() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "'use strict'; \
             var outer = typeof e; \
             var f = function e(n) { return n <= 1 ? 1 : n * e(n - 1); }; \
             [outer, typeof e, f(4)].join(',')",
        );
        assert_eq!(result.to_js_string(), "undefined,undefined,24");
    }

    #[test]
    fn assignment_branches_inside_conditional_expression_execute() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var a = null, b = 0; \
             a === null || a === void 0 ? b = 1 : b = 2; \
             b",
        );
        assert_eq!(result.to_number(), 1.0);
    }

    #[test]
    fn google_style_void_conditional_assignment_execute() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var a=null,b; \
             a===null||a===void 0?b=null:b=7; \
             b===null",
        );
        assert!(result.to_boolean());
    }

    #[test]
    fn google_style_optional_chain_lowering_assignment_rhs_executes() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var document = { querySelector: function() { return null; } }; \
             var _ = {}; \
             _.Ye=function(a,b){ \
               b=b===void 0?document:b; \
               var c,d; \
               b=(d=(c=b).querySelector)==null?void 0:d.call(c,a+'[nonce]'); \
               return b==null?'':b.nonce||b.getAttribute('nonce')||''; \
             }; \
             _.Ye('script') === ''",
        );
        assert!(result.to_boolean());
    }

    #[test]
    fn promise_executor_resolve_adopts_nested_promise() {
        let mut engine = JsEngine::new();
        engine.eval(
            "var seen = 'pending'; \
             new Promise(function(resolve) { \
               resolve(Promise.resolve('response')); \
             }).then(function(value) { \
               seen = value; \
             });",
        );
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "response");
    }

    #[test]
    fn generator_call_and_apply_create_suspended_iterators() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            let steps = 0;
            function* build(start) {
                steps++;
                yield this.offset + start;
                return steps;
            }
            const a = build.call({offset: 10}, 1);
            const b = build.apply({offset: 20}, [2]);
            [steps, a.next().value, b.next().value, a.next().value].join("/");
        "#);
        assert_eq!(result.to_js_string(), "0/11/22/2");
    }

    #[test]
    fn delegated_generator_forwards_values_and_completion() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function* inner() {
                const n = yield {future: 7};
                return n + 1;
            }
            function* outer() {
                const n = yield* inner();
                yield* [n, 9];
                return 10;
            }
            const it = outer();
            const first = it.next(), second = it.next(7), third = it.next(), last = it.next();
            [first.value.future, second.value, third.value, last.value, last.done].join("/");
        "#);
        assert_eq!(result.to_js_string(), "7/8/9/10/true");
    }

    #[test]
    fn delegated_iterator_handles_throw_and_return() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            function* inner() {
                try { yield 1; } catch (x) { yield x; }
            }
            function* outer() { yield* inner(); return 4; }
            const it = outer();
            const first = it.next(), caught = it.throw(2), last = it.return(3);
            [first.value, caught.value, last.value, last.done, it.next().done].join("/");
        "#);
        assert_eq!(result.to_js_string(), "1/2/3/true/true");
    }

    #[test]
    fn delegated_iterator_preserves_result_identity_and_closes_on_missing_throw() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            var closed = 0, token = {value: 42, done: false};
            var iter = {next: function() { return token; },
                        return: function() { closed++; return {done: true}; }};
            iter[Symbol.iterator] = function() { return this; };
            function* outer() {
                try { yield* iter; } catch (x) { return x.name; }
            }
            var it = outer(), same = it.next() === token;
            var caught = it.throw(1);
            [same, caught.value, caught.done, closed].join("/");
        "#);
        assert_eq!(result.to_js_string(), "true/TypeError/true/1");
    }

    #[test]
    fn delegated_iterator_forwards_return_and_checks_result_type() {
        let mut engine = JsEngine::new();
        let result = engine.eval(r#"
            var iter = {next: function() { return {done: false}; },
                        return: function(n) { return {value: n + 1, done: true}; }};
            iter[Symbol.iterator] = function() { return this; };
            function* outer() { yield* iter; return 0; }
            var it = outer();
            it.next();
            var end = it.return(5), failure;
            iter.next = function() { return 1; };
            try { outer().next(); } catch (x) { failure = x.name; }
            [end.done, end.value, failure].join("/");
        "#);
        assert_eq!(result.to_js_string(), "true/6/TypeError");
    }

    #[test]
    fn promise_chain_resumes_transpiled_generator_with_resolved_value() {
        let mut engine = JsEngine::new();
        engine.eval(
            "var seen = 'pending'; \
             function run(iterator) { \
               function resume(value) { return iterator.next(value); } \
               function fail(err) { return iterator.throw(err); } \
               return new Promise(function(resolve, reject) { \
                 function step(result) { \
                   result.done ? resolve(result.value) : \
                     Promise.resolve(result.value).then(resume, fail).then(step, reject); \
                 } \
                 step(iterator.next()); \
               }); \
             } \
             var state = 0; \
             var iterator = { \
               next: function(value) { \
                 if (state++ === 0) { \
                   return { done: false, value: Promise.resolve({ headers: { get: function(){ return 'ok'; }, has: function(){ return false; } }, url: 'u' }) }; \
                 } \
                 return { done: true, value: value.headers.get('X-Test') }; \
               }, \
               throw: function(err) { throw err; } \
             }; \
             run(iterator).then(function(value) { seen = value; });",
        );
        let result = engine.eval("seen");
        assert_eq!(result.to_js_string(), "ok");
    }

    #[test]
    fn contextual_of_can_be_assigned_as_identifier() {
        let mut engine = JsEngine::new();
        let result = engine.eval("of=function(a){return a+1}; of(4)");
        assert_eq!(result.to_number(), 5.0);
    }

    #[test]
    fn contextual_as_from_let_can_be_assigned_as_identifiers() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var as, from; \
             var io = 0; \
             as = io = !1; \
             from = as === false ? 4 : 1; \
             [as, io, from].join(',')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "false,false,4");
    }

    #[test]
    fn google_namespace_export_updates_iife_argument_object() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "this.gbar_=this.gbar_||{}; \
             (function(_){ \
               _.u=this||self; \
               _.Md=function(a,b){ \
                 a=a.split('.'); \
                 for(var c=_.u,d; a.length && (d=a.shift());) \
                   a.length || b===void 0 ? c[d] && c[d]!==Object.prototype[d] ? c=c[d] : c=c[d]={} : c[d]=b; \
               }; \
               _.Md('gbar_._DumpException', function(a){ return a; }); \
             }).call(this, this.gbar_); \
             typeof this.gbar_._DumpException",
        );
        assert_eq!(result.to_js_string(), "function");
    }

    #[test]
    fn google_int32_helper_accepts_numeric_split_fields() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var _ = {}; \
             _.gb = Number.isFinite; \
             _.Ca = function(a){ return Error(a); }; \
             _.lb = function(a){ if(typeof a !== 'number') throw _.Ca('int32'); if (!(0, _.gb)(a)) throw _.Ca('int32'); return a|0; }; \
             _.pc = function(a,b,c,d){ a.push(c(d)); return a; }; \
             var out = []; \
             var items = '3700942,3701384,102772546,116119825,116249040,116249043'.split(','); \
             for (var c = 0; c < items.length; c++) { let d = Number(items[c]); isNaN(d) || d == 0 || _.pc(out, 3, _.lb, d); } \
             out.join(',')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(
            result.to_js_string(),
            "3700942,3701384,102772546,116119825,116249040,116249043"
        );
    }

    #[test]
    fn number_function_inside_constructor_returns_primitive() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "class Holder { \
               constructor() { \
                 this.value = Number('3701384'); \
                 this.type = typeof this.value; \
               } \
             } \
             var holder = new Holder(); \
             [holder.type, holder.value === 3701384, typeof new Number('7')].join(',')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "number,true,object");
    }

    #[test]
    fn parse_float_accepts_longest_numeric_prefix() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "[
                parseFloat('12.5px') === 12.5,
                parseFloat('1e+px') === 1,
                parseFloat('.25rem') === 0.25,
                Number('12.5px')
            ].join(',')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "true,true,true,NaN");
    }

    #[test]
    fn computed_compound_assignment_uses_property_value_not_key() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var key = Symbol.for('jas'); \
             var obj = []; \
             obj[key] = 7; \
             function mark(a, b) { a[key] |= b; return a[key]; } \
             [mark(obj, 34), obj[key]].join(',')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "39,39");
    }

    #[test]
    fn computed_compound_assignment_evaluates_receiver_once() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var count = 0; \
             var obj = { value: 1 }; \
             function receiver() { count++; return obj; } \
             receiver()['value'] |= 2; \
             [count, obj.value].join(',')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "1,3");
    }

    #[test]
    fn catch_binding_is_visible_in_completion_position() {
        let mut engine = JsEngine::new();
        let result = engine.eval("try { throw 7; } catch(e) { e }");
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_number(), 7.0);
    }

    #[test]
    fn object_pattern_supports_computed_property_names() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var key = 'answer'; \
             var {[key]: value, plain} = { answer: 42, plain: 8 }; \
             [value, plain].join(',')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "42,8");
    }

    #[test]
    fn object_pattern_supports_computed_symbol_property_names() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var key = Symbol('answer'); \
             var obj = {}; \
             obj[key] = 42; \
             var {[key]: value} = obj; \
             value",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_number(), 42.0);
    }

    #[test]
    fn computed_object_pattern_does_not_break_enclosing_iife() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "this._hd=this._hd||{}; \
             (function(_){try{var key='x'; var {[key]: value}= {x: 5}; _.value=value;}catch(e){_.err=e}})(this._hd); \
             this._hd.value",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_number(), 5.0);
    }

    #[test]
    fn google_hash_style_array_argument_survives_nested_call() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var eDa,fDa; \
             eDa=function(a){var b=[];for(let c=0;c<a.length;c++)b.push(a.charCodeAt(c));return b}; \
             fDa=function(a,b){return a[b]+(a[b+1]<<8)+(a[b+2]<<16)+(a[b+3]<<24)}; \
             var a=eDa('abcdef'); \
             [a.length, fDa(a,0), fDa(a,1)].join(',')",
        );
        assert_eq!(result.to_js_string(), "6,1684234849,1701077858");
    }

    #[test]
    fn member_expression_argument_is_not_called_as_method() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var seen = ''; \
             console.assert = function(value) { seen = typeof value + ':' + value; }; \
             var obj = { _isRunning: true }; \
             console.assert(obj._isRunning); \
             seen",
        );
        assert_eq!(result.to_js_string(), "boolean:true");
    }

    #[test]
    fn console_assert_exists_and_does_not_throw_when_true() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var obj = { _isRunning: true }; \
             console.assert(obj._isRunning); \
             'ok'",
        );
        assert_eq!(result.to_js_string(), "ok");
    }

    #[test]
    fn component_callbacks_can_nest_but_unbounded_recursion_still_throws() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            function run(callback) { return callback.call(null); }
            function effect(callback) { return run(callback); }
            function mount(callback) { return effect(callback); }
            function render(n) { return n ? mount(() => 1 + render(n - 1)) : 0; }
            function recurse() { return recurse(); }
            let result = String(render(65));
            try { recurse(); } catch (e) { result += "/" + e.name; }
            result
        "#);
        assert_eq!(value.to_js_string(), "65/RangeError");
    }

    #[test]
    fn function_accessor_presence_is_independent_of_getter_results() {
        let mut engine = JsEngine::new();
        let value = engine.eval(r#"
            let calls = 0;
            function Base() {}
            Object.defineProperties(Base, {
                template: {enumerable: true, get() { ++calls; }},
                hidden: {enumerable: false, set(v) { ++calls; }}
            });
            class Child extends Base {}
            ['template' in Base, 'hidden' in Base, 'template' in Child, 'hidden' in Child,
             Object.keys(Base).join(','), Object.keys(Child).includes('template'),
             Base.hasOwnProperty('template'), Child.hasOwnProperty('template'), calls].join('/')
        "#);
        assert_eq!(value.to_js_string(), "true/true/true/true/template/false/true/false/0");
    }

    #[test]
    fn numeric_in_operator_uses_js_number_to_property_key() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var o = { 0.975: true }; \
             var probability = 1 - (1 - 0.95) / 2; \
             [String(probability), probability in o].join(',')",
        );
        assert_eq!(result.to_js_string(), "0.975,true");
    }

    #[test]
    fn speedometer_score_formatting_handles_zero_delta() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "function sigFigFromPercentDelta(percentDelta) { \
                 return Math.ceil(-Math.log(percentDelta) / Math.log(10)) + 3; \
             } \
             function toSigFigPrecision(number, sigFig) { \
                 const nonDecimalDigitCount = number < 1 ? 0 : Math.floor(Math.log(number) / Math.log(10)) + 1; \
                 return number.toPrecision(Math.max(nonDecimalDigitCount, Math.min(6, sigFig))); \
             } \
             var meanSigFig = sigFigFromPercentDelta(0); \
             [String(meanSigFig), toSigFigPrecision(0, 2), toSigFigPrecision(123.456, Math.max(meanSigFig, 3))].join(',')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "Infinity,0.0,123.456");
    }

    #[test]
    fn async_method_optional_chain_reaches_prototype_method() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "class Client { didRunSuites(v) { this.values.push(v); } } \
             class Runner { \
                 constructor(client) { this._client = client; } \
                 async finalize() { if (this._client?.didRunSuites) await this._client.didRunSuites(7); } \
             } \
             var c = new Client(); \
             c.values = []; \
             var r = new Runner(c); \
             r.finalize(); \
             c.values.length + ':' + c.values[0]",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "1:7");
    }

    #[test]
    fn speedometer_finalize_calls_client_with_measured_values() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "class Client { \
                 constructor() { this.values = []; } \
                 didRunSuites(v) { this.values.push(v); } \
             } \
             class Runner { \
                 constructor(client) { \
                     this._client = client; \
                     this._measuredValues = { tests: { A: { total: 10 }, B: { total: 40 } } }; \
                 } \
                 async finalize() { \
                     if (this._client?.didRunSuites) { \
                         let product = 1; \
                         const values = []; \
                         for (const suiteName in this._measuredValues.tests) { \
                             const suiteTotal = this._measuredValues.tests[suiteName].total; \
                             product *= suiteTotal; \
                             values.push(suiteTotal); \
                         } \
                         values.sort((a, b) => a - b); \
                         const total = values.reduce((a, b) => a + b); \
                         const geomean = Math.pow(product, 1 / values.length); \
                         this._measuredValues.total = total; \
                         this._measuredValues.mean = total / values.length; \
                         this._measuredValues.geomean = geomean; \
                         this._measuredValues.score = 1000 / geomean; \
                         await this._client.didRunSuites(this._measuredValues); \
                     } \
                 } \
             } \
             var c = new Client(); \
             var r = new Runner(c); \
             r.finalize(); \
             [c.values.length, c.values[0] && c.values[0].total, c.values[0] && c.values[0].score].join(',')",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "1,50,50");
    }

    #[test]
    fn speedometer_raf_async_report_chain_resolves() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var finished = 0; \
             var resolved = 0; \
             var client = { didRunTest: function() { finished++; } }; \
             function requestAnimationFrame(callback) { setTimeout(function() { callback(16); }, 16); } \
             async function recordTest() { await client.didRunTest(); } \
             function runStep(runSync) { \
                 return new Promise(function(resolve) { \
                     requestAnimationFrame(function() { runSync(); }); \
                     requestAnimationFrame(function() { \
                         setTimeout(function() { \
                             setTimeout(async function() { \
                                 await recordTest(); \
                                 resolve(); \
                             }, 0); \
                         }, 0); \
                     }); \
                 }); \
             } \
             runStep(function() { \
                 for (var i = 0; i < 21; i++) { Math.imul(i, i + 1); } \
             }).then(function() { resolved = 1; }); \
             'scheduled'",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "scheduled");
        engine.vm().run_event_loop(1000);
        assert_eq!(engine.vm().get_global("finished").to_number() as i32, 1);
        assert_eq!(engine.vm().get_global("resolved").to_number() as i32, 1);
    }

    #[test]
    fn speedometer_class_report_callback_chain_resolves() {
        let mut engine = JsEngine::new();
        let result = engine.eval(
            "var finished = 0; \
             var resolved = 0; \
             function requestAnimationFrame(callback) { setTimeout(function() { callback(16); }, 16); } \
             class Client { \
                 willRunTest() {} \
                 didRunTest() { finished++; } \
             } \
             class TestInvoker { \
                 constructor(syncCallback, asyncCallback, reportCallback) { \
                     this._syncCallback = syncCallback; \
                     this._asyncCallback = asyncCallback; \
                     this._reportCallback = reportCallback; \
                 } \
             } \
             class RAFTestInvoker extends TestInvoker { \
                 start() { \
                     return new Promise((resolve) => { \
                         requestAnimationFrame(() => this._syncCallback()); \
                         requestAnimationFrame(() => { \
                             setTimeout(() => { \
                                 this._asyncCallback(); \
                                 setTimeout(async () => { \
                                     await this._reportCallback(); \
                                     resolve(); \
                                 }, 0); \
                             }, 0); \
                         }); \
                     }); \
                 } \
             } \
             class Runner { \
                 constructor(client) { \
                     this._client = client; \
                     this._measuredValues = { tests: {} }; \
                 } \
                 async runTest(suite, test) { \
                     if (this._client?.willRunTest) \
                         await this._client.willRunTest(suite, test); \
                     const runSync = () => test.run(); \
                     const measureAsync = () => {}; \
                     const report = () => this._recordTestResults(suite, test, 0.05, 0.05); \
                     return new RAFTestInvoker(runSync, measureAsync, report).start(); \
                 } \
                 async _recordTestResults(suite, test, syncTime, asyncTime) { \
                     const suiteResults = this._measuredValues.tests[suite.name] || { tests: {}, total: 0 }; \
                     const total = syncTime + asyncTime; \
                     this._measuredValues.tests[suite.name] = suiteResults; \
                     suiteResults.tests[test.name] = { tests: { Sync: syncTime, Async: asyncTime }, total: total }; \
                     suiteResults.total += total; \
                     if (this._client?.didRunTest) \
                         await this._client.didRunTest(suite, test); \
                 } \
             } \
             var suite = { name: 'Perf-Dashboard' }; \
             var test = { name: 'SelectingRange', run: function() { Math.imul(7, 9); } }; \
             new Runner(new Client()).runTest(suite, test).then(function() { resolved = 1; }); \
             'scheduled'",
        );
        assert!(
            engine.last_exception().is_none(),
            "unexpected exception: {:?}",
            engine.last_exception()
        );
        assert_eq!(result.to_js_string(), "scheduled");
        engine.vm().run_event_loop(1000);
        assert_eq!(engine.vm().get_global("finished").to_number() as i32, 1);
        assert_eq!(engine.vm().get_global("resolved").to_number() as i32, 1);
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn debugger_observes_nested_lines_and_preserves_execution() {
    use std::sync::{Arc, Mutex};
    let mut engine = JsEngine::new();
    let trace = Arc::new(Mutex::new(Vec::new()));
    let output = trace.clone();
    let script = "'use strict';\nfunction add(v) {\n  let result = v + 1;\n  return result;\n}\nvar x = add(41);\nx;";
    let result = engine.eval_debug(script, 7, Box::new(move |line, depth| {
        output.lock().unwrap().push((line, depth));
    }));
    assert_eq!(result.to_number(), 42.0);
    assert_eq!(*trace.lock().unwrap(), [(6, 0), (3, 1), (4, 1), (7, 0)]);
    assert_eq!(engine.eval("add(2)").to_number(), 3.0);
    assert_eq!(trace.lock().unwrap().len(), 4);
}
