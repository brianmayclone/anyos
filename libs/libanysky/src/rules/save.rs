//! Worlds as bytes. Whatever a file says is checked before it is believed: a
//! damaged one is refused as a whole.

use alloc::vec::Vec;

use super::carts::{Cart, Trip};
use super::goods::{self, Good};
use super::island::{self, Ground, Item, Top};
use super::kinds::Kind;
use super::people::beds;
use super::rails::Train;
use super::research;
use super::time::{Calendar, Event};
use super::trade::{Deal, Order};
use super::world::{Building, Work, World};

const MAGIC: &[u8; 6] = b"anySky";
pub const VERSION: u16 = 2;
/// Without the railway.
const FIRST: u16 = 1;
/// A hundred years. No honest world is older.
const LATEST: u64 = 3_155_760_000_000;
const MOST: i64 = 1_000_000_000_000;

struct Out(Vec<u8>);

impl Out {
    fn num(&mut self, v: u64) {
        // Seven bits at a time, small numbers stay small.
        let mut v = v;
        while v >= 128 {
            self.0.push(v as u8 | 128);
            v >>= 7;
        }
        self.0.push(v as u8);
    }
    fn good(&mut self, load: Option<(Good, u16)>) {
        self.num(load.map_or(0, |(g, _)| g as u64 + 1));
        self.num(load.map_or(0, |(_, n)| u64::from(n)));
    }
}

struct In<'a>(&'a [u8]);

impl In<'_> {
    fn num(&mut self) -> Option<u64> {
        let mut v = 0u64;
        for shift in (0..64).step_by(7) {
            let (&b, rest) = self.0.split_first()?;
            self.0 = rest;
            v |= u64::from(b & 127).checked_shl(shift)?;
            if b < 128 {
                return Some(v);
            }
        }
        None
    }
    /// A number that may not be larger than this.
    fn upto(&mut self, most: u64) -> Option<u64> {
        self.num().filter(|v| *v <= most)
    }
    fn small(&mut self, most: u64) -> Option<u16> {
        self.upto(most.min(65535)).map(|v| v as u16)
    }
    fn load(&mut self) -> Option<Option<(Good, u16)>> {
        let (g, n) = (self.upto(goods::COUNT as u64)?, self.small(1000)?);
        Some(if g == 0 { None } else { Some((Good::from(g as u8 - 1)?, n)) })
    }
}

fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811C_9DC5, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193))
}

pub fn write(w: &World) -> Vec<u8> {
    let mut o = Out(Vec::new());
    o.0.extend_from_slice(MAGIC);
    o.0.extend_from_slice(&VERSION.to_le_bytes());
    for v in [u64::from(w.seed), w.now, w.crowns as u64, w.earned as u64, u64::from(w.known)] {
        o.num(v);
    }
    w.stock.iter().for_each(|n| o.num((*n).max(0) as u64));
    w.made.iter().for_each(|n| o.num(*n));
    for t in &w.orders {
        o.num(match t.deal { Deal::None => 0, Deal::Sell => 1, Deal::Buy => 2 });
        o.num(u64::from(t.level));
    }
    let (topic, since, until) = w.studying.map_or((0, 0, 0), |(t, a, b)| (t as u64 + 1, a, b));
    [topic, since, until].iter().for_each(|v| o.num(*v));
    for f in &w.fields {
        let ground = match f.ground { Ground::Sky => 0, Ground::Rock => 1, Ground::Deck => 2 };
        let top = match f.top { Top::Free => 0, Top::Road => 1, Top::Belt(s) => 2 + s, Top::Splitter(s) => 6 + s, Top::Rail => 10, Top::Crossing => 11 };
        o.0.push(ground | top << 2 | f.above << 6);
        if (2..10).contains(&top) {
            o.good(f.item.map(|t| (t.good, u16::from(t.stuck) | u16::from(t.from) << 1)));
            o.num(f.item.map_or(0, |t| t.since));
            o.num(u64::from(f.turn));
        }
    }
    o.num(w.buildings.len() as u64);
    for b in &w.buildings {
        let Some(b) = b else {
            o.num(0);
            continue;
        };
        for v in [b.kind as u64 + 1, b.x as u64, b.y as u64, u64::from(b.turn), u64::from(b.on)] {
            o.num(v);
        }
        b.has.iter().chain(&b.done).for_each(|n| o.num(u64::from(*n)));
        o.num(u64::from(b.stamp));
        o.num(u64::from(b.rate));
        let (some, left, since, rate) = b.work.map_or((0, 0, 0, 0), |w| (1, w.left, w.since, u64::from(w.rate)));
        [some, left, since, rate, u64::from(b.level), u64::from(b.people), u64::from(b.content)].iter().for_each(|v| o.num(*v));
        b.hunger.iter().for_each(|n| o.num(u64::from(*n)));
        o.num(b.visit.map_or(0, |v| v + 1));
        o.num(b.carts.len() as u64);
        for c in &b.carts {
            o.num(match c.trip { Trip::Idle => 0, Trip::Out => 1, Trip::Back => 2 });
            o.num(u64::from(c.other));
            o.good(c.load);
            o.num(c.since);
            o.num(c.until);
        }
    }
    let mut events: Vec<_> = w.calendar.heap.iter().map(|e| e.0).collect();
    events.sort_unstable();
    o.num(events.len() as u64);
    for (at, _, event) in events {
        o.num(at);
        let (kind, a, b) = match event {
            Event::Done(n, s) => (0, n, s),
            Event::Belt(n) => (1, n, 0),
            Event::Cart(n, c) => (2, n, u32::from(c)),
            Event::House(n) => (3, n, 0),
            Event::Weather => (4, 0, 0),
            Event::Minute => (5, 0, 0),
            Event::Trader(n) => (6, n, 0),
            Event::Studied => (7, 0, 0),
            Event::Train(n) => (8, n, 0),
        };
        [kind, u64::from(a), u64::from(b)].iter().for_each(|v| o.num(*v));
    }
    // Last, so that older worlds only lack an end.
    o.num(w.trains.len() as u64);
    for t in &w.trains {
        let Some(t) = t else {
            o.num(0);
            continue;
        };
        for v in [1 + u64::from(t.large), u64::from(t.to), t.since, t.until, u64::from(t.stands), u64::from(t.shunts), u64::from(t.pulls), u64::from(t.fuel), u64::from(t.trips), t.way.len() as u64] {
            o.num(v);
        }
        t.way.iter().chain(&t.load).for_each(|v| o.num(u64::from(*v)));
    }
    let sum = checksum(&o.0);
    o.0.extend_from_slice(&sum.to_le_bytes());
    o.0
}

