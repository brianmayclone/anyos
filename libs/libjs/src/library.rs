// SPDX-License-Identifier: MIT
//! Compiled scripts that outlive their page.
//!
//! Pages of a site load the same scripts again and again. Besides the code of
//! a script, its functions keep what was compiled when they were first called
//! and their machine code. The next page of the same origin goes on with all
//! of it.
//!
//! Code consists of parts with plain reference counters, so a library belongs
//! to one page at a time. `Shelf` gives it away once the page is gone.

use alloc::{rc::Rc, string::String, vec::Vec};
use core::cell::RefCell;

use crate::{
    bytecode::Chunk,
    prepared::{Prepared, Shared},
    vm::Vm,
};

/// Shorter scripts are compiled in no time.
const MIN_TEXT: usize = 256;
/// Limits for one library and for all that wait for a page.
const MAX_TEXT: usize = 16 * 1024 * 1024;
const MAX_SCRIPTS: usize = 512;
const MAX_WAITING: usize = 32;

/// What the same text was compiled as.
#[derive(Clone, PartialEq)]
pub(crate) enum Kind {
    Script,
    /// A script that returns the value of its last expression.
    Value,
    /// A module and its address.
    Module(String),
}

struct Entry {
    source: Rc<str>,
    kind: Kind,
    chunk: Rc<Chunk>,
    /// The page has run it. A second run of the same text is another script
    /// and gets code of its own.
    used: bool,
}

impl Entry {
    fn is(&self, text: &str, kind: &Kind) -> bool {
        self.source.len() == text.len() && self.kind == *kind && *self.source == *text
    }
}

#[derive(Default)]
pub(crate) struct Library {
    origin: String,
    entries: Vec<Entry>,
}

pub(crate) type Handle = Rc<RefCell<Library>>;

/// Libraries without a page. The last one was given away last.
static WAITING: Shared<Vec<Library>> = Shared::new(Vec::new());

fn size(libraries: &[Library]) -> usize {
    libraries.iter().flat_map(|library| &library.entries).map(|entry| entry.source.len()).sum()
}

impl Library {
    fn find(&mut self, text: &str, kind: &Kind) -> Option<Rc<Chunk>> {
        if text.len() < MIN_TEXT || self.origin.is_empty() {
            return None;
        }
        if self.entries.iter().any(|entry| entry.used && entry.is(text, kind)) {
            return None;
        }
        if !self.entries.iter().any(|entry| entry.is(text, kind)) {
            let more = WAITING.with(|waiting| {
                let at = waiting.iter().rposition(|library| {
                    library.origin == self.origin && library.entries.iter().any(|entry| entry.is(text, kind))
                })?;
                Some(waiting.remove(at))
            })??;
            for entry in more.entries {
                if !self.entries.iter().any(|known| known.is(&entry.source, &entry.kind)) {
                    self.entries.push(entry);
                }
            }
        }
        let entry = self.entries.iter_mut().find(|entry| entry.is(text, kind))?;
        entry.used = true;
        Some(entry.chunk.clone())
    }

    fn add(&mut self, source: Rc<str>, kind: Kind, chunk: &Rc<Chunk>) {
        if source.len() >= MIN_TEXT && !self.origin.is_empty() && !self.entries.iter().any(|entry| entry.is(&source, &kind)) {
            self.entries.push(Entry { source, kind, chunk: chunk.clone(), used: true });
        }
    }

    /// Forget the page. Scripts it did not need go first if there are too many.
    fn close(&mut self) {
        self.entries.sort_by_key(|entry| entry.used);
        let mut left: usize = self.entries.iter().map(|entry| entry.source.len()).sum();
        let mut excess = 0;
        while left > MAX_TEXT || self.entries.len() - excess > MAX_SCRIPTS {
            left -= self.entries[excess].source.len();
            excess += 1;
        }
        self.entries.drain(..excess);
        for entry in &mut self.entries {
            entry.used = false;
        }
    }
}

