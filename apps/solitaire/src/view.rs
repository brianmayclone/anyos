//! Where the cards lie on the board, how they move there and how they are
//! drawn. It follows the table of the game: whatever changes glides over.

use anyos_std::Vec;
use libanyui_client as ui;
use libgamekit::board::{mix, Board};
use libgamekit::Surface;

use crate::cards::{draw_suit, Deck};
use crate::game::{Card, Move, Pile, Table, CARDS, COLUMNS};

const GLIDE_MS: u32 = 190;
const FLIP_MS: u32 = 160;
/// How long a hint stays.
const HINT_MS: u32 = 3000;

#[derive(Clone, Copy, PartialEq)]
struct Spot {
    x: i32,
    y: i32,
    up: bool,
    layer: i32,
    /// False for cards that others cover completely.
    seen: bool,
}

#[derive(Clone, Copy)]
struct Glide {
    from: (i32, i32),
    start: u32,
    length: u32,
    flips: bool,
}

/// Cards in the hand of the player.
#[derive(Clone)]
pub struct Drag {
    pub from: Pile,
    pub cards: Vec<Card>,
    /// From the pointer to the corner of the first card.
    grip: (i32, i32),
    at: (i32, i32),
    pub moved: bool,
}

struct Measures {
    gap: i32,
    left: i32,
    top: i32,
    second: i32,
    bottom: i32,
}

pub struct View {
    pub board: Board,
    deck: Deck,
    size: Measures,
    spots: [Spot; CARDS],
    glides: [Option<Glide>; CARDS],
    pub drag: Option<Drag>,
    hint: Option<(Move, u32)>,
    /// Pile and number of cards that the keyboard points at.
    pub cursor: Option<(Pile, usize)>,
    party: Option<u32>,
    dirty: Option<[i32; 4]>,
}

fn join(a: Option<[i32; 4]>, b: [i32; 4]) -> Option<[i32; 4]> {
    Some(a.map_or(b, |a| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]))
}

fn now() -> u32 {
    anyos_std::sys::uptime_ms()
}

/// Fast at first, then slower. 0 to 1024.
fn eased(passed: u32, length: u32) -> i32 {
    let left = 1024 - (passed.min(length) * 1024 / length.max(1)) as i64;
    (1024 - left * left / 1024 * left / 1024) as i32
}

impl View {
    pub fn new(board: Board) -> Self {
        let none = Spot { x: 0, y: 0, up: false, layer: 0, seen: false };
        Self {
            board,
            deck: Deck::new(20),
            size: Measures { gap: 1, left: 0, top: 0, second: 0, bottom: 0 },
            spots: [none; CARDS],
            glides: [None; CARDS],
            drag: None,
            hint: None,
            cursor: None,
            party: None,
            dirty: None,
        }
    }

    /// Follow the size of the window. True if everything has to be drawn.
    pub fn fit(&mut self, table: &Table) -> bool {
        if !self.board.fit() {
            return false;
        }
        let (w, h) = (self.board.width, self.board.height);
        // Seven columns with gaps, and a long column below the first row.
        let card = (w * 100 / 836).min(h * 100 / 500).min(self.board.px(150)).max(20);
        if card != self.deck.width {
            self.deck = Deck::new(card);
        }
        let gap = card * 17 / 100;
        let top = gap.max(self.board.px(10));
        self.size = Measures {
            gap,
            left: (w - 7 * card - 6 * gap) / 2,
            top,
            second: top + self.deck.height + gap * 3 / 2,
            bottom: h - gap / 2,
        };
        self.spots = self.arranged(table);
        self.glides = [None; CARDS];
        self.drag = None;
        self.dirty = Some(self.board.whole());
        true
    }

    fn column_x(&self, n: usize) -> i32 {
        self.size.left + n as i32 * (self.deck.width + self.size.gap)
    }

