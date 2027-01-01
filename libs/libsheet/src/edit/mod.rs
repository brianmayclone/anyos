//! Changes by the user. Every change can be taken back, and the results are right after it.
mod cells;
mod copy;
mod filter;
mod find;
pub(crate) use filter::fits;
pub use find::{find, Query};
mod pivot;
mod rules;
mod sort;
mod structure;

pub use cells::Clear;
pub(crate) use cells::{meaning, Meaning};
pub use copy::{Clip, What};
pub use pivot::NoRoom;
pub use rules::{corner, operand};

use crate::{calc::Place, place::{Area, At}, sheet::{Cell, Row, Sheet, SheetId}, workbook::{Name, Workbook}};
use alloc::{boxed::Box, collections::BTreeMap, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

/// Not possible: merged cells or an array formula would be cut apart, or filled cells
/// would leave the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Refused;

/// What a step changed, to show it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Changed {
    pub sheet: SheetId,
    pub area: Area,
}

/// The state before a change.
enum Part {
    Cells(SheetId, BTreeMap<At, Option<Cell>>),
    /// A sheet without its cells
    Frame(Box<Sheet>),
    Whole(Vec<Sheet>, Vec<Name>, usize),
}

struct Step {
    parts: Vec<Part>,
    shown: Changed,
    number: u64,
}

/// Steps that can be taken back
const STEPS: usize = 200;
/// Cells that all steps together may remember
const CELLS: usize = 4_000_000;

pub struct Document {
    book: Workbook,
    done: Vec<Step>,
    undone: Vec<Step>,
    open: Vec<Part>,
    /// More than one change becomes one step
    together: bool,
    steps: u64,
    /// The step that is in the file, and the last one that was forgotten
    saved: u64,
    base: u64,
    /// Tells copied cells from those of another workbook
    own: u32,
    /// Formulas that became values since the last [`Document::take_unread`]
    unread: usize,
}

impl Document {
    pub fn new(book: Workbook) -> Self {
        static NEXT: AtomicU32 = AtomicU32::new(1);
        Document { book, done: Vec::new(), undone: Vec::new(), open: Vec::new(), together: false, steps: 0, saved: 0, base: 0, own: NEXT.fetch_add(1, Ordering::Relaxed), unread: 0 }
    }
    pub fn book(&self) -> &Workbook {
        &self.book
    }
    /// For what is no step: the time, the language, the visible sheet, the selection.
    pub fn book_mut(&mut self) -> &mut Workbook {
        &mut self.book
    }
    /// How many formulas became values since the last call. anyCal cannot read them, so they
    /// could not follow a change. The user must be told.
    pub fn take_unread(&mut self) -> usize {
        core::mem::take(&mut self.unread)
    }
    pub fn can_undo(&self) -> bool {
        !self.done.is_empty()
    }
    pub fn can_redo(&self) -> bool {
        !self.undone.is_empty()
    }
    fn current(&self) -> u64 {
        self.done.last().map_or(self.base, |s| s.number)
    }
    /// Whether something changed since the last [`Document::saved`].
    pub fn is_changed(&self) -> bool {
        self.current() != self.saved
    }
    pub fn saved(&mut self) {
        self.saved = self.current();
    }

    /// Makes one step of several changes.
    pub fn together<T>(&mut self, change: impl FnOnce(&mut Document) -> T) -> T {
        let outer = core::mem::replace(&mut self.together, true);
        let before = self.done.len();
        let first = self.steps;
        let result = change(self);
        self.together = outer;
        if !outer {
            // The first of them is the step, the others join it
            let start = self.done.iter().rposition(|s| s.number <= first).map_or(0, |at| at + 1).min(before.max(1).min(self.done.len()));
            let start = if self.done.get(start).is_some_and(|s| s.number > first) { start } else { self.done.len() };
            let mut more = self.done.split_off(start).into_iter();
            if let Some(mut step) = more.next() {
                for next in more {
                    step.parts.extend(next.parts);
                    // The first change is what the user did
                    step.number = next.number;
                }
                self.done.push(step);
            }
        }
        result
    }

    /// Ends a change: calculates and remembers it.
    fn finish(&mut self, sheet: SheetId, area: Area, changed: &[(SheetId, Area)]) {
        self.book.changed(changed);
        let parts = core::mem::take(&mut self.open);
        if parts.is_empty() {
            return;
        }
        self.steps += 1;
        self.undone.clear();
        self.done.push(Step { parts, shown: Changed { sheet, area }, number: self.steps });
        let weight = |s: &Step| s.parts.iter().map(Part::weight).sum::<usize>();
        let mut total: usize = self.done.iter().map(weight).sum();
        while !self.together && self.done.len() > 1 && (self.done.len() > STEPS || total > CELLS) {
            let gone = self.done.remove(0);
            total -= weight(&gone);
            self.base = gone.number;
        }
    }

