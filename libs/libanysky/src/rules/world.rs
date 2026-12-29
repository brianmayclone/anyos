//! The state of the game and the passing of time.

use alloc::vec::Vec;

use super::carts::Cart;
use super::energy::Net;
use super::goods::{self, Good};
use super::island::{self, Field, Ground, AROUND};
use super::kinds::{holds, wants, Kind};
use super::rails::{Line, Train};
use super::research::Topic;
use super::time::{Calendar, Event};
use super::trade::Order;
use super::{weather, Refused};

/// A round that has begun. `left` counts thousandths of milliseconds at full
/// speed, `rate` is the speed in thousandths since `since`.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Work {
    pub left: u64,
    pub since: u64,
    pub rate: u16,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Building {
    pub kind: Kind,
    pub x: i32,
    pub y: i32,
    pub turn: u8,
    pub on: bool,
    /// Material and finished goods in the order of the recipe.
    pub has: [u16; 2],
    pub done: [u16; 2],
    /// On the way here by cart.
    pub coming: [u16; 2],
    pub work: Option<Work>,
    pub stamp: u32,
    /// Speed it would run at now, 0 to 1000.
    pub rate: u16,
    /// Residents, only in houses.
    pub level: u8,
    pub people: u16,
    pub hunger: [u32; 5],
    pub content: u8,
    /// Only in depots.
    pub carts: Vec<Cart>,
    /// Buildings along the roads: number, way in fields and the fields.
    pub reach: Vec<(u16, u16, Vec<[i32; 2]>)>,
    /// What the crane of a station reaches. Not saved.
    pub near: Vec<u16>,
    /// When the last trader came, only at docks.
    pub visit: Option<u64>,
}

impl Building {
    pub fn new(kind: Kind, x: i32, y: i32, turn: u8) -> Self {
        Building {
            kind, x, y, turn, on: true, has: [0; 2], done: [0; 2], coming: [0; 2], work: None, stamp: 0, rate: 0, level: 1,
            people: 0, hunger: [0; 5], content: 0, carts: Vec::new(), reach: Vec::new(), near: Vec::new(), visit: None,
        }
    }
    pub fn size(&self) -> [i32; 2] {
        self.kind.size(self.turn)
    }
    pub fn fields(&self) -> impl Iterator<Item = [i32; 2]> {
        let ([w, h], x, y) = (self.size(), self.x, self.y);
        (0..w * h).map(move |i| [x + i % w, y + i / w])
    }
    /// The fields around it with the side they are on.
    pub fn around(&self) -> impl Iterator<Item = ([i32; 2], u8)> {
        let ([w, h], x, y) = (self.size(), self.x, self.y);
        (0..h).map(move |i| ([x + w, y + i], 0))
            .chain((0..w).map(move |i| ([x + i, y + h], 1)))
            .chain((0..h).map(move |i| ([x - 1, y + i], 2)))
            .chain((0..w).map(move |i| ([x + i, y - 1], 3)))
            .filter(|(p, _)| island::inside(p[0], p[1]))
    }
    /// How far the current round is, 0 to 1.
    pub fn progress(&self, now: u64) -> f32 {
        let (Some(w), Some(r)) = (self.work, &self.kind.spec().recipe) else { return 0.0 };
        let left = w.left.saturating_sub(now.saturating_sub(w.since) * u64::from(w.rate));
        1.0 - left as f32 / (r.ms as f32 * 1000.0)
    }
    pub fn runs(&self) -> bool {
        match self.kind {
            Kind::Heart | Kind::Depot | Kind::Dock | Kind::House | Kind::Lab | Kind::Station => true,
            _ if self.kind.spec().recipe.is_some() => self.work.is_some_and(|w| w.rate > 0),
            _ => self.rate > 0,
        }
    }
}

/// Something the player should hear about.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Note {
    Studied(Topic),
    Traded(i64),
    Storm(u8),
    Calm,
    Broke,
}

