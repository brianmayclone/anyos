//! The rules of Klondike: the table, the moves, points and unlimited undo.
//! No drawing and no files, so that tests/solitaire.rs runs it on the build
//! computer. A saved game is the order of the cards and the list of moves.
extern crate alloc;

use alloc::{string::String, vec::Vec};

pub const CARDS: usize = 52;
pub const COLUMNS: usize = 7;
/// Six hidden cards and a run from king to ace.
const TALLEST: usize = 19;
const STOCK: usize = 24;
/// More moves than anybody makes in one game. A saved file cannot ask for more.
const LONGEST: usize = 20_000;

/// 0 to 51: thirteen cards each of clubs, diamonds, hearts and spades.
pub type Card = u8;

pub fn suit(card: Card) -> usize {
    card as usize / 13
}

/// 0 is the ace, 12 the king.
pub fn rank(card: Card) -> u8 {
    card % 13
}

pub fn is_red(card: Card) -> bool {
    matches!(suit(card), 1 | 2)
}

/// Whether `card` may lie on `below` in a column.
fn follows(card: Card, below: Card) -> bool {
    is_red(card) != is_red(below) && rank(card) + 1 == rank(below)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Pile {
    Stock,
    Waste,
    Foundation(u8),
    Column(u8),
}

/// `Stock` to `Waste` draws, `Waste` to `Stock` turns the pile over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Move {
    pub from: Pile,
    pub to: Pile,
    pub count: u8,
}

pub const DRAW: Move = Move { from: Pile::Stock, to: Pile::Waste, count: 1 };
pub const TURN_OVER: Move = Move { from: Pile::Waste, to: Pile::Stock, count: 1 };

impl Move {
    pub fn new(from: Pile, to: Pile, count: u8) -> Self {
        Self { from, to, count }
    }

    /// One number for the saved game.
    pub fn code(self) -> u32 {
        self.count as u32 * 10_000 + number(self.from) * 100 + number(self.to)
    }

    pub fn from_code(code: u32) -> Option<Self> {
        let count = u8::try_from(code / 10_000).ok()?;
        Some(Self { from: pile(code / 100 % 100)?, to: pile(code % 100)?, count })
    }
}

fn number(pile: Pile) -> u32 {
    match pile {
        Pile::Stock => 0,
        Pile::Waste => 1,
        Pile::Foundation(n) => 10 + n as u32,
        Pile::Column(n) => 20 + n as u32,
    }
}

fn pile(number: u32) -> Option<Pile> {
    Some(match number {
        0 => Pile::Stock,
        1 => Pile::Waste,
        10..=13 => Pile::Foundation(number as u8 - 10),
        20..=26 => Pile::Column(number as u8 - 20),
        _ => return None,
    })
}

/// Where every card lies. Small enough to keep one for every move.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Table {
    cards: [[Card; TALLEST]; COLUMNS],
    height: [u8; COLUMNS],
    hidden: [u8; COLUMNS],
    /// How many cards of a suit are put away, from the ace on.
    pub home: [u8; 4],
    /// Stock and waste in one row: the first `drawn` cards are the waste.
    talon: [Card; STOCK],
    talon_len: u8,
    drawn: u8,
    pub draw_count: u8,
}

impl Table {
    pub fn deal(order: &[Card; CARDS], draw_count: u8) -> Self {
        let mut table = Self {
            cards: [[0; TALLEST]; COLUMNS],
            height: [0; COLUMNS],
            hidden: [0; COLUMNS],
            home: [0; 4],
            talon: [0; STOCK],
            talon_len: STOCK as u8,
            drawn: 0,
            draw_count: if draw_count == 3 { 3 } else { 1 },
        };
        let mut next = order.iter().copied();
        for column in 0..COLUMNS {
            for row in 0..=column {
                table.cards[column][row] = next.next().unwrap_or(0);
            }
            table.height[column] = column as u8 + 1;
            table.hidden[column] = column as u8;
        }
        for (place, card) in table.talon.iter_mut().zip(next) {
            *place = card;
        }
        table
    }

