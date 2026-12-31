//! The steps with which people solve a Sudoku, from the simplest to the
//! hardest. They measure how difficult a puzzle is and explain a hint.
//! No drawing and no files, tests/sudoku.rs runs it on the build computer.
extern crate alloc;

use alloc::vec::Vec;

pub const CELLS: usize = 81;
/// The digit of every cell, 0 is empty.
pub type Grid = [u8; CELLS];
/// Bit 1 to 9 for every digit that a cell may still have.
pub type Marks = [u16; CELLS];

pub const ALL: u16 = 0x3fe;

pub fn row(cell: usize) -> usize {
    cell / 9
}

pub fn column(cell: usize) -> usize {
    cell % 9
}

pub fn block(cell: usize) -> usize {
    cell / 27 * 3 + cell % 9 / 3
}

/// The cells of a unit: 0 to 8 are rows, 9 to 17 columns, 18 to 26 blocks.
pub fn unit(n: usize) -> [usize; 9] {
    core::array::from_fn(|i| match n {
        0..=8 => n * 9 + i,
        9..=17 => i * 9 + n - 9,
        _ => (n - 18) / 3 * 27 + (n - 18) % 3 * 3 + i / 3 * 9 + i % 3,
    })
}

/// Whether two different cells may not hold the same digit.
pub fn sees(a: usize, b: usize) -> bool {
    a != b && (row(a) == row(b) || column(a) == column(b) || block(a) == block(b))
}

/// What the digits in the grid leave open. Filled cells have no marks.
pub fn marks(grid: &Grid) -> Marks {
    let mut used = [0u16; 27];
    for (cell, digit) in grid.iter().enumerate().filter(|(_, d)| **d != 0) {
        for unit in [row(cell), 9 + column(cell), 18 + block(cell)] {
            used[unit] |= 1 << digit;
        }
    }
    core::array::from_fn(|cell| match grid[cell] {
        0 => ALL & !(used[row(cell)] | used[9 + column(cell)] | used[18 + block(cell)]),
        _ => 0,
    })
}

/// The ways to get on, ordered by difficulty.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Debug)]
pub enum Way {
    /// The only free cell of a unit.
    LastCell,
    /// A digit has only one place in a block.
    OnlyPlaceInBlock,
    /// A digit has only one place in a row or column.
    OnlyPlaceInLine,
    /// Only one digit fits into a cell.
    OnlyDigit,
    /// All places of a digit in a block lie in one line, or the other way round.
    Pointing,
    /// Two cells of a unit share the same two digits.
    Pair,
    /// Two digits of a unit have only the same two cells.
    HiddenPair,
    /// Three cells of a unit share the same three digits.
    Triple,
    /// Three digits of a unit have only the same three cells.
    HiddenTriple,
    /// In two rows a digit is limited to the same two columns.
    XWing,
    /// Three cells with two digits each exclude a digit.
    XyWing,
    /// Like the X-Wing with three rows and columns.
    Swordfish,
}

/// One thing that follows from the marks.
#[derive(Clone, Debug)]
pub struct Step {
    pub way: Way,
    /// The unit it is about. None if several are.
    pub unit: Option<usize>,
    /// The cells that prove it.
    pub because: Vec<usize>,
    /// The digits it is about.
    pub digits: u16,
    /// The digit that is certain now.
    pub place: Option<(usize, u8)>,
    /// Marks that can go.
    pub remove: Vec<(usize, u16)>,
}

fn digits(mask: u16) -> impl Iterator<Item = u8> {
    (1..=9u8).filter(move |d| mask >> d & 1 == 1)
}

fn find(way: Way, marks: &Marks) -> Option<Step> {
    match way {
        Way::LastCell => (0..27).find_map(|n| {
            let mut free = unit(n).into_iter().filter(|c| marks[*c] != 0);
            let cell = free.next().filter(|_| free.next().is_none())?;
            Some(certain(way, Some(n), cell, digits(marks[cell]).next()?))
        }),
        Way::OnlyPlaceInBlock => only_place(way, marks, 18..27),
        Way::OnlyPlaceInLine => only_place(way, marks, 0..18),
        Way::OnlyDigit => (0..CELLS)
            .find(|c| marks[*c].count_ones() == 1)
            .map(|cell| certain(way, None, cell, marks[cell].trailing_zeros() as u8)),
        Way::Pointing => pointing(marks),
        Way::Pair => together(way, marks, 2),
        Way::HiddenPair => hidden(way, marks, 2),
        Way::Triple => together(way, marks, 3),
        Way::HiddenTriple => hidden(way, marks, 3),
        Way::XWing => fish(way, marks, 2),
        Way::Swordfish => fish(way, marks, 3),
        Way::XyWing => xy_wing(marks),
    }
}

