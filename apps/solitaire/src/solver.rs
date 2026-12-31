//! Finds a way to win a game. It knows the hidden cards and stops after a
//! fixed amount of work, so "none" means "not found", not "impossible".
extern crate alloc;

use alloc::{vec, vec::Vec};

use super::game::{is_red, rank, suit, Card, Move, Pile, Table, COLUMNS, DRAW, TURN_OVER};

/// Positions to look at before giving up on a deal.
pub const EFFORT: u32 = 30_000;
/// Moves in a row, drawing not counted. Bounds the memory for the way back.
const DEEPEST: usize = 220;

/// Positions that were already looked at.
struct Seen {
    slots: Vec<u64>,
    mask: usize,
}

impl Seen {
    fn new(effort: u32) -> Self {
        let size = (effort as usize * 2).next_power_of_two();
        Self { slots: vec![0; size], mask: size - 1 }
    }

    /// True for a new position.
    fn add(&mut self, key: u64) -> bool {
        let key = key.max(1);
        let mut at = key as usize & self.mask;
        loop {
            match self.slots[at] {
                0 => break,
                found if found == key => return false,
                _ => at = (at + 1) & self.mask,
            }
        }
        self.slots[at] = key;
        true
    }
}

/// The columns in any order are the same position.
fn key(table: &Table) -> u64 {
    let mix = |hash: u64, n: u8| (hash ^ (n as u64 + 1)).wrapping_mul(0x0000_0100_0000_01b3).rotate_left(23);
    let mut columns = 0u64;
    for n in 0..COLUMNS {
        let hash = table.column(n).iter().fold(mix(0xcbf2_9ce4_8422_2325, table.hidden(n) as u8), |hash, card| mix(hash, *card));
        columns = columns.wrapping_add((hash ^ hash >> 29).wrapping_mul(0x9e37_79b9_7f4a_7c15));
    }
    let talon = table.waste().iter().chain(table.stock()).fold(columns, |hash, card| mix(hash, *card));
    let place = if table.draw_count == 1 { 0 } else { table.waste().len() as u8 };
    let hash = mix(talon, place);
    (hash ^ hash >> 31).wrapping_mul(0xbf58_476d_1ce4_e5b9)
}

/// A move, how often to draw before it, and whether the stock turns over first.
#[derive(Clone, Copy)]
struct Step {
    draws: u8,
    then: Move,
    value: i32,
}

fn draw(table: &mut Table, mut visit: impl FnMut(Move)) {
    let m = if table.stock().is_empty() { TURN_OVER } else { DRAW };
    table.apply(m);
    visit(m);
}

/// How good it is to bring this card into a column from the stock.
fn wanted(table: &Table, card: Card) -> i32 {
    // The card is a place for a run that covers hidden cards.
    let helps = (0..COLUMNS).any(|n| {
        let first = table.column(n).get(table.hidden(n));
        table.hidden(n) > 0 && first.is_some_and(|f| is_red(*f) != is_red(card) && rank(*f) + 1 == rank(card))
    });
    if helps { 30 } else { 4 }
}