pub struct World {
    pub seed: u32,
    /// Milliseconds since the island was settled.
    pub now: u64,
    pub crowns: i64,
    pub stock: [i32; goods::COUNT],
    pub fields: Vec<Field>,
    pub buildings: Vec<Option<Building>>,
    pub known: u32,
    pub studying: Option<(Topic, u64, u64)>,
    pub orders: [Order; goods::COUNT],
    /// All that was ever made, for reports and goals.
    pub made: [u64; goods::COUNT],
    pub earned: i64,
    pub trains: Vec<Option<Train>>,
    pub calendar: Calendar,
    pub notes: Vec<Note>,
    // What follows from the rest is not saved.
    pub nets: Vec<Net>,
    pub lines: Vec<Line>,
    /// Number of the line at each field plus one.
    pub(super) parts: Vec<u16>,
    /// Hands for each job of the two levels, in thousandths.
    pub hands: [u16; 2],
    /// What carts leave in the depot of the first goods in `NEEDS`, so that
    /// machines never drink the water of those who work them.
    pub kept: [i32; 5],
    pub storm: u8,
    pub changed: u32,
    /// For tests: build without regard to weight and edge.
    pub anywhere: bool,
}

impl World {
    pub fn new(seed: u32) -> World {
        let mut w = World {
            seed, now: 0, crowns: 1500, stock: [0; goods::COUNT], fields: island::home(seed), buildings: Vec::new(), known: 0,
            studying: None, orders: [Order::default(); goods::COUNT], made: [0; goods::COUNT], earned: 0,
            trains: Vec::new(), lines: Vec::new(), parts: Vec::new(), calendar: Calendar::default(), notes: Vec::new(), nets: Vec::new(), hands: [250; 2], kept: [0; 5], storm: 0, changed: 0, anywhere: false,
        };
        for (good, n) in [(Good::Steel, 90), (Good::Water, 20), (Good::Food, 20), (Good::Briquette, 10), (Good::Brass, 12), (Good::Gear, 4)] {
            w.stock[good as usize] = n;
        }
        let mid = island::SIDE / 2;
        w.found(Kind::Heart, mid - 1, mid - 1, 0);
        w.found(Kind::Depot, mid - 1, mid + 3, 0);
        for x in mid - 5..mid + 6 {
            let f = &mut w.fields[island::index(x, mid + 2)];
            if f.building == 0 {
                f.top = island::Top::Road;
            }
        }
        w.at(5000, Event::Weather);
        w.at(60_000, Event::Minute);
        w.lay_out();
        w
    }

    pub(super) fn at(&mut self, time: u64, event: Event) {
        self.calendar.push(time.max(self.now), event);
    }
    pub(super) fn say(&mut self, note: Note) {
        if self.notes.len() < 32 {
            self.notes.push(note);
        }
    }
    pub fn field(&self, x: i32, y: i32) -> Field {
        if island::inside(x, y) { self.fields[island::index(x, y)] } else { Field::default() }
    }
    pub fn building(&self, n: u16) -> Option<&Building> {
        self.buildings.get(n as usize)?.as_ref()
    }
    pub(super) fn building_mut(&mut self, n: u16) -> Option<&mut Building> {
        self.buildings.get_mut(n as usize)?.as_mut()
    }
    pub fn all(&self) -> impl Iterator<Item = (u16, &Building)> {
        self.buildings.iter().enumerate().filter_map(|(i, b)| Some((i as u16, b.as_ref()?)))
    }
    pub fn count(&self, kind: Kind) -> usize {
        self.all().filter(|(_, b)| b.kind == kind).count()
    }
    /// How much of each good fits into the depots.
    pub fn room(&self) -> i32 {
        60 + 140 * self.count(Kind::Depot) as i32
    }
    pub fn people(&self, level: u8) -> u32 {
        self.all().filter(|(_, b)| b.kind == Kind::House && b.level == level).map(|(_, b)| u32::from(b.people)).sum()
    }
    pub fn jobs(&self, mechanics: bool) -> u32 {
        self.all().filter(|(_, b)| b.on && b.kind.spec().mechanics == mechanics).map(|(_, b)| u32::from(b.kind.spec().workers)).sum()
    }
    /// Tons on the island and tons it can carry.
    pub fn weight(&self) -> (i32, i32) {
        let decks = self.fields.iter().filter(|f| f.ground == Ground::Deck).count() as i32;
        let tons: i32 = self.all().map(|(_, b)| b.kind.spec().tons).sum();
        let lifters: i32 = self.all().filter(|(_, b)| b.kind == Kind::Lifter).map(|(_, b)| 400 * i32::from(b.rate) / 1000).sum();
        (tons + decks / 2, 700 + lifters)
    }

