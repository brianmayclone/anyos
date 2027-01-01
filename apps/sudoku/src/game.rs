//! A Sudoku in play: digits, notes, undo without limit and hints. No drawing
//! and no files. A saved game is the puzzle and the list of what was done.
extern crate alloc;

use alloc::{string::String, vec::Vec};

use super::logic::{self, sees, Grid, Marks, Step, Way, ALL, CELLS};
use super::puzzle;

/// More than anybody does in one game. A saved file cannot ask for more.
const LONGEST: usize = 20_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Act {
    /// Set a digit. With `tidy`, its notes go from the cells that see it.
    Digit { cell: u8, digit: u8, tidy: bool },
    /// Add or remove one note.
    Note { cell: u8, digit: u8 },
    /// Take the digit and all notes away.
    Clear { cell: u8 },
    /// Write down everything that is possible.
    AllNotes,
}

impl Act {
    fn code(self) -> u32 {
        let pack = |kind: u32, cell: u8, digit: u8| kind * 1000 + cell as u32 * 10 + digit as u32;
        match self {
            Act::Digit { cell, digit, tidy } => pack(1 + tidy as u32, cell, digit),
            Act::Note { cell, digit } => pack(3, cell, digit),
            Act::Clear { cell } => pack(4, cell, 0),
            Act::AllNotes => pack(5, 0, 0),
        }
    }

    fn from_code(code: u32) -> Option<Self> {
        let (kind, cell, digit) = (code / 1000, (code % 1000 / 10) as u8, (code % 10) as u8);
        if cell as usize >= CELLS || digit == 0 && kind <= 3 {
            return None;
        }
        Some(match kind {
            1 | 2 => Act::Digit { cell, digit, tidy: kind == 2 },
            3 => Act::Note { cell, digit },
            4 => Act::Clear { cell },
            5 => Act::AllNotes,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Position {
    pub grid: Grid,
    pub notes: Marks,
}

pub struct Game {
    pub given: Grid,
    pub solution: Grid,
    now: Position,
    past: Vec<Position>,
    acts: Vec<Act>,
    /// Marks that hints have ruled out. They stay true for the whole puzzle.
    ruled_out: Marks,
}

/// What a hint says.
pub enum Hint {
    /// This cell holds a wrong digit.
    Wrong(usize),
    Step(Step),
}

impl Game {
    /// None if the puzzle does not have exactly one solution.
    pub fn new(given: Grid) -> Option<Self> {
        let solution = puzzle::solution(&given)?;
        let now = Position { grid: given, notes: [0; CELLS] };
        Some(Self { given, solution, now, past: Vec::new(), acts: Vec::new(), ruled_out: [0; CELLS] })
    }

    pub fn position(&self) -> &Position {
        &self.now
    }

    pub fn is_given(&self, cell: usize) -> bool {
        self.given[cell] != 0
    }

    pub fn solved(&self) -> bool {
        self.now.grid == self.solution
    }

    pub fn full(&self) -> bool {
        !self.now.grid.contains(&0)
    }

    pub fn act_count(&self) -> usize {
        self.past.len()
    }

    /// How often a digit is on the board.
    pub fn count(&self, digit: u8) -> usize {
        self.now.grid.iter().filter(|d| **d == digit).count()
    }

    fn after(&self, act: Act) -> Position {
        let mut next = self.now;
        match act {
            Act::Digit { cell, digit, tidy } if !self.is_given(cell as usize) => {
                let cell = cell as usize;
                next.grid[cell] = digit;
                next.notes[cell] = 0;
                for other in (0..CELLS).filter(|c| tidy && sees(cell, *c)) {
                    next.notes[other] &= !(1 << digit);
                }
            }
            Act::Note { cell, digit } if self.now.grid[cell as usize] == 0 => next.notes[cell as usize] ^= 1 << digit,
            Act::Clear { cell } if !self.is_given(cell as usize) => {
                next.grid[cell as usize] = 0;
                next.notes[cell as usize] = 0;
            }
            Act::AllNotes => next.notes = logic::marks(&self.now.grid),
            _ => {}
        }
        next
    }

    /// False if nothing changes.
    pub fn act(&mut self, act: Act) -> bool {
        let next = self.after(act);
        if next == self.now || self.past.len() >= LONGEST {
            return false;
        }
        self.acts.truncate(self.past.len());
        self.acts.push(act);
        self.past.push(self.now);
        self.now = next;
        true
    }

    /// Something was done, even if it is taken back by now.
    pub fn begun(&self) -> bool {
        self.can_undo() || self.can_redo()
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.past.len() < self.acts.len()
    }

    pub fn undo(&mut self) -> bool {
        self.past.pop().map(|before| self.now = before).is_some()
    }

    pub fn redo(&mut self) -> bool {
        let Some(act) = self.acts.get(self.past.len()).copied() else { return false };
        let next = self.after(act);
        self.past.push(self.now);
        self.now = next;
        true
    }

    /// Takes back every step. Redo brings them again.
    pub fn restart(&mut self) {
        while self.undo() {}
        self.ruled_out = [0; CELLS];
    }

    /// The easiest next step. One that only rules digits out counts as done,
    /// so that the next hint goes on from there.
    pub fn hint(&mut self) -> Option<Hint> {
        if let Some(cell) = (0..CELLS).find(|c| self.now.grid[*c] != 0 && self.now.grid[*c] != self.solution[*c]) {
            return Some(Hint::Wrong(cell));
        }
        let mut open = logic::marks(&self.now.grid);
        for (mark, gone) in open.iter_mut().zip(&self.ruled_out) {
            *mark &= !gone;
        }
        let step = logic::next_step(&open, Way::Swordfish)?;
        for (cell, digits) in &step.remove {
            self.ruled_out[*cell] |= digits;
        }
        Some(Hint::Step(step))
    }

    /// Puzzle, position and acts, separated by semicolons.
    pub fn save(&self) -> String {
        let digits: String = self.given.iter().map(|d| (b'0' + d) as char).collect();
        let acts: Vec<String> = self.acts.iter().map(|act| alloc::format!("{}", act.code())).collect();
        alloc::format!("{digits};{};{}", self.past.len(), acts.join(","))
    }

    pub fn load(text: &str) -> Option<Self> {
        let mut parts = text.split(';');
        let digits = parts.next()?.as_bytes();
        if digits.len() != CELLS || !digits.iter().all(u8::is_ascii_digit) {
            return None;
        }
        let mut game = Self::new(core::array::from_fn(|n| digits[n] - b'0'))?;
        let at: usize = parts.next()?.parse().ok()?;
        for word in parts.next()?.split(',').filter(|word| !word.is_empty()) {
            if !game.act(Act::from_code(word.parse().ok()?)?) {
                return None;
            }
        }
        if at > game.past.len() {
            return None;
        }
        while game.past.len() > at {
            game.undo();
        }
        Some(game)
    }
}

/// The digits in a set of marks.
pub fn digits(marks: u16) -> impl Iterator<Item = u8> {
    (1..=9u8).filter(move |d| marks & ALL & 1 << d != 0)
}