fn certain(way: Way, unit: Option<usize>, cell: usize, digit: u8) -> Step {
    Step { way, unit, because: Vec::new(), digits: 1 << digit, place: Some((cell, digit)), remove: Vec::new() }
}

/// None if nothing would change.
fn removal(way: Way, unit: Option<usize>, because: Vec<usize>, digits: u16, remove: Vec<(usize, u16)>) -> Option<Step> {
    (!remove.is_empty()).then_some(Step { way, unit, because, digits, place: None, remove })
}

fn only_place(way: Way, marks: &Marks, units: core::ops::Range<usize>) -> Option<Step> {
    for digit in 1..=9u8 {
        for n in units.clone() {
            let mut places = unit(n).into_iter().filter(|c| marks[*c] >> digit & 1 == 1);
            if let Some(cell) = places.next().filter(|_| places.next().is_none()) {
                return Some(certain(way, Some(n), cell, digit));
            }
        }
    }
    None
}

fn pointing(marks: &Marks) -> Option<Step> {
    for digit in 1..=9u8 {
        let bit = 1 << digit;
        for n in 0..27 {
            let places: Vec<usize> = unit(n).into_iter().filter(|c| marks[*c] & bit != 0).collect();
            let Some(&first) = places.first().filter(|_| places.len() > 1) else { continue };
            let others = if n < 18 { [Some(18 + block(first)), None] } else { [Some(row(first)), Some(9 + column(first))] };
            for other in others.into_iter().flatten() {
                let cells = unit(other);
                if !places.iter().all(|c| cells.contains(c)) {
                    continue;
                }
                let remove = cells.into_iter().filter(|c| marks[*c] & bit != 0 && !places.contains(c)).map(|c| (c, bit)).collect();
                if let Some(step) = removal(Way::Pointing, Some(n), places.clone(), bit, remove) {
                    return Some(step);
                }
            }
        }
    }
    None
}

/// Calls `visit` with every choice of `size` out of `from`, until it finds something.
fn choices<T: Copy, R>(from: &[T], size: usize, chosen: &mut Vec<T>, visit: &mut impl FnMut(&[T]) -> Option<R>) -> Option<R> {
    if size == 0 {
        return visit(chosen);
    }
    for (n, item) in from.iter().enumerate() {
        chosen.push(*item);
        let found = choices(&from[n + 1..], size - 1, chosen, visit);
        chosen.pop();
        if found.is_some() {
            return found;
        }
    }
    None
}

/// `size` cells of a unit have only `size` digits between them.
fn together(way: Way, marks: &Marks, size: usize) -> Option<Step> {
    (0..27).find_map(|n| {
        let cells = unit(n);
        let small: Vec<usize> = cells.into_iter().filter(|c| (2..=size as u32).contains(&marks[*c].count_ones())).collect();
        choices(&small, size, &mut Vec::new(), &mut |chosen| {
            let all = chosen.iter().fold(0, |all, c| all | marks[*c]);
            if all.count_ones() as usize != size {
                return None;
            }
            let remove = cells.into_iter().filter(|c| !chosen.contains(c) && marks[*c] & all != 0).map(|c| (c, marks[c] & all)).collect();
            removal(way, Some(n), chosen.to_vec(), all, remove)
        })
    })
}

/// `size` digits of a unit have only `size` cells between them.
fn hidden(way: Way, marks: &Marks, size: usize) -> Option<Step> {
    (0..27).find_map(|n| {
        let cells = unit(n);
        let places = |bit: u16| cells.iter().enumerate().filter(|(_, c)| marks[**c] & bit != 0).fold(0u16, |all, (i, _)| all | 1 << i);
        let rare: Vec<(u16, u16)> = (1..=9)
            .map(|d| (1 << d, places(1 << d)))
            .filter(|(_, places)| (2..=size as u32).contains(&places.count_ones()))
            .collect();
        choices(&rare, size, &mut Vec::new(), &mut |chosen| {
            let (all, where_) = chosen.iter().fold((0, 0), |sum, one| (sum.0 | one.0, sum.1 | one.1));
            if where_.count_ones() as usize != size {
                return None;
            }
            let because: Vec<usize> = (0..9).filter(|i| where_ >> i & 1 == 1).map(|i| cells[i]).collect();
            let remove = because.iter().filter(|c| marks[**c] & !all != 0).map(|c| (*c, marks[*c] & !all)).collect();
            removal(way, Some(n), because, all, remove)
        })
    })
}