    /// Put a building down without asking for anything.
    pub(super) fn found(&mut self, kind: Kind, x: i32, y: i32, turn: u8) -> u16 {
        let n = self.buildings.iter().position(Option::is_none).unwrap_or(self.buildings.len());
        if n == self.buildings.len() {
            self.buildings.push(None);
        }
        let b = Building::new(kind, x, y, turn);
        for [x, y] in b.fields() {
            self.fields[island::index(x, y)].building = n as u16 + 1;
        }
        self.buildings[n] = Some(b);
        let n = n as u16;
        match kind {
            Kind::House => self.at(self.now + 3000, Event::House(n)),
            Kind::Dock => self.at(self.now + 30_000, Event::Trader(n)),
            _ => {}
        }
        n
    }

    pub(super) fn pay(&mut self, crowns: i64, goods: &[(Good, u16)]) -> Result<(), Refused> {
        if self.crowns < crowns {
            return Err(Refused::Crowns);
        }
        if let Some((good, _)) = goods.iter().find(|(g, n)| self.stock[*g as usize] < i32::from(*n)) {
            return Err(Refused::Missing(*good));
        }
        self.crowns -= crowns;
        for (good, n) in goods {
            self.stock[*good as usize] -= i32::from(*n);
        }
        Ok(())
    }

    /// Something was built or removed: find out again what is connected.
    pub(super) fn lay_out(&mut self) {
        self.changed = self.changed.wrapping_add(1);
        self.find_ways();
        self.find_lines();
        self.find_nets();
        self.count_hands();
        self.share_energy();
        for n in 0..self.buildings.len() as u16 {
            self.begin(n);
            self.push_out(n);
        }
        self.share_energy();
    }

    /// Let time pass. Returns how many events happened.
    pub fn advance(&mut self, ms: u64) -> u64 {
        let end = self.now + ms;
        let mut count = 0;
        while let Some((at, event)) = self.calendar.pop_until(end) {
            self.now = at;
            count += 1;
            match event {
                Event::Done(n, stamp) => self.finish(n, stamp),
                Event::Belt(i) => self.belt_end(i as usize),
                Event::Cart(n, c) => self.cart(n, c),
                Event::House(n) => self.live(n),
                Event::Weather => self.weather(),
                Event::Minute => self.minute(),
                Event::Trader(n) => self.trader(n),
                Event::Studied => self.studied(),
                Event::Train(n) => self.train_event(n),
            }
        }
        self.now = end;
        count
    }

    /// Time that passed while the game was closed.
    pub fn catch_up(&mut self, ms: u64) -> u64 {
        let hours = if self.knows(Topic::LongShift) { 24 } else { 8 };
        let ms = ms.min(hours * 3_600_000);
        self.advance(ms);
        ms
    }

    fn weather(&mut self) {
        let storm = weather::storm(self.seed, self.now);
        if storm != self.storm {
            if storm == 0 {
                self.say(Note::Calm);
            }
            self.storm = storm;
        }
        let ahead = |t| weather::storm(self.seed, t);
        if storm == 0 && ahead(self.now + 90_000) > 0 && ahead(self.now + 85_000) == 0 {
            self.say(Note::Storm(ahead(self.now + 100_000).max(1)));
        }
        self.share_energy();
        for n in 0..self.buildings.len() as u16 {
            if self.building(n).is_some_and(|b| b.kind == Kind::Depot) {
                self.wake_around(n);
            }
        }
        self.at(self.now + 5000, Event::Weather);
    }

