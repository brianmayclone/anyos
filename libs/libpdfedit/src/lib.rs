//! Changes PDF files.
//!
//! An [`Editor`] keeps the document as it would be saved, so what is drawn is
//! what is written. Every change can be taken back. Saving adds the changed
//! objects behind the original bytes, which keeps everything this crate does
//! not know. Files with a password cannot be changed.
#![cfg_attr(not(any(test, feature = "host")), no_std)]
#![forbid(unsafe_code)]
extern crate alloc;

mod copy;
mod font;
mod forms;
mod looks;
mod notes;
mod pages;
mod rewrite;
mod save;
pub mod value;
pub mod words;

pub use forms::{FieldKind, FormField};
pub use looks::shape;
pub use notes::{Kind, Note, Shape, Style};
pub use rewrite::Line;
pub use save::Problem;

use alloc::{collections::BTreeMap, vec::Vec};
use libpdf::object::Value;
use libpdf::Document;

/// Steps that can be taken back.
const STEPS: usize = 200;

/// Values from before a change, or from after it.
#[derive(Default)]
struct Step {
    objects: BTreeMap<usize, Option<Value>>,
    number: u64,
}

pub struct Editor {
    document: Document,
    /// Bytes of the file as it was opened. New streams follow behind them.
    original: usize,
    /// What the changed objects were in the file.
    first: BTreeMap<usize, Option<Value>>,
    undo: Vec<Step>,
    redo: Vec<Step>,
    now: Step,
    count: u64,
    saved: u64,
    font: font::Fonts,
    /// Commands of a page while a line of it is changed.
    page_code: Vec<u8>,
    /// Pages with commands that belong to them alone, and the streams.
    page_streams: BTreeMap<usize, usize>,
}

impl Editor {
    pub fn new(document: Document) -> Self {
        let original = document.file().data.len();
        Editor {
            document, original, first: BTreeMap::new(), undo: Vec::new(), redo: Vec::new(),
            now: Step::default(), count: 0, saved: 0, font: font::Fonts::default(), page_code: Vec::new(), page_streams: BTreeMap::new(),
        }
    }
    pub fn document(&self) -> &Document {
        &self.document
    }
    /// Not with a password, and not if a page has no object of its own.
    pub fn can_change(&self) -> bool {
        !self.document.is_locked() && !self.document.pages().is_empty() && self.document.pages().iter().all(|p| p.object != 0)
    }
    pub fn object(&self, number: usize) -> &Value {
        self.document.file().object(number).unwrap_or(&Value::Null)
    }

    /// Changes an object as a part of the current step.
    fn set(&mut self, number: usize, value: Option<Value>) {
        let old = self.document.file_mut().put(number, value);
        self.now.objects.entry(number).or_insert_with(|| old.clone());
        self.first.entry(number).or_insert(old);
    }
    fn add(&mut self, value: Value) -> usize {
        let Some(number) = self.document.file_mut().free_number() else { return 0 };
        // Before this step there was nothing.
        self.document.file_mut().put(number, None);
        self.set(number, Some(value));
        number
    }
    /// A new packed stream.
    fn add_stream(&mut self, pairs: Vec<(Vec<u8>, Value)>, data: &[u8]) -> usize {
        let value = self.stream(pairs, data);
        self.add(value)
    }
    fn stream(&mut self, mut pairs: Vec<(Vec<u8>, Value)>, data: &[u8]) -> Value {
        let place = self.document.file_mut().append(&libzip::zlib::zlib_compress(data));
        pairs.push((b"Filter".to_vec(), value::name("FlateDecode")));
        Value::Dictionary(pairs, Some(place))
    }
    /// Ends a step. Nothing happens if nothing was changed.
    fn finish(&mut self) {
        if self.now.objects.is_empty() {
            return;
        }
        self.count += 1;
        self.now.number = self.count;
        self.undo.push(core::mem::take(&mut self.now));
        if self.undo.len() > STEPS {
            self.undo.remove(0);
        }
        self.redo.clear();
        self.document.collect();
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self) -> bool {
        let Some(step) = self.undo.pop() else { return false };
        let step = self.exchange(step);
        self.redo.push(step);
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(step) = self.redo.pop() else { return false };
        let step = self.exchange(step);
        self.undo.push(step);
        true
    }
    fn exchange(&mut self, mut step: Step) -> Step {
        // Their numbers may stand for something else after this.
        self.page_streams.clear();
        for (number, value) in &mut step.objects {
            *value = self.document.file_mut().put(*number, value.take());
        }
        self.document.collect();
        step
    }

    fn position(&self) -> u64 {
        self.undo.last().map_or(0, |s| s.number)
    }
    pub fn is_changed(&self) -> bool {
        self.position() != self.saved
    }
    /// Call it after the bytes of [`Editor::save`] are safe on the disk.
    pub fn mark_saved(&mut self) {
        self.saved = self.position();
    }
}