    /// The corner of a pile.
    fn place(&self, pile: Pile) -> (i32, i32) {
        match pile {
            Pile::Stock => (self.column_x(0), self.size.top),
            Pile::Waste => (self.column_x(1), self.size.top),
            Pile::Foundation(s) => (self.column_x(3 + s as usize), self.size.top),
            Pile::Column(n) => (self.column_x(n as usize), self.size.second),
        }
    }

    /// Distance of hidden and of open cards in a column, closer if it is long.
    fn steps(&self, cards: usize, hidden: usize) -> (i32, i32) {
        let (down, up) = (self.deck.height * 12 / 100, self.deck.height * 27 / 100);
        let open = cards.saturating_sub(hidden + 1) as i32;
        let room = self.size.bottom - self.size.second - self.deck.height;
        let need = hidden as i32 * down + open * up;
        if need <= room || need == 0 {
            return (down, up);
        }
        ((down * room / need).max(2), (up * room / need).max(3))
    }

    fn row_y(&self, table: &Table, column: usize, row: usize) -> i32 {
        let hidden = table.hidden(column);
        let (down, up) = self.steps(table.column(column).len(), hidden);
        self.size.second + row.min(hidden) as i32 * down + row.saturating_sub(hidden) as i32 * up
    }

    fn arranged(&self, table: &Table) -> [Spot; CARDS] {
        let mut spots = self.spots;
        let mut layer = 0;
        let mut put = |card: Card, (x, y): (i32, i32), up: bool, seen: bool| {
            layer += 1;
            spots[card as usize] = Spot { x, y, up, layer, seen };
        };
        let stock = table.stock();
        for (n, card) in stock.iter().rev().enumerate() {
            put(*card, self.place(Pile::Stock), false, n + 2 >= stock.len());
        }
        let waste = table.waste();
        let (x, y) = self.place(Pile::Waste);
        let fan = waste.len().min(3);
        for (n, card) in waste.iter().enumerate() {
            let step = (n + fan).saturating_sub(waste.len()) as i32;
            put(*card, (x + step * self.deck.width * 27 / 100, y), true, n + 4 >= waste.len());
        }
        for s in 0..4u8 {
            for rank in 0..table.home[s as usize] {
                put(s * 13 + rank, self.place(Pile::Foundation(s)), true, rank + 2 >= table.home[s as usize]);
            }
        }
        for n in 0..COLUMNS {
            for (row, card) in table.column(n).iter().enumerate() {
                put(*card, (self.column_x(n), self.row_y(table, n, row)), row >= table.hidden(n), true);
            }
        }
        spots
    }

    /// Let every card that has a new place glide there. `apart` milliseconds
    /// lie between the starts of two cards, for a new deal.
    pub fn follow(&mut self, table: &Table, apart: u32) {
        let (new, time) = (self.arranged(table), now());
        let smooth = ui::theme::animations_enabled();
        let mut order: Vec<usize> = (0..CARDS).collect();
        order.sort_by_key(|c| new[*c].layer);
        let mut started = 0;
        for card in order {
            let (old, spot) = (self.spots[card], new[card]);
            if (old.x, old.y, old.up) == (spot.x, spot.y, spot.up) {
                continue;
            }
            let from = self.corner(card, time);
            self.glides[card] = smooth.then(|| {
                started += 1;
                Glide {
                    from,
                    start: time.wrapping_add(started * apart),
                    length: if from == (spot.x, spot.y) { FLIP_MS } else { GLIDE_MS },
                    flips: old.up != spot.up,
                }
            });
        }
        self.spots = new;
        self.hint = None;
        self.dirty = Some(self.board.whole());
    }

    /// Everything back to the stock, before a new deal.
    pub fn gather(&mut self) {
        let (x, y) = self.place(Pile::Stock);
        for spot in &mut self.spots {
            *spot = Spot { x, y, up: false, layer: 0, seen: true };
        }
        self.glides = [None; CARDS];
        self.party = None;
        self.cursor = None;
        self.drag = None;
    }