    fn minute(&mut self) {
        let upkeep: i64 = self.all().filter(|(_, b)| b.on).map(|(_, b)| b.kind.spec().upkeep).sum();
        if self.crowns > 0 && self.crowns < upkeep {
            self.say(Note::Broke);
        }
        self.crowns = (self.crowns - upkeep).max(0);
        self.at(self.now + 60_000, Event::Minute);
    }

    /// Start a round if material, room and speed are there.
    pub(super) fn begin(&mut self, n: u16) {
        let hot = self.steam_wanted(n);
        let now = self.now;
        let Some(b) = self.building_mut(n) else { return };
        let Some(r) = &b.kind.spec().recipe else { return };
        if b.work.is_some() || !b.on || (b.kind == Kind::Boiler && !hot) {
            return;
        }
        if r.takes.iter().enumerate().any(|(i, t)| b.has[i] < t.1) || r.gives.iter().enumerate().any(|(i, t)| b.done[i] + t.1 > holds(b.kind, t.0)) {
            return;
        }
        for (i, t) in r.takes.iter().enumerate() {
            b.has[i] -= t.1;
        }
        b.work = Some(Work { left: u64::from(r.ms) * 1000, since: now, rate: 0 });
        let rate = b.rate;
        self.set_rate(n, rate);
        if !r.takes.is_empty() {
            self.wake_around(n);
        }
    }

    /// The speed changes in the middle of a round.
    pub(super) fn set_rate(&mut self, n: u16, rate: u16) {
        let now = self.now;
        let Some(b) = self.building_mut(n) else { return };
        b.rate = rate;
        let Some(w) = &mut b.work else { return };
        if w.rate == rate && rate != 0 {
            return;
        }
        w.left = w.left.saturating_sub((now - w.since) * u64::from(w.rate));
        (w.since, w.rate) = (now, rate);
        let left = w.left;
        b.stamp = b.stamp.wrapping_add(1);
        let stamp = b.stamp;
        if rate > 0 {
            self.at(now + left.div_ceil(u64::from(rate)), Event::Done(n, stamp));
        }
    }

    fn finish(&mut self, n: u16, stamp: u32) {
        let Some(b) = self.building_mut(n) else { return };
        let Some(r) = &b.kind.spec().recipe else { return };
        if b.stamp != stamp || b.work.is_none() {
            return;
        }
        b.work = None;
        let boiler = b.kind == Kind::Boiler;
        for (i, t) in r.gives.iter().enumerate() {
            b.done[i] += t.1;
        }
        for t in r.gives {
            self.made[t.0 as usize] += u64::from(t.1);
        }
        self.push_out(n);
        self.begin(n);
        if boiler && self.building(n).is_some_and(|b| b.work.is_none()) {
            self.share_energy();
        }
    }

    /// Offer one piece to a building. Returns whether it was taken.
    pub(super) fn give(&mut self, n: u16, good: Good) -> bool {
        let room = self.room();
        let Some(b) = self.building_mut(n) else { return false };
        if b.kind == Kind::Depot {
            let s = &mut self.stock[good as usize];
            let fits = *s < room;
            *s += i32::from(fits);
            return fits;
        }
        let Some(i) = b.kind.spec().recipe.as_ref().and_then(|r| r.takes.iter().position(|t| t.0 == good)) else { return false };
        if b.has[i] + b.coming[i] >= wants(b.kind, good) {
            return false;
        }
        b.has[i] += 1;
        self.supplied(n);
        true
    }

    /// Material has arrived.
    pub(super) fn supplied(&mut self, n: u16) {
        self.begin(n);
        if self.building(n).is_some_and(|b| b.kind == Kind::Boiler) {
            self.share_energy();
        }
    }

    pub fn neighbour(x: i32, y: i32, side: u8) -> [i32; 2] {
        let [dx, dy] = AROUND[side as usize % 4];
        [x + dx, y + dy]
    }
}