pub fn read(bytes: &[u8]) -> Option<World> {
    let (body, sum) = bytes.split_at(bytes.len().checked_sub(4)?);
    let rest = body.strip_prefix(MAGIC)?;
    let version = u16::from_le_bytes(rest.get(..2)?.try_into().ok()?);
    if checksum(body).to_le_bytes() != sum || !(FIRST..=VERSION).contains(&version) {
        return None;
    }
    let mut i = In(&rest[2..]);
    let mut w = World::new(i.upto(u64::from(u32::MAX))? as u32);
    w.now = i.upto(LATEST)?;
    (w.crowns, w.earned) = (i.upto(MOST as u64)? as i64, i.upto(MOST as u64)? as i64);
    w.known = i.upto((1 << research::COUNT) - 1)? as u32;
    for n in w.stock.iter_mut() {
        *n = i.upto(1_000_000)? as i32;
    }
    for n in w.made.iter_mut() {
        *n = i.upto(MOST as u64)?;
    }
    for t in w.orders.iter_mut() {
        let deal = [Deal::None, Deal::Sell, Deal::Buy][i.upto(2)? as usize];
        *t = Order { deal, level: i.small(5000)? };
    }
    let (topic, since, until) = (i.upto(research::COUNT as u64)?, i.upto(w.now)?, i.upto(LATEST)?);
    w.studying = if topic == 0 { None } else { Some((research::topic(topic as u8 - 1)?, since, until)) };
    for f in w.fields.iter_mut() {
        let (&b, rest) = i.0.split_first()?;
        i.0 = rest;
        let top = b >> 2 & 15;
        *f = island::Field {
            ground: [Ground::Sky, Ground::Rock, Ground::Deck, Ground::Sky][(b & 3) as usize],
            top: match top { 0 => Top::Free, 1 => Top::Road, 2..=5 => Top::Belt(top - 2), 6..=9 => Top::Splitter(top - 6), 10 => Top::Rail, 11 => Top::Crossing, _ => return None },
            above: b >> 6,
            ..island::Field::default()
        };
        if f.ground == Ground::Sky && (top != 0 || f.above != 0) {
            return None;
        }
        if (2..10).contains(&top) {
            let item = i.load()?;
            let since = i.upto(w.now)?;
            f.item = item.map(|(good, m)| Item { good, since, stuck: m & 1 != 0, from: (m >> 1 & 3) as u8 });
            f.turn = i.upto(2)? as u8;
        }
    }
    let count = i.upto(u64::from(u16::MAX) - 1)?;
    w.buildings.clear();
    for n in 0..count {
        let kind = i.upto(super::kinds::COUNT as u64)?;
        if kind == 0 {
            w.buildings.push(None);
            continue;
        }
        let side = island::SIDE as u64 - 1;
        let mut b = Building::new(Kind::from(kind as u8 - 1)?, i.upto(side)? as i32, i.upto(side)? as i32, i.upto(3)? as u8);
        b.on = i.upto(1)? == 1;
        for n in b.has.iter_mut().chain(b.done.iter_mut()) {
            *n = i.small(1000)?;
        }
        b.stamp = i.upto(u64::from(u32::MAX))? as u32;
        b.rate = i.small(1000)?;
        let (some, left, since, rate) = (i.upto(1)?, i.upto(1_000_000_000)?, i.upto(w.now)?, i.small(1000)?);
        b.work = (some == 1).then_some(Work { left, since, rate });
        b.level = i.upto(2)?.max(1) as u8;
        b.people = i.small(u64::from(beds(b.level)))?;
        b.content = i.upto(31)? as u8;
        for n in b.hunger.iter_mut() {
            *n = i.upto(20_000)? as u32;
        }
        b.visit = i.upto(w.now + 1)?.checked_sub(1);
        for _ in 0..i.upto(3)? {
            let trip = [Trip::Idle, Trip::Out, Trip::Back][i.upto(2)? as usize];
            let (other, load) = (i.small(65535)?, i.load()?);
            let (since, until) = (i.upto(w.now)?, i.upto(LATEST)?);
            b.carts.push(Cart { trip, other, load, since, until });
        }
        for [x, y] in b.fields() {
            let f = w.fields.get_mut(if island::inside(x, y) { island::index(x, y) } else { usize::MAX })?;
            if f.building != 0 || f.ground == Ground::Sky || f.top != Top::Free || f.above != 0 {
                return None;
            }
            f.building = n as u16 + 1;
        }
        w.buildings.push(Some(b));
    }
    if w.count(Kind::Heart) != 1 || w.count(Kind::Depot) == 0 {
        return None;
    }
    // Carts still have to know who they drive to.
    let trips: Vec<(u16, Good, u16)> = w.all().flat_map(|(_, b)| &b.carts).filter(|c| c.trip == Trip::Out).filter_map(|c| c.load.map(|(g, n)| (c.other, g, n))).collect();
    for (other, good, n) in trips {
        if let Some(b) = w.building_mut(other) {
            if let Some(k) = b.kind.spec().recipe.as_ref().and_then(|r| r.takes.iter().position(|t| t.0 == good)) {
                b.coming[k] += n;
            }
        }
    }
    w.calendar = Calendar::default();
    let (mut ticks, mut minutes) = (0, 0);
    for _ in 0..i.upto(1_000_000)? {
        let at = i.num().filter(|t| (w.now..=LATEST).contains(t))?;
        let (kind, a, b) = (i.upto(8)?, i.small(65535)?, i.upto(u64::from(u32::MAX))? as u32);
        w.calendar.push(at, match kind {
            0 => Event::Done(a, b),
            1 => Event::Belt(a),
            2 => Event::Cart(a, u8::try_from(b).ok()?),
            3 => Event::House(a),
            4 => { ticks += 1; Event::Weather }
            5 => { minutes += 1; Event::Minute }
            6 => Event::Trader(a),
            7 => Event::Studied,
            _ => Event::Train(a),
        });
    }
    for _ in 0..if version > FIRST { i.upto(1000)? } else { 0 } {
        let t = i.upto(2)?;
        w.trains.push(if t == 0 { None } else { Some(train(&mut i, &w, t == 2)?) });
    }
    if !i.0.is_empty() || ticks != 1 || minutes != 1 {
        return None;
    }
    w.storm = super::weather::storm(w.seed, w.now);
    w.lay_out();
    Some(w)
}

fn train(i: &mut In, w: &World, large: bool) -> Option<Train> {
    let mut t = Train {
        large, to: i.small(65535)?, since: i.upto(w.now)?, until: i.upto(LATEST)?, stands: i.upto(1)? == 1, shunts: i.upto(9)? as u8, pulls: i.upto(1)? == 1,
        fuel: i.small(1000)?, trips: i.upto(u64::from(u32::MAX))? as u32, way: Vec::new(), load: [0; goods::COUNT],
    };
    let length = Train::length(large);
    let count = i.upto(w.fields.len() as u64 * 2)? as usize;
    if count < length || (t.stands && count != length) || t.until < t.since {
        return None;
    }
    for _ in 0..count {
        let f = i.small(w.fields.len() as u64 - 1)?;
        let [x, y] = island::place(f as usize);
        let near = t.way.last().is_none_or(|l| { let [a, b] = island::place(*l as usize); (a - x).abs() + (b - y).abs() == 1 });
        if !near || !w.fields[f as usize].top.rail() {
            return None;
        }
        t.way.push(f);
    }
    for n in t.load.iter_mut() {
        *n = i.small(1000)?;
    }
    (t.count() <= Train::space(large)).then_some(t)
}