    fn corner(&self, card: usize, time: u32) -> (i32, i32) {
        if let Some(drag) = &self.drag {
            if let Some(n) = drag.cards.iter().position(|c| *c as usize == card) {
                let step = self.deck.height * 27 / 100;
                return (drag.at.0 + drag.grip.0, drag.at.1 + drag.grip.1 + n as i32 * step);
            }
        }
        let spot = self.spots[card];
        let Some(glide) = self.glides[card] else { return (spot.x, spot.y) };
        let passed = time.wrapping_sub(glide.start) as i32;
        let part = eased(passed.max(0) as u32, glide.length);
        (glide.from.0 + (spot.x - glide.from.0) * part / 1024, glide.from.1 + (spot.y - glide.from.1) * part / 1024)
    }

    /// Which pile is there, and how many of its cards from this one on.
    pub fn hit(&self, table: &Table, (x, y): (i32, i32)) -> Option<(Pile, usize)> {
        let inside = |(left, top): (i32, i32)| {
            (left..left + self.deck.width).contains(&x) && (top..top + self.deck.height).contains(&y)
        };
        if inside(self.place(Pile::Stock)) {
            return Some((Pile::Stock, 1));
        }
        if let Some(card) = table.waste().last() {
            let spot = self.spots[*card as usize];
            if inside((spot.x, spot.y)) {
                return Some((Pile::Waste, 1));
            }
        }
        if let Some(s) = (0..4u8).find(|s| inside(self.place(Pile::Foundation(*s)))) {
            return Some((Pile::Foundation(s), 1));
        }
        for n in 0..COLUMNS {
            let column = table.column(n);
            if let Some(row) = (0..column.len()).rev().find(|row| inside((self.column_x(n), self.row_y(table, n, *row)))) {
                return Some((Pile::Column(n as u8), column.len() - row));
            }
            if column.is_empty() && inside(self.place(Pile::Column(n as u8))) {
                return Some((Pile::Column(n as u8), 0));
            }
        }
        None
    }

    pub fn grab(&mut self, from: Pile, cards: &[Card], pointer: (i32, i32)) {
        let Some(first) = cards.first() else { return };
        let corner = self.corner(*first as usize, now());
        for card in cards {
            self.glides[*card as usize] = None;
        }
        self.hint = None;
        self.drag = Some(Drag {
            from,
            cards: cards.to_vec(),
            grip: (corner.0 - pointer.0, corner.1 - pointer.1),
            at: pointer,
            moved: false,
        });
    }

    pub fn drag_to(&mut self, pointer: (i32, i32)) {
        let slack = self.board.px(4);
        let before = self.dragged_area();
        let Some(drag) = &mut self.drag else { return };
        let far = (pointer.0 - drag.at.0).abs() > slack || (pointer.1 - drag.at.1).abs() > slack;
        if !drag.moved && !far {
            return;
        }
        drag.moved = true;
        drag.at = pointer;
        self.dirty = before.or(self.dirty).and_then(|area| join(self.dirty, area));
        if let Some(area) = self.dragged_area() {
            self.dirty = join(self.dirty, area);
        }
    }

    /// Cards taken with the keyboard stand out a little.
    pub fn lift(&mut self, by: i32) {
        if let Some(drag) = &mut self.drag {
            drag.at.1 -= by;
        }
    }

    fn dragged_area(&self) -> Option<[i32; 4]> {
        let drag = self.drag.as_ref()?;
        let (x, y) = self.corner(*drag.cards.first()? as usize, 0);
        let edge = self.deck.width / 6 + 2;
        let run = (drag.cards.len() as i32 - 1) * self.deck.height * 27 / 100;
        Some([x - edge, y - edge, x + self.deck.width + edge, y + run + self.deck.height + edge])
    }

