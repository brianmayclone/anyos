//! Runs the steps of an expression over a text. Decisions that can be taken
//! back lie on a stack, together with what has to be restored for it.
use alloc::vec::Vec;
use core::cell::Cell;

use super::{
    is_word_char,
    program::{Program, Step, UNKNOWN},
    to_lower,
};

/// The text, one character at each place.
pub(super) trait Text: Copy {
    fn len(&self) -> usize;
    fn get(&self, at: usize) -> Option<char>;
}

impl Text for &[u8] {
    fn len(&self) -> usize {
        <[u8]>::len(self)
    }

    #[inline]
    fn get(&self, at: usize) -> Option<char> {
        <[u8]>::get(self, at).map(|&byte| byte as char)
    }
}

impl Text for &[char] {
    fn len(&self) -> usize {
        <[char]>::len(self)
    }

    #[inline]
    fn get(&self, at: usize) -> Option<char> {
        <[char]>::get(self, at).copied()
    }
}

/// A place in the text that is not known.
const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Copy)]
enum Undo {
    /// Go on at another step.
    Step { step: u32, at: u32 },
    /// A run gives back its last character, down to `least`.
    Shorter { step: u32, at: u32, least: u32 },
    /// A run takes one more character, up to `most`.
    Longer { step: u32, at: u32, most: u32 },
    /// Restore a note.
    Note { index: u32, old: u32 },
}

/// Memory of finished matchers, kept for the next one.
#[derive(Default)]
pub(super) struct Spare(Cell<(Vec<Undo>, Vec<u32>)>);

impl core::fmt::Debug for Spare {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("Spare")
    }
}

impl Clone for Spare {
    fn clone(&self) -> Self {
        Self::default()
    }
}

/// An expression can need more time than anyone waits for, and memory for
/// each decision.
const PATIENCE: usize = 8_000_000;
const MOST_UNDOS: usize = 2_000_000;
/// Keep no more than this between two uses.
const MOST_KEPT: usize = 4096;

pub(super) struct Matcher<'a, T> {
    program: &'a Program,
    text: T,
    ignore_case: bool,
    spare: &'a Spare,
    undos: Vec<Undo>,
    /// Start and end of all groups, then number and start of the rounds of
    /// all loops.
    notes: Vec<u32>,
    groups: usize,
    /// Inside of how many lookaheads and lookbehinds the matcher is.
    looks: u32,
    patience: usize,
}

impl<T> Drop for Matcher<'_, T> {
    fn drop(&mut self) {
        if self.undos.capacity() <= MOST_KEPT {
            self.spare.0.set((core::mem::take(&mut self.undos), core::mem::take(&mut self.notes)));
        }
    }
}

impl<'a, T: Text> Matcher<'a, T> {
    pub(super) fn new(program: &'a Program, spare: &'a Spare, text: T, ignore_case: bool, groups: usize) -> Self {
        let (undos, mut notes) = spare.0.take();
        notes.clear();
        notes.resize(2 * (groups + program.loops.len()), NONE);
        // A place has to fit into 32 bits.
        let patience = if text.len() < NONE as usize { PATIENCE.saturating_add(text.len().saturating_mul(64)) } else { 0 };
        Self { program, text, ignore_case, spare, undos, notes, groups, looks: 0, patience }
    }

    pub(super) fn gave_up(&self) -> bool {
        self.patience == 0
    }

    /// Whether the expression matches from exactly here on, and up to where.
    pub(super) fn match_at(&mut self, at: usize) -> Option<usize> {
        self.undos.clear();
        self.notes[..2 * self.groups].fill(NONE);
        self.run(0, at)
    }