    pub fn column(&self, n: usize) -> &[Card] {
        &self.cards[n][..self.height[n] as usize]
    }

    /// How many cards of the column lie face down.
    pub fn hidden(&self, n: usize) -> usize {
        self.hidden[n] as usize
    }

    pub fn waste(&self) -> &[Card] {
        &self.talon[..self.drawn as usize]
    }

    /// The next card to draw is the first.
    pub fn stock(&self) -> &[Card] {
        &self.talon[self.drawn as usize..self.talon_len as usize]
    }

    pub fn won(&self) -> bool {
        self.home == [13; 4]
    }

    /// No card lies face down in a column.
    pub fn open(&self) -> bool {
        self.hidden == [0; COLUMNS]
    }

    /// The cards that `count` cards of a pile are, the lowest first.
    pub fn taken(&self, from: Pile, count: usize) -> Option<&[Card]> {
        match from {
            Pile::Waste if count == 1 => self.waste().last().map(core::slice::from_ref),
            Pile::Column(n) => {
                let column = self.column(n as usize);
                let start = column.len().checked_sub(count)?;
                (count > 0 && start >= self.hidden(n as usize)).then(|| &column[start..])
            }
            _ => None,
        }
    }

    pub fn allows(&self, m: Move) -> bool {
        match (m.from, m.to) {
            (Pile::Stock, Pile::Waste) => m.count == 1 && !self.stock().is_empty(),
            (Pile::Waste, Pile::Stock) => m.count == 1 && self.stock().is_empty() && self.drawn > 0,
            (Pile::Foundation(s), Pile::Column(to)) => {
                let put_away = self.home[s as usize];
                m.count == 1 && put_away > 0 && self.fits(s * 13 + put_away - 1, to as usize)
            }
            (from, Pile::Foundation(s)) => self
                .taken(from, m.count as usize)
                .is_some_and(|c| c.len() == 1 && suit(c[0]) == s as usize && rank(c[0]) == self.home[s as usize]),
            (from, Pile::Column(to)) => from != m.to && self.taken(from, m.count as usize).is_some_and(|c| self.fits(c[0], to as usize)),
            _ => false,
        }
    }

    fn fits(&self, card: Card, column: usize) -> bool {
        match self.column(column).last() {
            Some(&below) => follows(card, below),
            None => rank(card) == 12,
        }
    }

    /// Returns whether a hidden card was turned up. The move has to be allowed.
    pub fn apply(&mut self, m: Move) -> bool {
        let mut moved = [0; 13];
        let count = m.count as usize;
        match m.from {
            Pile::Stock => {
                self.drawn = (self.drawn + self.draw_count).min(self.talon_len);
                return false;
            }
            Pile::Waste if m.to == Pile::Stock => {
                self.drawn = 0;
                return false;
            }
            Pile::Waste => {
                let at = self.drawn as usize - 1;
                moved[0] = self.talon[at];
                self.talon.copy_within(at + 1.., at);
                self.talon[STOCK - 1] = 0;
                self.talon_len -= 1;
                self.drawn -= 1;
            }
            Pile::Foundation(s) => {
                self.home[s as usize] -= 1;
                moved[0] = s * 13 + self.home[s as usize];
            }
            Pile::Column(n) => {
                let n = n as usize;
                let start = self.height[n] as usize - count;
                moved[..count].copy_from_slice(&self.cards[n][start..start + count]);
                self.cards[n][start..start + count].fill(0);
                self.height[n] = start as u8;
            }
        }
        match m.to {
            Pile::Foundation(s) => self.home[s as usize] += 1,
            Pile::Column(n) => {
                let n = n as usize;
                let start = self.height[n] as usize;
                self.cards[n][start..start + count].copy_from_slice(&moved[..count]);
                self.height[n] += m.count;
            }
            _ => {}
        }
        if let Pile::Column(n) = m.from {
            let n = n as usize;
            if self.hidden[n] > 0 && self.hidden[n] == self.height[n] {
                self.hidden[n] -= 1;
                return true;
            }
        }
        false
    }

