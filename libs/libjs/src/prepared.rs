// SPDX-License-Identifier: MIT
//! Scripts that are parsed and compiled before the engine needs them.
//!
//! The largest part of starting a big script is not running it. Any thread
//! can do that work, and what it made is kept for the next page view.

use alloc::{rc::Rc, string::String, vec::Vec};
use core::{
    cell::UnsafeCell,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::{
    ast::{Outline, SourceText},
    bytecode::{Chunk, Constant, Pending},
    text::JsStr,
};

/// Shorter scripts are not worth the copy.
const MIN_KEPT: usize = 64 * 1024;
const MAX_KEPT: usize = 24 * 1024 * 1024;

/// Whether a script is worth keeping.
pub(crate) fn is_kept(text: &str) -> bool {
    (MIN_KEPT..=MAX_KEPT).contains(&text.len())
}

/// A compiled classic script, or its first syntax error.
pub struct Prepared(Result<Chunk, String>);

// SAFETY: Compiling shares nothing with other threads, and nobody else holds a
// part of the result: `Chunk::separate` makes a copy without common parts.
unsafe impl Send for Prepared {}

impl Prepared {
    pub fn new(text: &str) -> Self {
        Self::with_result(text, false)
    }

    /// With `result`, running the script returns the value of its last
    /// expression.
    pub(crate) fn with_result(text: &str, result: bool) -> Self {
        if !is_kept(text) {
            return Self::compile(text, result);
        }
        if let Some(kept) = KEPT.with(|kept| kept.find(text, result)).flatten() {
            return Self(Ok(kept));
        }
        let prepared = Self::compile(text, result);
        if let Ok(chunk) = &prepared.0 {
            let source = text.into();
            if let Some(chunk) = chunk.separate(&source) {
                KEPT.with(|kept| kept.add(Entry { chunk, source, result }));
            }
        }
        prepared
    }

    /// Without a look at what is kept.
    pub(crate) fn compile(text: &str, result: bool) -> Self {
        let mut parser = crate::parser::Parser::from_source(text);
        let program = parser.parse_program();
        Self(match parser.errors.first() {
            Some(message) => Err(message.clone()),
            None if result => Ok(crate::compiler::Compiler::new().compile_eval(&program)),
            None => Ok(crate::compiler::Compiler::new().compile(&program)),
        })
    }

    pub(crate) fn into_chunk(self) -> Result<Chunk, String> {
        self.0
    }
}

struct Entry {
    chunk: Chunk,
    source: Rc<str>,
    result: bool,
}

struct Kept {
    /// The script used last comes last.
    entries: Vec<Entry>,
}

impl Kept {
    fn find(&mut self, text: &str, result: bool) -> Option<Chunk> {
        let at = self.entries.iter().position(|entry| {
            entry.result == result && entry.source.len() == text.len() && *entry.source == *text
        })?;
        let entry = self.entries.remove(at);
        let copy = entry.chunk.separate(&text.into());
        self.entries.push(entry);
        copy
    }

    fn add(&mut self, entry: Entry) {
        self.entries.push(entry);
        while self.entries.iter().map(|entry| entry.source.len()).sum::<usize>() > MAX_KEPT {
            self.entries.remove(0);
        }
    }
}

struct Shared {
    busy: AtomicBool,
    kept: UnsafeCell<Kept>,
}

// SAFETY: `with` lets one thread in at a time.
unsafe impl Sync for Shared {}

static KEPT: Shared = Shared { busy: AtomicBool::new(false), kept: UnsafeCell::new(Kept { entries: Vec::new() }) };

impl Shared {
    /// Nobody waits: compiling again is as good as an answer.
    fn with<T>(&self, action: impl FnOnce(&mut Kept) -> T) -> Option<T> {
        if self.busy.swap(true, Ordering::Acquire) {
            return None;
        }
        // SAFETY: `busy` was not set, so no other thread is in here.
        let result = action(unsafe { &mut *self.kept.get() });
        self.busy.store(false, Ordering::Release);
        Some(result)
    }
}

impl Chunk {
    /// A copy that shares nothing, on its own copy of the source. Only for
    /// code that never ran. None if it holds objects.
    fn separate(&self, source: &Rc<str>) -> Option<Chunk> {
        let mut constants = Vec::with_capacity(self.constants.len());
        for constant in &self.constants {
            constants.push(match constant {
                Constant::Number(number) => Constant::Number(*number),
                Constant::String(text) => Constant::String(JsStr::new(text.as_str().into())),
                Constant::Function(function) => Constant::Function(Rc::new(function.separate(source)?)),
                Constant::BigInt(digits) => Constant::BigInt(digits.clone()),
                Constant::Template(_) => return None,
            });
        }
        let mut declared_globals = crate::table::Table::new();
        for name in self.declared_globals.keys() {
            declared_globals.insert(name.as_str().into(), ());
        }
        Some(Chunk {
            code: self.code.clone(),
            inline_caches: Default::default(),
            constants,
            local_count: self.local_count,
            param_count: self.param_count,
            parameter_slots: self.parameter_slots,
            call_entry: self.call_entry,
            plain_locals: self.plain_locals,
            name: self.name.as_ref().map(|name| JsStr::new(name.as_str().into())),
            upvalues: self.upvalues.clone(),
            strict: self.strict,
            is_generator: self.is_generator,
            is_arrow: self.is_arrow,
            is_async: self.is_async,
            is_class_constructor: self.is_class_constructor,
            captured_locals: self.captured_locals.clone(),
            local_mutable: self.local_mutable.clone(),
            local_starts_tdz: self.local_starts_tdz.clone(),
            local_names: self.local_names.clone(),
            upvalue_names: self.upvalue_names.clone(),
            upvalue_mutable: self.upvalue_mutable.clone(),
            upvalue_starts_tdz: self.upvalue_starts_tdz.clone(),
            declared_globals,
            line_map: self.line_map.clone(),
            current_line: self.current_line,
            source: self.source.separate(source),
            pending: self.pending.as_ref().map(|pending| Rc::new(Pending {
                named_expr: pending.named_expr,
                is_strict: pending.is_strict,
                static_super: pending.static_super,
                compiled: Default::default(),
            })),
            #[cfg(target_arch = "x86_64")]
            native: Default::default(),
        })
    }
}

impl SourceText {
    fn separate(&self, source: &Rc<str>) -> SourceText {
        let Some((start, end)) = self.range() else { return SourceText::default() };
        SourceText::new(source, start, end, self.outline().map(|outline| Outline {
            start: outline.start,
            end: outline.end,
            line: outline.line,
            is_arrow: outline.is_arrow,
            allow_super: outline.allow_super,
            module_url: outline.module_url.clone(),
            free: outline.free.clone(),
        }))
    }
}