    /// The pile below the cards in the hand that takes them, the nearest first.
    pub fn target(&self, table: &Table) -> Option<Move> {
        let drag = self.drag.as_ref()?;
        let (x, y) = self.corner(*drag.cards.first()? as usize, 0);
        let piles = (0..4u8).map(Pile::Foundation).chain((0..COLUMNS as u8).map(Pile::Column));
        let mut best: Option<(i32, Move)> = None;
        for to in piles {
            let m = Move::new(drag.from, to, drag.cards.len() as u8);
            let (left, mut top) = self.place(to);
            if let Pile::Column(n) = to {
                top = self.row_y(table, n as usize, table.column(n as usize).len().saturating_sub(1));
            }
            let wide = self.deck.width - (left - x).abs();
            let high = self.deck.height - (top - y).abs();
            let shared = wide.max(0) * high.max(0) / 16;
            if shared > 0 && table.allows(m) && best.is_none_or(|(most, _)| shared > most) {
                best = Some((shared, m));
            }
        }
        best.map(|(_, m)| m)
    }

    /// Let go. Cards that no pile takes glide back.
    pub fn release(&mut self, table: &Table) {
        let time = now();
        let Some(drag) = self.drag.clone() else { return };
        let corners: Vec<_> = drag.cards.iter().map(|c| self.corner(*c as usize, time)).collect();
        self.drag = None;
        let new = self.arranged(table);
        for (card, from) in drag.cards.iter().zip(corners) {
            let card = *card as usize;
            if from != (new[card].x, new[card].y) && ui::theme::animations_enabled() {
                self.glides[card] = Some(Glide { from, start: time, length: GLIDE_MS, flips: false });
            }
            self.spots[card] = new[card];
        }
        self.follow(table, 0);
    }

    pub fn show_hint(&mut self, m: Move) {
        self.hint = Some((m, now().wrapping_add(HINT_MS)));
        self.refresh();
    }

    /// The next picture, which a hint always has, shows the keyboard again.
    pub fn end_hint(&mut self) {
        if self.hint.take().is_some() {
            self.refresh();
        }
    }

    pub fn celebrate(&mut self) {
        self.party = ui::theme::animations_enabled().then(now);
        self.refresh();
    }

    pub fn celebrates(&self) -> bool {
        self.party.is_some()
    }

    pub fn refresh(&mut self) {
        self.dirty = Some(self.board.whole());
    }

    pub fn moving(&self) -> bool {
        self.glides.iter().any(Option::is_some)
    }

    /// Draw what has changed. Returns whether there is more to come.
    pub fn draw(&mut self, table: &Table) -> bool {
        let time = now();
        if self.hint.is_some_and(|(_, end)| time.wrapping_sub(end) < 1 << 31) {
            self.hint = None;
            self.refresh();
        }
        if let Some(start) = self.party {
            if time.wrapping_sub(start) > PARTY_MS {
                self.party = None;
            }
            self.refresh();
        }
        // Where moving cards were in the last picture lies between start and end.
        for card in 0..CARDS {
            if let Some(glide) = self.glides[card] {
                let (spot, edge) = (self.spots[card], self.deck.width / 6 + 2);
                let area = [
                    spot.x.min(glide.from.0) - edge,
                    spot.y.min(glide.from.1) - edge,
                    spot.x.max(glide.from.0) + self.deck.width + edge,
                    spot.y.max(glide.from.1) + self.deck.height + edge,
                ];
                self.dirty = join(self.dirty, area);
            }
        }
        if let Some(area) = self.dirty.take() {
            self.paint(table, area, time);
        }
        for glide in &mut self.glides {
            if glide.is_some_and(|g| time.wrapping_sub(g.start) as i32 >= g.length as i32) {
                *glide = None;
            }
        }
        self.moving() || self.hint.is_some() || self.party.is_some()
    }