/// The library of a page. Its owner has to be dropped after everything else
/// that belongs to the engine, because the next page may run on another
/// thread. Values that leave the engine must not share their text with it,
/// see `detached`.
#[derive(Default)]
pub struct Shelf(Handle);

impl Shelf {
    /// Use the library for scripts of a page from this origin. Pages without
    /// an origin compile for themselves.
    pub fn open(&self, vm: &mut Vm, origin: &str) {
        let mut library = self.0.borrow_mut();
        if library.origin.is_empty() {
            library.origin = origin.into();
        }
        vm.library = (!origin.is_empty() && library.origin == origin).then(|| self.0.clone());
    }
}

impl Drop for Shelf {
    fn drop(&mut self) {
        // Objects in a circle are never released and may still point to the
        // code. Nothing reaches them any more.
        let mut library = self.0.take();
        library.close();
        if library.entries.is_empty() {
            return;
        }
        let mut library = Some(library);
        let old = WAITING.with(|waiting| {
            waiting.extend(library.take());
            let mut old = Vec::new();
            while waiting.len() > MAX_WAITING || size(waiting) > MAX_TEXT {
                old.push(waiting.remove(0));
            }
            old
        });
        drop(old);
    }
}

/// A copy of a number, text or similar value that shares nothing with it.
pub fn detached(value: &crate::JsValue) -> crate::JsValue {
    match value {
        crate::JsValue::String(text) => crate::JsValue::string(String::from(text.as_str())),
        value => value.clone(),
    }
}

impl Vm {
    /// Code of a script or module, or its first syntax error.
    pub(crate) fn shared_code(&mut self, text: &str, kind: Kind) -> Result<Rc<Chunk>, String> {
        if let Some(chunk) = self.library.as_ref().and_then(|library| library.borrow_mut().find(text, &kind)) {
            return Ok(chunk);
        }
        let (source, chunk) = match &kind {
            Kind::Module(address) => {
                let mut parser = crate::parser::Parser::for_module(text, address);
                let program = parser.parse_program();
                if let Some(message) = parser.errors.first() {
                    return Err(message.clone());
                }
                let source = parser.source().unwrap_or_else(|| text.into());
                (source, crate::compiler::Compiler::new().compile_module(&program))
            }
            kind => {
                let prepared = Prepared::with_result(text, *kind == Kind::Value);
                (prepared.text().clone(), prepared.into_chunk()?)
            }
        };
        Ok(self.keep_code(source, kind, chunk))
    }

    /// The same for a script that may have been compiled ahead.
    pub(crate) fn prepared_code(&mut self, script: Prepared) -> Result<Rc<Chunk>, String> {
        let source = script.text().clone();
        if let Some(chunk) = self.library.as_ref().and_then(|library| library.borrow_mut().find(&source, &Kind::Script)) {
            return Ok(chunk);
        }
        let chunk = script.into_chunk()?;
        Ok(self.keep_code(source, Kind::Script, chunk))
    }

    fn keep_code(&mut self, source: Rc<str>, kind: Kind, mut chunk: Chunk) -> Rc<Chunk> {
        self.names.adopt(&mut chunk);
        let chunk = Rc::new(chunk);
        if let Some(library) = &self.library {
            library.borrow_mut().add(source, kind, &chunk);
        }
        chunk
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{JsEngine, JsValue};

    /// A library is not handed over while another thread looks for one, so
    /// tests that expect it must not run side by side.
    fn alone() -> std::sync::MutexGuard<'static, ()> {
        static ONE: std::sync::Mutex<()> = std::sync::Mutex::new(());
        ONE.lock().unwrap_or_else(|failed| failed.into_inner())
    }

    /// A page that runs the scripts and answers with the value of the last.
    fn page(origin: &str, scripts: &[&str]) -> (String, Vec<usize>) {
        let shelf = Shelf::default();
        let mut engine = JsEngine::new();
        shelf.open(engine.vm(), origin);
        let mut result = JsValue::Undefined;
        for script in scripts {
            result = engine.eval_shared(script);
        }
        let code = shelf.0.borrow().entries.iter().map(|entry| Rc::as_ptr(&entry.chunk) as usize).collect();
        let result = result.to_js_string();
        drop(engine);
        (result, code)
    }

