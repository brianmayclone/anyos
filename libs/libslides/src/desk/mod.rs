// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT
//! Changes of a presentation by its user: selection, undo, slides, shapes and texts.
//!
//! [`Desk`] owns the presentation. A state for undoing shares everything that has not
//! changed. Places of the pointer are lengths on the slide.

mod drag;
mod grip;
mod order;
mod shapes;
mod slides;
mod snap;
mod writing;

pub use drag::{Pointer, PointerKind};
pub use drag::AWAY;
pub use grip::{grips, Grip};
pub use order::{Edge, Move};
pub use shapes::{around, hull, Clip};
pub use snap::Guide;
pub use writing::{takes_text, Stroke, Writing};

use alloc::collections::VecDeque;
use alloc::rc::Rc;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use libdocument::Selection;

use crate::model::{Deck, Slide};
use crate::shape::Shape;
use crate::whole::{Sheet, Whole};

/// Steps that can be undone.
const STEPS: usize = 200;

fn fresh() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(0);
    LAST.fetch_add(1, Ordering::Relaxed) + 1
}

struct State {
    deck: Deck,
    slide: u32,
    shapes: Vec<u32>,
    /// The shape whose text was written, and the caret in it.
    text: Option<(u32, Selection)>,
    version: u64,
}

pub struct Desk {
    deck: Deck,
    /// The number of the slide that is shown.
    slide: u32,
    /// Chosen shapes of it, in the order in which they were chosen.
    shapes: Vec<u32>,
    text: Option<Writing>,
    undo: VecDeque<State>,
    redo: Vec<State>,
    /// Another number for each state, also of other presentations. Pictures of an old
    /// one never pass for the new one.
    version: u64,
    drag: drag::Drag,
    guides: Vec<Guide>,
    /// The version after the last change of notes. More of them belong to the same step.
    noted: u64,
}

impl Desk {
    pub fn new(deck: Deck) -> Self {
        let slide = deck.slides.first().map_or(0, |s| s.id);
        Self {
            deck, slide, shapes: Vec::new(), text: None, undo: VecDeque::new(), redo: Vec::new(), version: fresh(),
            drag: Default::default(), guides: Vec::new(), noted: 0,
        }
    }

    pub fn deck(&self) -> &Deck {
        &self.deck
    }
    pub fn version(&self) -> u64 {
        self.version
    }
    /// Lines that show where a shape meets others while it is dragged.
    pub fn guides(&self) -> &[Guide] {
        &self.guides
    }

    /// The place of the slide that is shown.
    pub fn place(&self) -> usize {
        self.deck.place_of(self.slide).unwrap_or(0)
    }
    pub fn slide(&self) -> Option<&Rc<Slide>> {
        self.deck.slides.get(self.place())
    }
    pub fn go_to(&mut self, place: usize) {
        if let Some(id) = self.deck.slides.get(place).map(|s| s.id) {
            if id != self.slide {
                self.stop_writing();
                self.shapes.clear();
                self.end_notes();
                self.slide = id;
            }
        }
    }

    // ── Selection ────────────────────────────────────────────────────

    pub fn chosen(&self) -> &[u32] {
        &self.shapes
    }
    pub fn choose(&mut self, shapes: Vec<u32>) {
        self.stop_writing();
        self.shapes = shapes;
        self.settle();
    }
    pub fn choose_all(&mut self) {
        let all = self.slide().map_or_else(Vec::new, |s| s.shapes.iter().map(|s| s.id).collect());
        self.choose(all);
    }
    pub fn shape(&self, id: u32) -> Option<&Rc<Shape>> {
        self.slide()?.shapes.iter().find(|s| s.id == id)
    }
    /// The shape whose values are shown: the last one that was chosen.
    pub fn first(&self) -> Option<&Rc<Shape>> {
        self.shape(self.text.as_ref().map(|t| t.shape).or(self.shapes.last().copied())?)
    }
    pub fn whole(&self, shape: &Shape) -> Option<Whole> {
        Some(self.deck.whole(Sheet::Slide(self.slide()?), shape))
    }

    /// Forgets what is no longer there.
    fn settle(&mut self) {
        let Some(slide) = self.slide().cloned() else {
            self.slide = self.deck.slides.first().map_or(0, |s| s.id);
            return self.shapes.clear();
        };
        self.slide = slide.id;
        self.shapes.retain(|id| slide.shapes.iter().any(|s| s.id == *id));
    }

    // ── History ──────────────────────────────────────────────────────

    fn state(&self) -> State {
        State {
            deck: self.deck.clone(), slide: self.slide, shapes: self.shapes.clone(),
            text: self.text.as_ref().map(|t| (t.shape, t.editor.selection().clone())), version: self.version,
        }
    }

    /// What is written into the notes from now on is a step of its own.
    pub fn end_notes(&mut self) {
        self.noted = 0;
    }

    /// Before each change that is a step of its own.
    fn begin(&mut self) {
        if self.undo.len() == STEPS {
            self.undo.pop_front();
        }
        let state = self.state();
        self.undo.push_back(state);
        self.touch();
    }

    /// Before a change that belongs to the step before.
    fn touch(&mut self) {
        self.redo.clear();
        self.version = fresh();
    }

    fn restore(&mut self, state: State) {
        (self.deck, self.slide, self.shapes, self.version) = (state.deck, state.slide, state.shapes, state.version);
        (self.text, self.drag) = (None, Default::default());
        self.end_notes();
        self.guides.clear();
        self.settle();
        if let Some((shape, selection)) = state.text {
            self.write_in(shape);
            if let Some(text) = &mut self.text {
                text.editor.select(selection);
            }
        }
    }

    pub fn can_undo(&self) -> bool {
        !self.undo.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.redo.is_empty()
    }
    pub fn undo(&mut self) -> bool {
        let Some(state) = self.undo.pop_back() else { return false };
        let now = self.state();
        self.redo.push(now);
        self.restore(state);
        true
    }
    pub fn redo(&mut self) -> bool {
        let Some(state) = self.redo.pop() else { return false };
        let now = self.state();
        self.undo.push_back(now);
        self.restore(state);
        true
    }

    /// Changes anything as one step.
    pub fn change(&mut self, change: impl FnOnce(&mut Deck)) {
        self.stop_writing();
        self.begin();
        change(&mut self.deck);
        self.settle();
    }

    fn slide_mut(&mut self) -> Option<&mut Slide> {
        let place = self.place();
        self.deck.slides.get_mut(place).map(Rc::make_mut)
    }

    pub fn change_slide(&mut self, change: impl FnOnce(&mut Slide)) {
        self.begin();
        if let Some(slide) = self.slide_mut() {
            change(slide);
        }
    }
}