    fn paint(&mut self, table: &Table, area: [i32; 4], time: u32) {
        let mut order: Vec<usize> = (0..CARDS).filter(|c| self.spots[*c].seen || self.glides[*c].is_some()).collect();
        let held = |card: usize| self.drag.as_ref().is_some_and(|d| d.cards.contains(&(card as Card)));
        order.sort_by_key(|c| (held(*c), self.glides[*c].is_some(), self.spots[*c].layer));
        let corners: Vec<(i32, i32)> = order.iter().map(|c| self.corner(*c, time)).collect();
        let (w, h, radius) = (self.deck.width, self.deck.height, self.deck.radius);
        let light = ui::theme::is_light();
        let (upper, lower) = if light { (0xff4a_967a, 0xff3b_8068) } else { (0xff25_5444, 0xff1b_4034) };
        let faint = mix(upper, 0xffff_ffff, 78);
        let height = self.board.height.max(1);
        let places: Vec<(Pile, (i32, i32))> = [Pile::Stock, Pile::Waste]
            .into_iter()
            .chain((0..4).map(Pile::Foundation))
            .chain((0..COLUMNS as u8).map(Pile::Column))
            .map(|pile| (pile, self.place(pile)))
            .collect();
        let marks = self.marks(table);
        let party = self.party.map(|start| time.wrapping_sub(start));
        let (ring, accent) = (self.board.px(4), ui::theme::colors().accent);
        let line = self.board.px(1).max(1);
        let Self { board, deck, spots, glides, .. } = self;
        let empty = table.stock().is_empty() && !table.waste().is_empty();
        board.paint(area, |s| {
            for y in s.clip[1]..s.clip[3] {
                let color = mix(upper, lower, (y * 256 / height) as u32);
                let row = (y * s.width) as usize;
                s.pixels[row + s.clip[0] as usize..row + s.clip[2] as usize].fill(color);
            }
            // On the bare board a frame needs the table inside it again.
            for Mark { area: [x, y, w, h], .. } in marks.iter().filter(|m| m.card.is_none()) {
                outline(s, [*x, *y, *w, *h], ring, radius, accent);
                s.fill_round(*x, *y, *w, *h, radius, mix(upper, lower, ((y + h / 2) * 256 / height) as u32));
            }
            for (pile, (x, y)) in &places {
                if *pile == Pile::Waste {
                    continue;
                }
                s.fill_round(*x, *y, w, h, radius, 0x3000_0000);
                s.fill_round(x + line, y + line, w - 2 * line, h - 2 * line, radius - line, 0x1cff_ffff);
                let middle = (*x as f32 + w as f32 / 2.0, *y as f32 + h as f32 / 2.0);
                match pile {
                    Pile::Foundation(suit) => draw_suit(s, *suit as usize, middle.0, middle.1, w as f32 * 0.42, faint),
                    Pile::Stock if empty => turn_arrow(s, middle, w as f32 * 0.2),
                    _ => {}
                }
            }
            for (card, (x, y)) in order.iter().zip(&corners) {
                let (x, y) = match party {
                    Some(passed) if spots[*card].seen => thrown(*card, passed, (*x, *y), (board_w(s), height), w),
                    _ => (*x, *y),
                };
                for mark in marks.iter().filter(|m| m.card == Some(*card as Card)) {
                    outline(s, mark.area, ring, radius, accent);
                }
                if held(*card) {
                    for n in (1..=4).rev() {
                        let grow = n * w / 60 + 1;
                        s.fill_round(x - grow, y - grow + w / 40, w + 2 * grow, h + 2 * grow, radius + grow, 0x1400_0000);
                    }
                }
                let mut up = spots[*card].up;
                let mut shown = w;
                if let Some(glide) = glides[*card].filter(|g| g.flips) {
                    // Turn around the long axis: narrow, then the other side.
                    let passed = (time.wrapping_sub(glide.start) as i32).clamp(0, glide.length as i32);
                    let half = glide.length as i32 / 2;
                    if passed < half {
                        up = !up;
                    }
                    shown = (w * (passed - half).abs() / half.max(1)).max(2);
                }
                if up {
                    let face = deck.face(*card as Card);
                    s.squeezed(face, w, x, y, shown);
                } else {
                    s.squeezed(deck.back(), w, x, y, shown);
                }
            }
        });
    }