    /// The groups of the last match. The first one is left out.
    pub(super) fn groups(&self) -> impl Iterator<Item = Option<(usize, usize)>> + '_ {
        (1..self.groups).map(|index| self.group(index as u32))
    }

    fn group(&self, index: u32) -> Option<(usize, usize)> {
        let index = index as usize;
        if index >= self.groups {
            return None;
        }
        let (start, end) = (self.notes[2 * index], self.notes[2 * index + 1]);
        (start != NONE && end != NONE).then_some((start as usize, end as usize))
    }

    fn note(&mut self, index: usize, value: u32) {
        let old = core::mem::replace(&mut self.notes[index], value);
        // Nothing can fail back to a place before the first decision.
        if old != value && (self.looks != 0 || !self.undos.is_empty()) {
            self.undos.push(Undo::Note { index: index as u32, old });
        }
    }

    /// Take back everything since the stack had this height.
    fn restore(&mut self, height: usize) {
        while self.undos.len() > height {
            if let Some(Undo::Note { index, old }) = self.undos.pop() {
                self.notes[index as usize] = old;
            }
        }
    }

    fn spend(&mut self, effort: usize) {
        self.patience = self.patience.saturating_sub(effort);
        if self.undos.len() > MOST_UNDOS {
            self.patience = 0;
        }
    }

    #[inline]
    fn starts(&self, first: u32, at: usize) -> bool {
        first == UNKNOWN || self.program.firsts[first as usize].fits(self.text, at)
    }

    /// Go back to the last decision that has another way out.
    fn back(&mut self, height: usize) -> Option<(usize, usize)> {
        self.spend(1);
        if self.patience == 0 {
            self.restore(height);
            return None;
        }
        while self.undos.len() > height {
            match self.undos.pop()? {
                Undo::Note { index, old } => self.notes[index as usize] = old,
                Undo::Step { step, at } => return Some((step as usize, at as usize)),
                Undo::Shorter { step, at, least } => {
                    let then = match self.program.steps[step as usize - 1] {
                        Step::Run { then, .. } => then,
                        _ => UNKNOWN,
                    };
                    let mut place = at as usize;
                    while place > least as usize {
                        place -= 1;
                        if self.starts(then, place) {
                            if place > least as usize {
                                self.undos.push(Undo::Shorter { step, at: place as u32, least });
                            }
                            self.spend((at as usize - place) / 16);
                            return Some((step as usize, place));
                        }
                    }
                    self.spend((at - least) as usize / 16);
                }
                Undo::Longer { step, at, most } => {
                    let Step::Run { set, then, .. } = self.program.steps[step as usize - 1] else { continue };
                    let set = &self.program.sets[set as usize];
                    let mut place = at as usize;
                    while place < most as usize && self.text.get(place).is_some_and(|c| set.has(c)) {
                        place += 1;
                        if self.starts(then, place) {
                            self.undos.push(Undo::Longer { step, at: place as u32, most });
                            self.spend((place - at as usize) / 16);
                            return Some((step as usize, place));
                        }
                    }
                    self.spend((place - at as usize) / 16);
                }
            }
        }
        None
    }

    fn run(&mut self, mut step: usize, mut at: usize) -> Option<usize> {
        let program = self.program;
        let height = self.undos.len();
        loop {
            // The next step, unless this one fails.
            let next = match program.steps[step] {
                Step::Char(wanted) => (self.text.get(at) == Some(wanted)).then(|| {
                    at += 1;
                    step + 1
                }),
                Step::Set(set) => self.text.get(at).is_some_and(|c| program.sets[set as usize].has(c)).then(|| {
                    at += 1;
                    step + 1
                }),
                Step::SetBack(set) => {
                    let before = at.checked_sub(1).and_then(|before| self.text.get(before));
                    before.is_some_and(|c| program.sets[set as usize].has(c)).then(|| {
                        at -= 1;
                        step + 1
                    })
                }
                Step::Start(lines) => {
                    (at == 0 || lines && self.text.get(at - 1).is_some_and(ends_line)).then_some(step + 1)
                }
                Step::End(lines) => {
                    (at == self.text.len() || lines && self.text.get(at).is_some_and(ends_line)).then_some(step + 1)
                }
                Step::Boundary(wanted) => {
                    let before = at > 0 && self.text.get(at - 1).is_some_and(is_word_char);
                    let after = self.text.get(at).is_some_and(is_word_char);
                    ((before != after) == wanted).then_some(step + 1)
                }
                Step::Jump(to) => Some(to as usize),
                Step::Try { other, first } => {
                    if self.starts(first, at) {
                        self.undos.push(Undo::Step { step: other, at: at as u32 });
                        Some(step + 1)
                    } else {
                        Some(other as usize)
                    }
                }
                Step::Save(index) => {
                    self.note(index as usize, at as u32);
                    Some(step + 1)
                }
                Step::Run { set, min, max, lazy, then } => self.take(set, min, max, lazy, then, step + 1, at).map(|to| {
                    at = to;
                    step + 1
                }),
                Step::LoopStart(id) => {
                    self.note(self.rounds(id), 0);
                    Some(step + 1)
                }
                Step::LoopTest(id) => {
                    self.spend(1);
                    let known = &program.loops[id as usize];
                    let count = self.notes[self.rounds(id)];
                    if count < known.min {
                        Some(step + 1)
                    } else if count >= known.max || !self.starts(known.first, at) {
                        Some(known.exit as usize)
                    } else {
                        let (now, later) = if known.lazy { (known.exit, step as u32 + 1) } else { (step as u32 + 1, known.exit) };
                        self.undos.push(Undo::Step { step: later, at: at as u32 });
                        Some(now as usize)
                    }
                }
                Step::LoopEnter(id) => {
                    let rounds = self.rounds(id);
                    self.note(rounds, self.notes[rounds].saturating_add(1));
                    self.note(rounds + 1, at as u32);
                    let (first, last) = program.loops[id as usize].groups;
                    if first <= last {
                        for index in 2 * first as usize..2 * last as usize + 2 {
                            self.note(index, NONE);
                        }
                    }
                    Some(step + 1)
                }
                Step::LoopEnd(id) => {
                    let (rounds, min) = (self.rounds(id), program.loops[id as usize].min);
                    let empty = self.notes[rounds + 1] == at as u32;
                    if empty && self.notes[rounds] > min {
                        // Nothing would ever change.
                        None
                    } else {
                        if empty {
                            // The other rounds match just the same.
                            self.note(rounds, min);
                        }
                        // The test stands before the first step of a round.
                        Some(program.loops[id as usize].test as usize)
                    }
                }
                Step::Look { negative, end } => {
                    let before = self.undos.len();
                    self.looks += 1;
                    let found = self.run(step + 1, at).is_some();
                    self.looks -= 1;
                    if found && !negative {
                        // Its decisions are final, only its groups can go.
                        let mut kept = before;
                        for index in before..self.undos.len() {
                            if matches!(self.undos[index], Undo::Note { .. }) {
                                self.undos.swap(kept, index);
                                kept += 1;
                            }
                        }
                        self.undos.truncate(kept);
                    } else {
                        self.restore(before);
                    }
                    (found != negative && self.patience != 0).then_some(end as usize)
                }
                Step::Same { groups, back } => self.same(&program.same[groups as usize], back, at).map(|to| {
                    at = to;
                    step + 1
                }),
                Step::Done => return Some(at),
            };
            step = match next {
                Some(next) => next,
                None => {
                    let (step, place) = self.back(height)?;
                    at = place;
                    step
                }
            };
        }
    }

    fn rounds(&self, id: u32) -> usize {
        2 * (self.groups + id as usize)
    }

    /// Characters of one set in a row. Returns where the text goes on.
    #[allow(clippy::too_many_arguments)]
    fn take(&mut self, set: u32, min: u32, max: u32, lazy: bool, then: u32, next: usize, at: usize) -> Option<usize> {
        let set = &self.program.sets[set as usize];
        let most = at.saturating_add(max as usize).min(self.text.len());
        let least = at.checked_add(min as usize).filter(|&least| least <= most)?;
        let wanted = if lazy { least } else { most };
        let mut to = at;
        while to < wanted && self.text.get(to).is_some_and(|c| set.has(c)) {
            to += 1;
        }
        self.spend((to - at) / 16);
        if to < least {
            return None;
        }
        if lazy {
            self.undos.push(Undo::Longer { step: next as u32, at: to as u32, most: most as u32 });
            // It may be clear already that the text does not go on here.
            return Some(to);
        }
        while !self.starts(then, to) {
            if to == least {
                return None;
            }
            to -= 1;
        }
        if to > least {
            self.undos.push(Undo::Shorter { step: next as u32, at: to as u32, least: least as u32 });
        }
        Some(to)
    }

    /// The text of a group once more.
    fn same(&self, groups: &[u32], back: bool, at: usize) -> Option<usize> {
        // A group without a match equals the empty text.
        let Some((start, end)) = groups.iter().find_map(|&index| self.group(index)) else { return Some(at) };
        let len = end - start;
        let from = if back { at.checked_sub(len)? } else { at };
        if from + len > self.text.len() {
            return None;
        }
        let equal = (0..len).all(|index| match (self.text.get(start + index), self.text.get(from + index)) {
            (Some(a), Some(b)) => a == b || self.ignore_case && to_lower(a) == to_lower(b),
            _ => false,
        });
        equal.then_some(if back { from } else { from + len })
    }
}

fn ends_line(c: char) -> bool {
    matches!(c, '\n' | '\r' | '\u{2028}' | '\u{2029}')
}