    /// The foundation move for the top card of a pile.
    pub fn put_away(&self, from: Pile) -> Option<Move> {
        let card = *self.taken(from, 1)?.first()?;
        Some(Move::new(from, Pile::Foundation(suit(card) as u8), 1)).filter(|m| self.allows(*m))
    }

    /// A move that brings the game forward and needs no knowledge of hidden
    /// cards. None if neither the table nor any card of the stock helps.
    pub fn hint(&self) -> Option<Move> {
        if let Some(m) = self.useful() {
            return Some(m);
        }
        // Look through the stock once, as a player would.
        let mut ahead = *self;
        for _ in 0..=2 * STOCK {
            let m = if ahead.stock().is_empty() { TURN_OVER } else { DRAW };
            if !ahead.allows(m) {
                return None;
            }
            ahead.apply(m);
            if ahead.useful().is_some() {
                return Some(if self.stock().is_empty() { TURN_OVER } else { DRAW });
            }
        }
        None
    }

    fn useful(&self) -> Option<Move> {
        let columns = || (0..COLUMNS as u8).map(Pile::Column);
        let safe = |m: &Move| {
            let card = self.taken(m.from, 1).map_or(0, |c| c[0]);
            self.is_safe(card)
        };
        let away = |from| self.put_away(from);
        if let Some(m) = columns().chain([Pile::Waste]).filter_map(away).find(safe) {
            return Some(m);
        }
        // Turn up a hidden card, the longest pile first.
        let mut best: Option<(usize, Move)> = None;
        for n in 0..COLUMNS {
            let (hidden, run) = (self.hidden(n), self.column(n).len() - self.hidden(n));
            if hidden == 0 || run == 0 {
                continue;
            }
            for to in columns() {
                let m = Move::new(Pile::Column(n as u8), to, run as u8);
                if self.allows(m) && best.is_none_or(|(most, _)| hidden > most) {
                    best = Some((hidden, m));
                }
            }
        }
        if let Some((_, m)) = best {
            return Some(m);
        }
        if let Some(m) = columns().chain([Pile::Waste]).find_map(away) {
            return Some(m);
        }
        if let Some(m) = columns().map(|to| Move::new(Pile::Waste, to, 1)).find(|m| self.allows(*m)) {
            return Some(m);
        }
        // Clear a column if a king waits for it.
        let king_waits = self.waste().last().is_some_and(|c| rank(*c) == 12)
            || (0..COLUMNS).any(|n| self.hidden(n) > 0 && self.column(n).get(self.hidden(n)).is_some_and(|c| rank(*c) == 12));
        for n in (0..COLUMNS).filter(|n| king_waits && self.hidden(*n) == 0 && self.height[*n] > 0) {
            for to in columns().filter(|to| matches!(to, Pile::Column(t) if self.height[*t as usize] > 0)) {
                let m = Move::new(Pile::Column(n as u8), to, self.height[n]);
                if self.allows(m) {
                    return Some(m);
                }
            }
        }
        // Take a part of a run away if the card below it can be put away then.
        for n in 0..COLUMNS {
            let column = self.column(n);
            for start in self.hidden(n) + 1..column.len() {
                let below = column[start - 1];
                if rank(below) != self.home[suit(below)] {
                    continue;
                }
                for to in columns() {
                    let m = Move::new(Pile::Column(n as u8), to, (column.len() - start) as u8);
                    if self.allows(m) {
                        return Some(m);
                    }
                }
            }
        }
        None
    }

    /// No card that could still need this one as a place is in play.
    pub fn is_safe(&self, card: Card) -> bool {
        let others = if is_red(card) { [0, 3] } else { [1, 2] };
        others.iter().all(|s| self.home[*s] >= rank(card))
    }
}

#[derive(Clone, Copy)]
struct Moment {
    table: Table,
    points: i32,
    turned_over: u16,
}

/// A game from the deal on, with every step to take back.
pub struct Game {
    pub order: [Card; CARDS],
    now: Moment,
    past: Vec<Moment>,
    /// The moves that led here, then those that were taken back.
    moves: Vec<Move>,
}