    fn long(script: &str) -> String {
        alloc::format!("/*{}*/{script}", "x".repeat(MIN_TEXT))
    }

    #[test]
    fn code_moves_on_to_the_next_page_of_the_origin() {
        let _alone = alone();
        let first = long("var n = (globalThis.n || 0) + 1; function f(a) { var o = { n: a }; return o.n + n }
            var s = 0; for (var i = 0; i < 2000; i++) s += f(i); s + ':' + n");
        let second = long("globalThis.m = n + 1; m");
        let (one, code) = page("https://library.test", &[&first]);
        assert_eq!((one.as_str(), code.len()), ("2001000:1", 1));
        // Nothing of the first page but its code is there.
        let (two, again) = page("https://library.test", &[&first]);
        assert_eq!((two, &again), (one.clone(), &code));
        let (other, foreign) = page("https://other.test", &[&first]);
        assert_eq!(other, one);
        assert_ne!(foreign, code);
        // One page collects from several earlier ones.
        assert_eq!(page("https://library.test", &[&long("var n = 5"), &second]).0, "6");
        let (both, code) = page("https://library.test", &[&first, &second]);
        assert_eq!((both.as_str(), code.len()), ("2", 3));
        assert_eq!(page("", &[&first]).1.len(), 0);
    }

    #[test]
    fn a_script_that_runs_twice_has_its_own_functions_and_templates() {
        let _alone = alone();
        let script = long("var seen = globalThis.seen || []; seen.push((t => t)`a${1}\\n`, (t => t)`a${1}\\n`);
            [seen.length, new Set(seen).size, seen.every(t => t.raw[1] === '\\\\n' && Object.isFrozen(t)), seen[0] instanceof Array].join()");
        assert_eq!(page("https://twice.test", &[&script, &script]).0, "4,4,true,true");
        assert_eq!(page("https://twice.test", &[&script]).0, "2,2,true,true");
        let repeated = long("var t = []; for (var i = 0; i < 400; i++) t.push((t => t)`x`); new Set(t).size");
        assert_eq!(page("https://twice.test", &[&repeated]).0, "1");
        assert_eq!(page("https://twice.test", &[&repeated]).0, "1");
    }

    #[test]
    fn errors_stay_errors_and_too_many_scripts_are_dropped() {
        let _alone = alone();
        let wrong = long("var = 1");
        for _ in 0..2 {
            let shelf = Shelf::default();
            let mut engine = JsEngine::new();
            shelf.open(engine.vm(), "https://wrong.test");
            engine.eval_shared(&wrong);
            assert!(engine.vm().last_exception.is_some());
        }
        let mut library = Library { origin: "o".into(), entries: Vec::new() };
        let code = Rc::new(Chunk::new());
        for n in 0..MAX_SCRIPTS + 9 {
            library.add(long(&alloc::format!("{n}")).as_str().into(), Kind::Script, &code);
        }
        library.entries[0].used = false;
        library.entries[MAX_SCRIPTS + 8].used = false;
        library.close();
        assert_eq!(library.entries.len(), MAX_SCRIPTS);
        assert!(library.entries.iter().all(|entry| !entry.used && !entry.source.ends_with("/0")));
    }

    #[test]
    fn pages_on_several_threads_take_turns() {
        let _alone = alone();
        let script = long("function f(a) { return { a, b: [a] }.b[0] + 1 } var s = 0; for (var i = 0; i < 900; i++) s = f(s); s");
        let threads: Vec<_> = (0..6).map(|_| {
            let script = script.clone();
            std::thread::spawn(move || (0..40).for_each(|_| assert_eq!(page("https://threads.test", &[&script]).0, "900")))
        }).collect();
        threads.into_iter().for_each(|thread| thread.join().unwrap());
    }
}