/// In `size` lines a digit is limited to the same `size` crossing lines.
fn fish(way: Way, marks: &Marks, size: usize) -> Option<Step> {
    for digit in 1..=9u8 {
        let bit = 1 << digit;
        for across in [0usize, 9] {
            let line = |n: usize| unit(across + n);
            let lines: Vec<(usize, u16)> = (0..9)
                .map(|n| (n, line(n).iter().enumerate().filter(|(_, c)| marks[**c] & bit != 0).fold(0u16, |all, (i, _)| all | 1 << i)))
                .filter(|(_, places)| (2..=size as u32).contains(&places.count_ones()))
                .collect();
            let found = choices(&lines, size, &mut Vec::new(), &mut |chosen| {
                let crossing = chosen.iter().fold(0, |all, one| all | one.1);
                if crossing.count_ones() as usize != size {
                    return None;
                }
                let in_line = |n: usize| chosen.iter().any(|one| one.0 == n);
                let (mut because, mut remove) = (Vec::new(), Vec::new());
                for n in 0..9 {
                    for i in (0..9).filter(|i| crossing >> i & 1 == 1) {
                        let cell = line(n)[i];
                        match marks[cell] & bit != 0 {
                            true if in_line(n) => because.push(cell),
                            true => remove.push((cell, bit)),
                            false => {}
                        }
                    }
                }
                removal(way, None, because, bit, remove)
            });
            if found.is_some() {
                return found;
            }
        }
    }
    None
}

fn xy_wing(marks: &Marks) -> Option<Step> {
    let two = |c: &usize| marks[*c].count_ones() == 2;
    for middle in (0..CELLS).filter(two) {
        let wings: Vec<usize> = (0..CELLS)
            .filter(two)
            .filter(|c| sees(middle, *c) && (marks[*c] & marks[middle]).count_ones() == 1)
            .collect();
        for (n, a) in wings.iter().copied().enumerate() {
            for b in wings[n + 1..].iter().copied() {
                let shared = marks[a] & marks[b];
                if shared.count_ones() != 1 || shared & marks[middle] != 0 || (marks[a] | marks[b]) & marks[middle] != marks[middle] {
                    continue;
                }
                let remove = (0..CELLS).filter(|c| marks[*c] & shared != 0 && sees(*c, a) && sees(*c, b)).map(|c| (c, shared)).collect();
                let step = removal(Way::XyWing, None, alloc::vec![middle, a, b], shared, remove);
                if step.is_some() {
                    return step;
                }
            }
        }
    }
    None
}

const WAYS: [Way; 12] = [
    Way::LastCell, Way::OnlyPlaceInBlock, Way::OnlyPlaceInLine, Way::OnlyDigit, Way::Pointing, Way::Pair,
    Way::HiddenPair, Way::Triple, Way::HiddenTriple, Way::XWing, Way::XyWing, Way::Swordfish,
];

/// The easiest step, but none that is harder than `limit`.
pub fn next_step(marks: &Marks, limit: Way) -> Option<Step> {
    WAYS.into_iter().filter(|way| *way <= limit).find_map(|way| find(way, marks))
}

/// Enter a digit and take it from the marks of the cells that see it.
pub fn place(grid: &mut Grid, marks: &mut Marks, cell: usize, digit: u8) {
    grid[cell] = digit;
    marks[cell] = 0;
    for other in (0..CELLS).filter(|c| sees(cell, *c)) {
        marks[other] &= !(1 << digit);
    }
}

pub fn apply(grid: &mut Grid, marks: &mut Marks, step: &Step) {
    for (cell, digits) in &step.remove {
        marks[*cell] &= !digits;
    }
    if let Some((cell, digit)) = step.place {
        place(grid, marks, cell, digit);
    }
}

/// The hardest step a puzzle needs. None if the steps up to `limit` do not solve it.
pub fn hardest(puzzle: &Grid, limit: Way) -> Option<Way> {
    let (mut grid, mut open) = (*puzzle, marks(puzzle));
    let mut hardest = Way::LastCell;
    while grid.contains(&0) {
        let step = next_step(&open, limit)?;
        hardest = hardest.max(step.way);
        apply(&mut grid, &mut open, &step);
    }
    Some(hardest)
}
