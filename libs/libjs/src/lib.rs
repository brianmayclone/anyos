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
mod tests;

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