    /// Frames for the hint, or else for the keyboard: they look the same.
    fn marks(&self, table: &Table) -> Vec<Mark> {
        let mut marks = Vec::new();
        let mut add = |pile: Pile, count: usize| {
            let (mut x, mut y) = self.place(pile);
            let (mut card, mut bottom) = (None, y + self.deck.height);
            match pile {
                Pile::Stock => card = table.stock().get(1).or(table.stock().first()).copied(),
                Pile::Waste => {
                    card = table.waste().last().copied();
                    x = card.map_or(x, |c| self.spots[c as usize].x);
                }
                Pile::Foundation(s) => card = table.home[s as usize].checked_sub(1).map(|r| s * 13 + r),
                Pile::Column(n) => {
                    let column = table.column(n as usize);
                    if !column.is_empty() {
                        let row = column.len() - count.clamp(1, column.len());
                        card = Some(column[row]);
                        y = self.row_y(table, n as usize, row);
                        bottom = self.row_y(table, n as usize, column.len() - 1) + self.deck.height;
                    }
                }
            }
            marks.push(Mark { card, area: [x, y, self.deck.width, bottom - y] });
        };
        if let Some((m, _)) = self.hint {
            add(m.from, m.count as usize);
            if m.to != Pile::Waste && m.to != Pile::Stock {
                add(m.to, 1);
            }
        } else if let Some((pile, count)) = self.cursor {
            add(pile, count);
        }
        marks
    }
}

/// A frame below a card, or on the bare board.
struct Mark {
    card: Option<Card>,
    area: [i32; 4],
}

fn board_w(s: &Surface) -> i32 {
    s.width
}

fn outline(s: &mut Surface, [x, y, w, h]: [i32; 4], ring: i32, radius: i32, color: u32) {
    s.fill_round(x - ring, y - ring, w + 2 * ring, h + 2 * ring, radius + ring, color);
}

/// An open circle with an arrow: the waste can be turned over.
fn turn_arrow(s: &mut Surface, (x, y): (f32, f32), r: f32) {
    const COLOR: u32 = 0x80ff_ffff;
    // Sine and cosine of steps of 15 degrees.
    const SIN: [f32; 7] = [0.0, 0.2588, 0.5, 0.7071, 0.866, 0.9659, 1.0];
    let at = |n: usize| {
        let (quarter, n) = (n / 6 % 4, n % 6);
        let (sin, cos) = (SIN[n], SIN[6 - n]);
        match quarter {
            0 => (cos, sin),
            1 => (-sin, cos),
            2 => (-cos, -sin),
            _ => (sin, -cos),
        }
    };
    let mut points: Vec<[f32; 2]> = (0..=19).map(|n| [x + at(n).0 * r * 1.15, y + at(n).1 * r * 1.15]).collect();
    points.extend((0..=19).rev().map(|n| [x + at(n).0 * r * 0.85, y + at(n).1 * r * 0.85]));
    s.fill_polygon(&points, COLOR);
    s.fill_polygon(&[[x + r * 0.2, y - r * 1.5], [x + r * 0.85, y - r * 0.92], [x + r * 0.1, y - r * 0.45]], COLOR);
}

const PARTY_MS: u32 = 3200;

/// The cards fly up from their piles, one suit after the other, and fall down.
fn thrown(card: usize, passed: u32, from: (i32, i32), board: (i32, i32), w: i32) -> (i32, i32) {
    let start = (12 - card as u32 % 13) * 70 + card as u32 / 13 * 60;
    let Some(t) = passed.checked_sub(start).filter(|t| *t > 0) else { return from };
    let t = t as f32 / 1000.0;
    let spread = ((card * 37 % 23) as f32 - 11.0) / 11.0;
    let x = from.0 as f32 + spread * board.0 as f32 * 0.42 * t;
    let y = from.1 as f32 - board.1 as f32 * 0.75 * t + board.1 as f32 * 1.35 * t * t;
    (x as i32, (y as i32).min(board.1 + w * 2))
}