fn steps(table: &Table, out: &mut Vec<Step>) {
    out.clear();
    let columns = || (0..COLUMNS as u8).map(Pile::Column);
    // A card that nobody needs any more goes away at once, without a choice.
    for m in columns().filter_map(|from| table.put_away(from)) {
        let Pile::Column(n) = m.from else { continue };
        let safe = table.column(n as usize).last().is_some_and(|c| table.is_safe(*c));
        if safe {
            out.clear();
            out.push(Step { draws: 0, then: m, value: 0 });
            return;
        }
        let turns = table.hidden(n as usize) > 0 && table.column(n as usize).len() == table.hidden(n as usize) + 1;
        out.push(Step { draws: 0, then: m, value: if turns { 60 } else { 20 } });
    }
    for n in 0..COLUMNS {
        let (column, hidden) = (table.column(n), table.hidden(n));
        for start in hidden..column.len() {
            let whole = start == hidden;
            // Part of a run only moves if the card below it can go away then.
            if !whole && rank(column[start - 1]) != table.home[suit(column[start - 1])] {
                continue;
            }
            // A king at the bottom gains nothing.
            if whole && hidden == 0 && rank(column[start]) == 12 {
                continue;
            }
            for to in columns() {
                let m = Move::new(Pile::Column(n as u8), to, (column.len() - start) as u8);
                if table.allows(m) {
                    let value = if whole && hidden > 0 { 50 + hidden as i32 } else if whole { 8 } else { 12 };
                    out.push(Step { draws: 0, then: m, value });
                    if rank(column[start]) == 12 {
                        break; // One empty column is as good as the other.
                    }
                }
            }
        }
    }
    let mut ahead = *table;
    let talon = table.waste().len() + table.stock().len();
    let mut met = 0u64;
    for draws in 0..=(2 * talon / table.draw_count as usize + 2) as u8 {
        if let Some(card) = ahead.waste().last().copied().filter(|c| met >> c & 1 == 0) {
            met |= 1 << card;
            if let Some(m) = ahead.put_away(Pile::Waste) {
                let safe = ahead.is_safe(card);
                out.push(Step { draws, then: m, value: if safe && table.draw_count == 1 { 70 } else { 25 } });
            }
            for to in columns() {
                let m = Move::new(Pile::Waste, to, 1);
                if ahead.allows(m) {
                    out.push(Step { draws, then: m, value: wanted(table, card) - draws as i32 / 8 });
                    if rank(card) == 12 {
                        break;
                    }
                }
            }
        }
        if talon == 0 {
            break;
        }
        draw(&mut ahead, |_| {});
    }
    for s in 0..4u8 {
        for to in columns() {
            let m = Move::new(Pile::Foundation(s), to, 1);
            if table.home[s as usize] > 1 && table.allows(m) {
                out.push(Step { draws: 0, then: m, value: -20 });
            }
        }
    }
    if table.open() {
        // Nothing is left to turn up: putting cards away leads straight to the end.
        for step in out.iter_mut().filter(|step| matches!(step.then.to, Pile::Foundation(_))) {
            step.value += 100 - rank_of(table, step) as i32;
        }
    }
    // The last one is tried first.
    out.sort_by_key(|step| step.value);
}

/// How far the suit is that this step puts a card on.
fn rank_of(table: &Table, step: &Step) -> u8 {
    match step.then.to {
        Pile::Foundation(s) => table.home[s as usize],
        _ => 0,
    }
}

/// The moves from here to the end, or None if `effort` positions do not reach it.
/// `stop` ends the search early.
pub fn solve(start: &Table, effort: u32, stop: impl Fn() -> bool) -> Option<Vec<Move>> {
    let mut seen = Seen::new(effort);
    // Per level: the position, the steps still to try and the one that is tried.
    let mut levels: Vec<(Table, Vec<Step>, Step)> = Vec::new();
    let mut first = Vec::new();
    steps(start, &mut first);
    seen.add(key(start));
    let none = Step { draws: 0, then: DRAW, value: 0 };
    levels.push((*start, first, none));
    let mut left = effort;
    if start.won() {
        return Some(Vec::new());
    }
    while let Some((table, open, current)) = levels.last_mut() {
        let Some(step) = open.pop() else {
            levels.pop();
            continue;
        };
        *current = step;
        let mut next = *table;
        for _ in 0..step.draws {
            draw(&mut next, |_| {});
        }
        next.apply(step.then);
        if next.won() {
            return Some(way(&levels));
        }
        // The depth comes first: only counted positions may fill the table.
        if levels.len() >= DEEPEST || !seen.add(key(&next)) {
            continue;
        }
        left -= 1;
        if left == 0 || left % 256 == 0 && stop() {
            return None;
        }
        let mut open = Vec::new();
        steps(&next, &mut open);
        levels.push((next, open, none));
    }
    None
}

fn way(levels: &[(Table, Vec<Step>, Step)]) -> Vec<Move> {
    let mut moves = Vec::new();
    for (table, _, step) in levels {
        let mut table = *table;
        for _ in 0..step.draws {
            draw(&mut table, |m| moves.push(m));
        }
        moves.push(step.then);
    }
    moves
}
