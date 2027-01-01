//! Makes puzzles with exactly one solution for a level. The level is the
//! hardest step that a puzzle needs, not the number of given digits.

use super::logic::{hardest, marks, Grid, Way, CELLS};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Level {
    Easy,
    Medium,
    Hard,
    Expert,
}

pub const LEVELS: [Level; 4] = [Level::Easy, Level::Medium, Level::Hard, Level::Expert];

impl Level {
    /// The easiest and the hardest step that makes a puzzle belong to the level.
    pub fn ways(self) -> (Way, Way) {
        match self {
            Level::Easy => (Way::LastCell, Way::OnlyPlaceInBlock),
            Level::Medium => (Way::OnlyPlaceInLine, Way::OnlyDigit),
            Level::Hard => (Way::Pointing, Way::HiddenPair),
            Level::Expert => (Way::Triple, Way::Swordfish),
        }
    }

    /// Easy puzzles keep some more digits, so that there is always a next step in sight.
    fn fewest(self) -> usize {
        match self {
            Level::Easy => 34,
            Level::Medium => 28,
            _ => 22,
        }
    }
}

pub struct Random(pub u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    fn shuffle<T>(&mut self, items: &mut [T]) {
        for n in (1..items.len()).rev() {
            items.swap(n, (self.next() % (n as u64 + 1)) as usize);
        }
    }
}

/// Counts solutions up to `most` and keeps the first one in `found`.
struct Search {
    rows: [u16; 9],
    columns: [u16; 9],
    blocks: [u16; 9],
    grid: Grid,
    found: Grid,
    count: usize,
    most: usize,
}

impl Search {
    fn run(&mut self, random: &mut Option<&mut Random>) {
        // The cell with the fewest possible digits.
        let mut best = (10, 0, 0u16);
        for cell in (0..CELLS).filter(|c| self.grid[*c] == 0) {
            let free = 0x3fe & !(self.rows[cell / 9] | self.columns[cell % 9] | self.blocks[super::logic::block(cell)]);
            let n = free.count_ones();
            if n < best.0 {
                best = (n, cell, free);
                if n < 2 {
                    break;
                }
            }
        }
        let (n, cell, free) = best;
        if n == 10 {
            if self.count == 0 {
                self.found = self.grid;
            }
            self.count += 1;
            return;
        }
        let mut order: [u8; 9] = core::array::from_fn(|n| n as u8 + 1);
        if let Some(random) = random {
            random.shuffle(&mut order);
        }
        for digit in order.into_iter().filter(|d| free >> d & 1 == 1) {
            self.set(cell, digit, true);
            self.run(random);
            self.set(cell, digit, false);
            if self.count >= self.most {
                return;
            }
        }
    }

    fn set(&mut self, cell: usize, digit: u8, on: bool) {
        self.grid[cell] = if on { digit } else { 0 };
        for unit in [&mut self.rows[cell / 9], &mut self.columns[cell % 9], &mut self.blocks[super::logic::block(cell)]] {
            *unit ^= 1 << digit;
        }
    }
}

fn search(grid: &Grid, most: usize, mut random: Option<&mut Random>) -> (usize, Grid) {
    let mut search = Search { rows: [0; 9], columns: [0; 9], blocks: [0; 9], grid: [0; CELLS], found: [0; CELLS], count: 0, most };
    for (cell, digit) in grid.iter().enumerate().filter(|(_, d)| **d != 0) {
        let units = search.rows[cell / 9] | search.columns[cell % 9] | search.blocks[super::logic::block(cell)];
        if *digit > 9 || units >> digit & 1 == 1 {
            return (0, *grid);
        }
        search.set(cell, *digit, true);
    }
    search.run(&mut random);
    (search.count, search.found)
}

/// The solution, if there is exactly one.
pub fn solution(puzzle: &Grid) -> Option<Grid> {
    let (count, found) = search(puzzle, 2, None);
    (count == 1).then_some(found)
}

/// A puzzle of the level and its solution. `stop` ends the search with None.
pub fn make(level: Level, random: &mut Random, stop: impl Fn() -> bool) -> Option<(Grid, Grid)> {
    let (from, to) = level.ways();
    loop {
        let (_, full) = search(&[0; CELLS], 1, Some(random));
        let mut puzzle = full;
        let mut cells: [usize; 41] = core::array::from_fn(|n| n);
        random.shuffle(&mut cells);
        let mut given = CELLS;
        for cell in cells {
            if stop() {
                return None;
            }
            if given <= level.fewest() {
                break;
            }
            // The pattern looks the same when it is turned by half.
            let before = puzzle;
            puzzle[cell] = 0;
            puzzle[CELLS - 1 - cell] = 0;
            // The steps never guess, so what they solve has only one solution.
            if hardest(&puzzle, to).is_none() {
                puzzle = before;
            } else {
                given = puzzle.iter().filter(|d| **d != 0).count();
            }
        }
        if hardest(&puzzle, to).is_some_and(|way| way >= from) && solution(&puzzle) == Some(full) {
            return Some((puzzle, full));
        }
    }
}

/// Cells whose digit appears twice in a row, column or block.
pub fn conflicts(grid: &Grid) -> [bool; CELLS] {
    core::array::from_fn(|a| grid[a] != 0 && (0..CELLS).any(|b| grid[a] == grid[b] && super::logic::sees(a, b)))
}

/// Whether the marks of an unsolved grid leave every cell a digit.
pub fn possible(grid: &Grid) -> bool {
    marks(grid).iter().zip(grid).all(|(m, d)| *d != 0 || *m != 0)
}