impl Game {
    pub fn new(order: [Card; CARDS], draw_count: u8) -> Self {
        let table = Table::deal(&order, draw_count);
        Self { order, now: Moment { table, points: 0, turned_over: 0 }, past: Vec::new(), moves: Vec::new() }
    }

    pub fn table(&self) -> &Table {
        &self.now.table
    }

    pub fn points(&self) -> i32 {
        self.now.points
    }

    pub fn move_count(&self) -> usize {
        self.past.len()
    }

    pub fn play(&mut self, m: Move) -> bool {
        if self.past.len() >= LONGEST || !self.now.table.allows(m) {
            return false;
        }
        self.moves.truncate(self.past.len());
        self.moves.push(m);
        self.step(m);
        true
    }

    fn step(&mut self, m: Move) {
        self.past.push(self.now);
        let turned_up = self.now.table.apply(m);
        let mut points = match (m.from, m.to) {
            (Pile::Waste, Pile::Stock) => {
                self.now.turned_over = self.now.turned_over.saturating_add(1);
                match self.now.table.draw_count {
                    1 => -100,
                    _ if self.now.turned_over > 3 => -20,
                    _ => 0,
                }
            }
            (_, Pile::Foundation(_)) => 10,
            (Pile::Waste, Pile::Column(_)) => 5,
            (Pile::Foundation(_), _) => -15,
            _ => 0,
        };
        if turned_up {
            points += 5;
        }
        self.now.points = (self.now.points + points).max(0);
    }

    /// Something was done, even if it is taken back by now.
    pub fn begun(&self) -> bool {
        self.can_undo() || self.can_redo()
    }

    pub fn can_undo(&self) -> bool {
        !self.past.is_empty()
    }

    pub fn can_redo(&self) -> bool {
        self.past.len() < self.moves.len()
    }

    pub fn undo(&mut self) -> bool {
        self.past.pop().map(|before| self.now = before).is_some()
    }

    pub fn redo(&mut self) -> bool {
        let next = self.moves.get(self.past.len()).copied();
        next.map(|m| self.step(m)).is_some()
    }

    /// Takes back every move. Redo brings them again.
    pub fn restart(&mut self) {
        while self.undo() {}
    }

    /// Order, cards to draw, position and moves, separated by semicolons.
    pub fn save(&self) -> String {
        let list = |numbers: &mut dyn Iterator<Item = u32>| {
            let words: Vec<String> = numbers.map(|n| alloc::format!("{n}")).collect();
            words.join(",")
        };
        alloc::format!(
            "{};{};{};{}",
            list(&mut self.order.iter().map(|c| *c as u32)),
            self.now.table.draw_count,
            self.past.len(),
            list(&mut self.moves.iter().map(|m| m.code())),
        )
    }

    /// None if the text is no game. Every move has to follow the rules.
    pub fn load(text: &str) -> Option<Self> {
        let mut parts = text.split(';');
        let mut order = [0; CARDS];
        let mut seen = 0u64;
        let mut cards = parts.next()?.split(',');
        for place in &mut order {
            let card: u8 = cards.next()?.parse().ok().filter(|c| (*c as usize) < CARDS)?;
            seen |= 1 << card;
            *place = card;
        }
        if seen != (1 << CARDS) - 1 || cards.next().is_some() {
            return None;
        }
        let draw_count = parts.next()?.parse().ok().filter(|n| matches!(n, 1 | 3))?;
        let at: usize = parts.next()?.parse().ok()?;
        let mut game = Self::new(order, draw_count);
        for word in parts.next()?.split(',').filter(|word| !word.is_empty()) {
            if !game.play(Move::from_code(word.parse().ok()?)?) {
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

/// Shuffled with a generator that gives the same deal for the same number.
pub fn shuffled(seed: u64) -> [Card; CARDS] {
    let mut order: [Card; CARDS] = core::array::from_fn(|n| n as u8);
    let mut state = seed;
    for n in (1..CARDS).rev() {
        state = state.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        order.swap(n, ((z ^ (z >> 31)) % (n as u64 + 1)) as usize);
    }
    order
}