    pub fn undo(&mut self) -> Option<Changed> {
        let step = self.done.pop()?;
        let (step, shown) = self.back(step);
        self.undone.push(step);
        Some(shown)
    }
    pub fn redo(&mut self) -> Option<Changed> {
        let step = self.undone.pop()?;
        let (step, shown) = self.back(step);
        self.done.push(step);
        Some(shown)
    }

    /// Puts the state of a step back and keeps the present one instead.
    fn back(&mut self, mut step: Step) -> (Step, Changed) {
        let mut changed = Vec::new();
        let mut parts = Vec::new();
        while let Some(part) = step.parts.pop() {
            parts.push(match part {
                Part::Cells(sheet, cells) => {
                    let mut now = BTreeMap::new();
                    for (at, cell) in cells {
                        changed.push((sheet, Area::cell(at)));
                        now.insert(at, self.exchange((sheet, at), cell));
                    }
                    Part::Cells(sheet, now)
                }
                Part::Frame(frame) => {
                    let id = frame.id();
                    let Some(at) = self.book.sheets.iter().position(|s| s.id() == id) else { continue };
                    let now = self.book.sheets[at].frame();
                    changed.extend(self.book.sheets[at].put_frame(*frame).map(|area| (id, area)));
                    Part::Frame(Box::new(now))
                }
                Part::Whole(sheets, names, active) => {
                    let now = Part::Whole(core::mem::replace(&mut self.book.sheets, sheets), core::mem::replace(&mut self.book.names, names), core::mem::replace(&mut self.book.active, active));
                    self.book.link_all();
                    now
                }
            });
        }
        self.book.changed(&changed);
        (Step { parts, ..step }, step.shown)
    }

    /// Takes the state of a sheet without its cells into the step, before a change of it.
    fn keep_frame(&mut self, sheet: SheetId) {
        if let Some(sheet) = self.book.sheet(sheet) {
            self.open.push(Part::Frame(Box::new(sheet.frame())));
        }
    }
    fn keep_all(&mut self) {
        self.open.push(Part::Whole(self.book.sheets.clone(), self.book.names.clone(), self.book.active));
    }

    /// Puts something else into a cell and returns what was there. The links are right after it.
    fn exchange(&mut self, place: Place, new: Option<Cell>) -> Option<Cell> {
        self.book.unlink(place);
        let sheet = self.book.sheet_mut(place.0)?;
        let old = match new {
            Some(cell) => {
                let old = sheet.cell(place.1).is_some();
                let before = core::mem::replace(sheet.cell_mut(place.1), cell);
                old.then_some(before)
            }
            None => sheet.take(place.1),
        };
        self.book.link(place);
        old
    }

    /// The same as part of a step.
    fn put(&mut self, place: Place, mut new: Option<Cell>) {
        if let Some(cell) = new.as_mut().filter(|c| self.book.as_shown && c.formula.is_none()) {
            cell.round(&self.book.styles);
        }
        let old = self.exchange(place, new);
        match self.open.last_mut() {
            Some(Part::Cells(sheet, cells)) if *sheet == place.0 => {
                cells.entry(place.1).or_insert(old);
            }
            _ => self.open.push(Part::Cells(place.0, BTreeMap::from([(place.1, old)]))),
        }
    }

    /// Whether an array formula or, if asked, merged cells lie partly inside an area.
    fn cuts(&self, sheet: SheetId, area: Area, merged: bool) -> bool {
        let half = |other: &Area| area.common(other).is_some() && !area.covers(other);
        self.book.links.arrays.iter().any(|((id, _), a)| *id == sheet && half(a)) || merged && self.book.sheet(sheet).is_some_and(|s| s.merged.iter().any(half))
    }
}

impl Part {
    fn weight(&self) -> usize {
        match self {
            Part::Cells(_, cells) => cells.len(),
            Part::Frame(frame) => 100 + frame.rows().count(),
            Part::Whole(sheets, ..) => sheets.iter().flat_map(|s| s.rows()).map(|r| r.1.cells().len() + 1).sum(),
        }
    }
}

impl Row {
    /// The row with other cells.
    pub(crate) fn bare(&self) -> Row {
        Row { cells: Vec::new(), ..*self }
    }
}
