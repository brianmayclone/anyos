//! Worlds as bytes. Whatever a file says is checked before it is believed: a
//! damaged one is refused as a whole.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use super::bench::{Design, Plan, LIMIT};
use super::cards::{self, Card, Sign, What};
use super::carts::{Cart, Trip};
use super::earth::{self, Dig, Task};
use super::errands::Kit;
use super::education::{Education, FIELD_COUNT};
use super::goods::{self, Good};
use super::ideas;
use super::island::{self, Ground, Item, Top};
use super::kinds::Kind;
use super::land;
use super::people::beds;
use super::links::{between, Link, SPANS};
use super::lotse::{self, Mode, Rule};
use super::memory;
use super::people::NEED;
use super::pleas::{Feast, Plea, WISHES};
use super::rails::Train;
use super::research;
use super::ships::{clean_name, Class, Ship, CLASSES, CRESTS, MOST as SHIPS, NAME, PAINTS};
use super::sites::{self, Isle, Site};
use super::space;
use super::time::{Calendar, Event};
use super::trade::{Deal, Order};
use super::world::{Building, Work, World};

mod council;
mod haul;
mod annals;
mod health;
mod security;
mod projects;
mod springs;
mod waste;

const MAGIC: &[u8; 6] = b"anySky";
pub const VERSION: u16 = 26;
/// What the town does for its people: projects, the sick and the watch.
/// 25 added those who wait for the contractor, see `maintenance::decode`.
const SERVICES: u16 = 26;
/// Families, schools and apprenticeships.
const FAMILIES: u16 = 24;
/// Heaps, sweepers and the town office.
const COUNCIL: u16 = 23;
/// Bins, waste yards and their vans.
const WASTE: u16 = 22;
/// Veins, beam pumps and the beds of their streams.
const SPRINGS: u16 = 21;
/// Fusion chambers on five by five fields.
const CHAMBERS: u16 = 20;
/// Large dump trucks, for which carts make room, and their sheds.
const SHEDS: u16 = 19;
/// Construction companies and the stock in their trucks and at their sites.
const TRUCKS: u16 = 18;
/// Land that was filled in.
const RECLAIM: u16 = 17;
/// Printworks, reading boxes and their delivery schedule.
const DELIVERY: u16 = 16;
/// Steam roads acquired their own research topic.
const STEAM_ROAD_RESEARCH: u16 = 15;
/// Drones that are refitted one by one, and their research.
const DRONE_MODELS: u16 = 13;
/// Grades of voltage, each with its own masts and its own research.
const VOLTAGES: u16 = 12;
/// Roads over steam mains, the first masts, and carts that remember their way.
const INFRASTRUCTURE: u16 = 11;
/// Without seasons, crops, repairs, the telescope and the newspaper.
const PRE_SEASONS: u16 = 9;
/// Without the railway, and without other isles.
const FIRST: u16 = 1;
const SINGLE: u16 = 2;
/// Without crane ships, research ships, names and the lost isle.
const PLAIN: u16 = 3;
/// Without moods, wishes and inventions.
const DULL: u16 = 4;
/// Without the shared book of machine plans.
const STANDARD: u16 = 5;
/// The first three decorations reached only four fields.
const SHORT_SIGHT: u16 = 6;
/// Without punched cards.
const UNPUNCHED: u16 = 7;
/// Houses became better at once.
const HASTY: u16 = 8;
/// All ground at one height.
const LEVEL: u16 = 13;
/// Goods, needs, kinds, topics and places there were at that time.
const OLD: [usize; 5] = [15, 5, 25, 15, 1];
const THIRD: [usize; 5] = [25, 9, 48, 28, 8];
const FOURTH: [usize; 5] = [25, 9, 49, 28, 9];
const NINTH: [usize; 5] = [25, 9, 63, 30, 9];
const TENTH: [usize; 5] = [29, 9, 64, 30, 9];
const TWELFTH: [usize; 5] = [29, 9, 64, 33, 9];
const THIRTEENTH: [usize; 5] = [29, 9, 64, 36, 9];
const FOURTEENTH: [usize; 5] = [30, 9, 69, 42, 9];
const FIFTEENTH: [usize; 5] = [30, 9, 69, 43, 9];
const SIXTEENTH: [usize; 5] = [30, 9, 71, 43, 9];
const SEVENTEENTH: [usize; 5] = [32, 9, 74, 44, 9];
const EIGHTEENTH: [usize; 5] = [32, 9, 74, 47, 9];
const NINETEENTH: [usize; 5] = [32, 9, 75, 47, 9];
const TWENTIETH: [usize; 5] = [32, 9, 76, 49, 9];
const TWENTY_FIRST: [usize; 5] = [34, 9, 78, 51, 9];
const TWENTY_THIRD: [usize; 5] = [34, 9, 79, 51, 9];
const TWENTY_FOURTH: [usize; 5] = [34, 9, 82, 51, 9];
/// A hundred years. No honest world is older.
const LATEST: u64 = 3_155_760_000_000;
const MOST: i64 = 1_000_000_000_000;

struct Out(Vec<u8>);

impl Out {
    fn section(&mut self, bytes: Vec<u8>) {
        self.num(bytes.len() as u64);
        self.0.extend(bytes);
    }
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

/// The bytes and how many goods, needs, kinds, topics and places their game knew.
struct In<'a>(&'a [u8], [usize; 5]);

impl<'a> In<'a> {
    fn section(&mut self) -> Option<&'a [u8]> {
        let len = self.upto(self.0.len() as u64)? as usize;
        let (section, rest) = self.0.split_at_checked(len)?;
        self.0 = rest;
        Some(section)
    }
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
        let (g, n) = (self.upto(self.1[0] as u64)?, self.small(1000)?);
        Some(if g == 0 { None } else { Some((Good::from(g as u8 - 1)?, n)) })
    }
}

fn checksum(bytes: &[u8]) -> u32 {
    bytes.iter().fold(0x811C_9DC5, |h, b| (h ^ u32::from(*b)).wrapping_mul(0x0100_0193))
}

fn write_orders(o: &mut Out, w: &World) {
    for t in &w.orders {
        o.num(match t.deal { Deal::None => 0, Deal::Sell => 1, Deal::Buy => 2 });
        o.num(u64::from(t.level));
    }
}

/// Equal neighbours together: how many and what.
fn write_runs(o: &mut Out, mut list: impl Iterator<Item = u8>) {
    let Some(mut last) = list.next() else { return };
    let mut count = 1;
    for v in list {
        if v == last {
            count += 1;
            continue;
        }
        o.num(count);
        o.0.push(last);
        (last, count) = (v, 1);
    }
    o.num(count);
    o.0.push(last);
}
fn read_runs(i: &mut In, count: usize) -> Option<Vec<u8>> {
    let mut list = Vec::with_capacity(count);
    while list.len() < count {
        let n = i.upto((count - list.len()) as u64).filter(|n| *n > 0)? as usize;
        let (&v, rest) = i.0.split_first()?;
        i.0 = rest;
        list.resize(list.len() + n, v);
    }
    Some(list)
}

fn write_link(o: &mut Out, l: &Link) {
    [l.span as u64, u64::from(l.from), u64::from(l.to)].iter().for_each(|v| o.num(*v));
}
fn read_link(i: &mut In, w: &World) -> Option<Link> {
    let last = w.fields.len() as u64 - 1;
    let link = Link { span: SPANS[i.upto(2)? as usize], from: i.small(last)?, to: i.small(last)? };
    let [a, b] = link.ends();
    let long = between(a, b)?.0.len() as i32;
    (1..=link.span.long()).contains(&long).then_some(link)
}

// Most buildings have neither pupils nor an active training bonus.
fn write_school(o: &mut Out, state: Education) {
    let present = state != Education::default();
    o.num(u64::from(present));
    if present {
        for value in state.fields() { o.num(value); }
    }
}

fn read_school(i: &mut In, kind: Kind, version: u16) -> Option<Education> {
    if version < FAMILIES || i.upto(1)? == 0 { return Some(Education::default()); }
    let mut fields = [0; FIELD_COUNT];
    for value in &mut fields { *value = i.num()?; }
    Education::from_fields(fields).filter(|state| state.valid_for(kind))
}

fn write_isle(o: &mut Out, w: &World) {
    o.num(w.site as u64);
    o.num(u64::from(w.storm));
    o.section(super::maintenance::encode(&w.maintenance));
    w.stock.iter().for_each(|n| o.num((*n).max(0) as u64));
    write_orders(o, w);
    for f in &w.fields {
        let ground = match f.ground { Ground::Sky => 0, Ground::Rock => 1, Ground::Deck => 2, Ground::Water => 3 };
        let top = match f.top {
            Top::Free => 0,
            Top::Road => if f.paved { 12 } else { 1 },
            Top::Belt(s) => 2 + s,
            Top::Splitter(s) => 6 + s,
            Top::Rail => 10,
            Top::Crossing => if f.paved { 13 } else { 11 },
        };
        let lines = (f.above & (island::CABLE | island::PIPE)) << 6;
        let extra = match f.above & !(island::PIPE | island::CABLE) {
            0 => 0,
            island::BURIED => 2,
            island::PYLON => 3,
            flags if flags & island::LEGACY != 0 => 1,
            flags => 4 + u8::from(flags & island::HIGH != 0) + 2 * u8::from(flags & island::STATION != 0),
        };
        if extra == 0 {
            o.0.push(ground | top << 2 | lines);
        } else {
            // Top code 14 carries one extra byte on fields with new infrastructure.
            o.0.push(ground | 14 << 2 | lines);
            o.0.push(top | extra << 4);
        }
        if (2..10).contains(&top) {
            o.good(f.item.map(|t| (t.good, u16::from(t.stuck) | u16::from(t.from) << 1)));
            o.num(f.item.map_or(0, |t| t.since));
            o.num(u64::from(f.turn));
        }
    }
    write_runs(o, w.land.iter().copied());
    write_runs(o, w.fields.iter().map(|f| f.level | u8::from(f.posts) << 7));
    write_runs(o, w.fields.iter().map(|f| u8::from(f.dug) | u8::from(f.pond) << 1 | u8::from(f.made) << 2));
    o.num(w.links.len() as u64);
    w.links.iter().for_each(|l| write_link(o, l));
    o.num(w.digs.len() as u64);
    for d in &w.digs {
        o.num(u64::from(d.whole));
        let (kind, list) = match &d.task {
            Task::Ground { rock, corners } => (u64::from(*rock), corners),
            Task::Canal(fields) => (2, fields),
            Task::Tunnel(link, left) => {
                o.num(3);
                write_link(o, link);
                o.num(u64::from(*left));
                continue;
            }
            Task::Bore(at, left) => {
                [5, u64::from(*at), u64::from(*left)].iter().for_each(|v| o.num(*v));
                continue;
            }
            Task::Fill(fill) => {
                o.num(4);
                haul::write_fill(o, fill);
                continue;
            }
        };
        o.num(kind);
        o.num(list.len() as u64);
        for (at, level) in list {
            o.num(u64::from(*at));
            o.num(u64::from(*level));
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
            o.num(c.route.len() as u64);
            for &field in &c.route {
                o.num(u64::from(field));
            }
            o.num(c.waiting.map_or(0, |k| 1 + k as u64));
            if b.kind == Kind::Drones {
                o.num(u64::from(c.drone_level));
                o.num(u64::from(c.refit));
            }
        }
        o.num(u64::from(b.charge));
        o.num(u64::from(b.paused));
        o.num(b.relay.map_or(0, |r| u64::from(r.0) + 1));
        o.num(b.relay.map_or(0, |r| r.1 as u64));
        o.num(u64::from(b.quarter));
        o.num(u64::from(b.mood));
        o.num(b.plan.map_or(0, |n| u64::from(n) + 1));
        write_span(o, b.raise);
        if b.kind == Kind::Fusion { o.num(u64::from(b.small)); }
        write_school(o, b.education);
    }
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
    o.num(w.rules.len() as u64);
    for r in &w.rules {
        [r.good as u64, u64::from(r.above), u64::from(r.level), r.kind as u64, u64::from(r.on)].iter().for_each(|v| o.num(*v));
    }
    for d in &w.decks {
        o.num(d.cards.len() as u64);
        o.num(u64::from(d.spent));
        for c in &d.cards {
            write_sign(o, Some(c.when));
            write_sign(o, c.and);
            o.num(c.kind as u64);
            o.num(u64::from(c.on));
        }
    }
    let plea = w.plea.map_or([0; 3], |p| [p.until, u64::from(p.house), u64::from(p.what)]);
    let feast = w.feast.map_or([0; 2], |f| [f.until, u64::from(f.house)]);
    plea.iter().chain(&feast).for_each(|v| o.num(*v));
    write_bundles(o, w);
    springs::write(o, &w.springs);
    waste::write(o, &w.waste);
    council::write(o, &w.council);
    projects::write(o, &w.projects);
    annals::write(o, &w.annals);
    health::write(o, &w.health);
    security::write(o, &w.security);
}

fn write_bundles(o: &mut Out, w: &World) {
    let notice = |o: &mut Out, p: Option<Plea>| {
        o.num(p.map_or(0, |p| p.until));
        if let Some(p) = p {
            o.num(u64::from(p.house));
            o.num(u64::from(p.what));
        }
    };
    o.num(w.bundles.copies.len() as u64);
    for c in &w.bundles.copies {
        o.num(u64::from(c.reader));
        o.num(u64::from(c.number));
        notice(o, c.notice);
    }
    o.num(w.bundles.trips.iter().filter(|t| t.back > w.now).count() as u64);
    notice(o, w.bundles.notice);
    for t in w.bundles.trips.iter().filter(|t| t.back > w.now) {
        for n in [u64::from(t.press), u64::from(t.reader), u64::from(t.number), t.since, t.until, t.back, t.route.len() as u64] {
            o.num(n);
        }
        for &[x, y] in &t.route {
            o.num(island::index(x, y) as u64);
        }
    }
}

fn read_bundles(i: &mut In, w: &mut World) -> Option<()> {
    use super::delivery::{CopyAtBox, Delivery};
    use super::weather::DAY;
    let notice = |i: &mut In| -> Option<Option<Plea>> {
        let until = i.upto(LATEST)?;
        if until == 0 { return Some(None); }
        let house = i.small(65535)?;
        let what = i.upto(WISHES.len() as u64 - 1)? as u8;
        w.building(house).filter(|b| b.kind == Kind::House)?;
        Some(Some(Plea { house, what, until }))
    };
    let reader = |i: &mut In| {
        let n = i.small(65535)?;
        w.building(n).filter(|b| b.kind == Kind::ReadingBox)?;
        Some(n)
    };
    let mut bundles = super::delivery::Bundles::default();
    let boxes = w.count(Kind::ReadingBox) as u64;
    let mut seen = alloc::vec![false; w.buildings.len()];
    for _ in 0..i.upto(boxes)? {
        let reader = reader(i)?;
        if core::mem::replace(&mut seen[reader as usize], true) { return None; }
        let number = i.upto(u64::from(w.paper.number)).filter(|v| *v > 0)? as u32;
        bundles.copies.push(CopyAtBox { reader, number, notice: notice(i)? });
    }
    seen.fill(false);
    let count = i.upto(boxes)?;
    bundles.notice = notice(i)?;
    let dawn = w.now / DAY * DAY;
    let mut free = alloc::vec![dawn; w.buildings.len()];
    for _ in 0..count {
        let press = i.small(65535)?;
        w.building(press).filter(|b| b.kind == Kind::Printworks)?;
        let reader = reader(i)?;
        if core::mem::replace(&mut seen[reader as usize], true) { return None; }
        let number = i.upto(u64::from(w.paper.number)).filter(|v| *v > 0)? as u32;
        let since = i.upto(dawn + DAY)?;
        let until = i.upto(dawn + DAY)?;
        let back = i.upto(dawn + DAY)?;
        if since < free[press as usize] || since >= until || until >= back { return None; }
        free[press as usize] = back;
        let mut route = Vec::new();
        for _ in 0..i.upto(w.fields.len() as u64)? {
            route.push(island::place(i.upto(w.fields.len() as u64 - 1)? as usize));
        }
        if route.is_empty() || until - since != World::ride_time(route.len()) || back - until != until - since || back <= w.now { return None; }
        let ride = Delivery { number, press, reader, since, until, back, route };
        if !w.paper_route(&ride) { return None; }
        bundles.trips.push(ride);
    }
    w.bundles = bundles;
    Some(())
}

/// 0 is none, then storm, night and the goods.
fn write_sign(o: &mut Out, sign: Option<Sign>) {
    let Some(s) = sign else { return o.num(0) };
    o.num(match s.what { What::Storm => 1, What::Night => 2, What::Warning => 254, What::Good(g) => 3 + g as u64 });
    o.num(u64::from(s.above));
    o.num(u64::from(s.level));
}

fn write_span(o: &mut Out, span: Option<(u64, u64)>) {
    let (since, until) = span.map_or((0, 0), |s| (s.0, s.1 + 1));
    o.num(until);
    o.num(since);
}

/// The world is only borrowed as mutable to look at one isle after the other,
/// it is the same afterwards.
pub fn write(w: &mut World) -> Vec<u8> {
    let mut o = Out(Vec::new());
    o.0.extend_from_slice(MAGIC);
    o.0.extend_from_slice(&VERSION.to_le_bytes());
    for v in [u64::from(w.seed), w.now, w.crowns as u64, w.earned as u64, w.known] {
        o.num(v);
    }
    o.num(w.season_origin);
    o.section(super::crops::encode(&w.farming));
    o.section(super::observatory::encode(&w.observatory));
    o.section(super::paper::encode(&w.paper));
    w.made.iter().for_each(|n| o.num(*n));
    let (topic, since, until) = w.studying.map_or((0, 0, 0), |(t, a, b)| (t as u64 + 1, a, b));
    [topic, since, until].iter().for_each(|v| o.num(*v));
    o.num(w.plans.len() as u64);
    for p in &w.plans {
        o.num(p.name.len() as u64);
        o.0.extend_from_slice(p.name.as_bytes());
        let d = p.design;
        for n in [d.kind as u8, d.boiler, d.gears, d.tubes, d.board] {
            o.num(u64::from(n));
        }
    }
    o.num(w.isles.len() as u64);
    w.everywhere(|w| write_isle(&mut o, w));
    o.num(u64::from(w.here));
    w.settling.iter().chain(&w.flights).for_each(|s| write_span(&mut o, *s));
    w.flown.iter().for_each(|n| o.num(u64::from(*n)));
    o.num(u64::from(w.ending));
    let l = &w.lotse;
    l.modes.iter().for_each(|m| o.num(*m as u64));
    l.rounds.iter().chain(&[l.count, l.free, l.own, l.deeds]).for_each(|n| o.num(u64::from(*n)));
    o.num(w.ships.len() as u64);
    for s in &w.ships {
        let Some(s) = s else {
            o.num(0);
            continue;
        };
        for v in [1 + s.class as u64, u64::from(s.ends[0]), u64::from(s.ends[1]), u64::from(s.at), u64::from(s.stands), u64::from(s.new), s.since, s.until, u64::from(s.level), u64::from(s.trips)] {
            o.num(v);
        }
        s.load.iter().for_each(|n| o.num(u64::from(*n)));
        s.cargo.iter().for_each(|n| o.num(u64::from(*n)));
        o.num(u64::from(s.paint));
        o.num(u64::from(s.crest));
        o.num(s.name.len() as u64);
        o.0.extend_from_slice(s.name.as_bytes());
        let kit = s.kit.map_or([0; 3], |k| [k.kind as u64 + 1, u64::from(k.level), u64::from(k.people)]);
        kit.iter().for_each(|v| o.num(*v));
        if let Some(k) = s.kit {
            o.num(k.plan.map_or(0, |n| u64::from(n) + 1));
            o.num(u64::from(k.attachment));
            o.num(u64::from(k.service_mode));
            o.num(u64::from(k.electric));
            write_school(&mut o, k.education);
            if k.kind == Kind::Drones {
                for level in k.drone_levels { o.num(u64::from(level)); }
            }
        }
    }
    [w.soundings, w.ideas, w.sparks, w.memories].iter().for_each(|n| o.num(u64::from(*n)));
    let mut events: Vec<_> = w.calendar.heap.iter().map(|e| e.0).collect();
    events.sort_unstable();
    o.num(events.len() as u64);
    for (at, _, isle, event) in events {
        o.num(at);
        o.num(u64::from(isle));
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
            Event::Ship(n) => (9, n, 0),
            Event::Settle(n) => (10, u16::from(n), 0),
            Event::Flight(n) => (11, u16::from(n), 0),
            Event::Think => (12, 0, 0),
            Event::Raised(n) => (13, n, 0),
            Event::Paper(n) => (14, n, 0),
            Event::Truck(n, c) => (15, n, u32::from(c)),
            Event::Way(n, c) => (16, n, u32::from(c)),
            Event::Dowsed => (17, 0, 0),
            Event::Van(n) => (18, n, 0),
            Event::Swept(n) => (19, u16::from(n), 0),
            Event::Care(n) => (20, n, 0),
            Event::Rescue(n) => (21, n, 0),
            Event::Crime => (22, 0, 0),
            Event::Patrol(n) => (22, n, 1),
            Event::Sleuth(n) => (22, n, 2),
        };
        [kind, u64::from(a), u64::from(b)].iter().for_each(|v| o.num(*v));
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
    let old = version <= SINGLE;
    let mut i = In(&rest[2..], if old { OLD } else if version == PLAIN { THIRD } else if version == DULL { FOURTH } else if version <= PRE_SEASONS { NINTH } else if version < VOLTAGES { TENTH } else if version < DRONE_MODELS { TWELFTH } else if version <= LEVEL { THIRTEENTH } else if version < STEAM_ROAD_RESEARCH { FOURTEENTH } else if version < DELIVERY { FIFTEENTH } else if version < RECLAIM { SIXTEENTH } else if version < TRUCKS { SEVENTEENTH } else if version < SHEDS { EIGHTEENTH } else if version < SPRINGS { NINETEENTH } else if version < WASTE { TWENTIETH } else if version < COUNCIL { TWENTY_FIRST } else if version < FAMILIES { TWENTY_THIRD } else if version < SERVICES { TWENTY_FOURTH } else { [goods::COUNT, NEED, super::kinds::COUNT, research::COUNT, sites::COUNT] });
    let mut w = World::new(i.upto(u64::from(u32::MAX))? as u32);
    w.now = i.upto(LATEST)?;
    (w.crowns, w.earned) = (i.upto(MOST as u64)? as i64, i.upto(MOST as u64)? as i64);
    w.known = i.upto((1 << i.1[3]) - 1)?;
    if version > PRE_SEASONS {
        w.season_origin = i.upto(w.now)?;
        w.farming = super::crops::decode(i.section()?)?;
        w.observatory = super::observatory::decode(i.section()?)?;
        w.paper = super::paper::decode(i.section()?)?;
    } else {
        w.season_origin = w.now;
    }
    w.calendar = Calendar::default();
    if old {
        read_stock(&mut i, &mut w)?;
        read_made(&mut i, &mut w)?;
        read_orders(&mut i, &mut w)?;
        read_study(&mut i, &mut w)?;
        read_fields(&mut i, &mut w, version)?;
        read_buildings(&mut i, &mut w, version)?;
        read_calendar(&mut i, &mut w, true, version)?;
        read_trains(&mut i, &mut w, version == FIRST)?;
        let next = w.now + lotse::EVERY;
        w.calendar.push(next, 0, Event::Think);
    } else {
        read_made(&mut i, &mut w)?;
        read_study(&mut i, &mut w)?;
        if version > STANDARD {
            read_plans(&mut i, &mut w)?;
        }
        let count = i.upto(i.1[4] as u64).filter(|n| *n > 0)? as u8;
        for k in 0..count {
            let site = Site::from(i.upto(i.1[4] as u64 - 1)? as u8)?;
            if (site == Site::Home) != (k == 0) || (k > 0 && w.isle_at(site).is_some()) {
                return None;
            }
            if k > 0 {
                w.isles.push(Isle { site, fields: alloc::vec![island::Field::default(); (island::SIDE * island::SIDE) as usize], hands: [250; 4], ..Isle::default() });
            }
            w.enter(k);
            if version > PRE_SEASONS {
                w.storm = i.upto(3)? as u8;
                w.maintenance = super::maintenance::decode(i.section()?)?;
            }
            read_stock(&mut i, &mut w)?;
            read_orders(&mut i, &mut w)?;
            read_fields(&mut i, &mut w, version)?;
            read_buildings(&mut i, &mut w, version)?;
            w.restore_fusion_shutdowns()?;
            read_trains(&mut i, &mut w, false)?;
            w.rules.clear();
            for _ in 0..i.upto(lotse::RULES as u64)? {
                let rule = Rule { good: Good::from(i.upto(goods::COUNT as u64 - 1)? as u8)?, above: i.upto(1)? == 1, level: i.small(2000)?, kind: Kind::from(i.upto(super::kinds::COUNT as u64 - 1)? as u8)?, on: i.upto(1)? == 1 };
                w.rules.push(rule);
            }
            if version > UNPUNCHED {
                read_decks(&mut i, &mut w)?;
            }
            if version > DULL {
                let (until, house, what) = (i.upto(LATEST)?, i.small(65535)?, i.upto(WISHES.len() as u64 - 1)? as u8);
                w.plea = (until > 0).then_some(Plea { house, what, until });
                let (until, house) = (i.upto(LATEST)?, i.small(65535)?);
                w.feast = (until > 0).then_some(Feast { house, until });
            }
            if version >= DELIVERY { read_bundles(&mut i, &mut w)?; }
            w.springs = if version >= SPRINGS { springs::read(&mut i, &w)? } else { Default::default() };
            w.waste = if version >= WASTE { waste::read(&mut i, &w)? } else { Default::default() };
            w.council = if version >= COUNCIL { council::read(&mut i, &w)? } else { Default::default() };
            w.projects = if version >= SERVICES { projects::read(&mut i, &w)? } else { Default::default() };
            w.annals = if version >= SERVICES { annals::read(&mut i)? } else { Default::default() };
            w.health = if version >= SERVICES { health::read(&mut i, &w)? } else { Default::default() };
            w.security = if version >= SERVICES { security::read(&mut i, &w)? } else { Default::default() };
            // A school may have more places for one season.
            if !w.education_valid() { return None; }
        }
        let here = i.upto(u64::from(count) - 1)? as u8;
        w.enter(here);
        read_travels(&mut i, &mut w, version)?;
        read_calendar(&mut i, &mut w, false, version)?;
    }
    if !i.0.is_empty() || !w.sound_observatory() || (version >= DELIVERY && !scheduled_papers(&w)) {
        return None;
    }
    if version <= PRE_SEASONS { w.everywhere(|w| w.storm = w.storm_at(w.now)); }
    if version == SHORT_SIGHT {
        w.everywhere(World::extend_sight);
    }
    if version < CHAMBERS {
        w.everywhere(World::widen_chambers);
    }
    if version < SPRINGS { w.springs = Default::default(); }
    w.everywhere(World::lay_out);
    if version < SPRINGS { w.everywhere(World::lay_veins); }
    if version < FAMILIES {
        w.everywhere(|w| {
            for n in 0..w.buildings.len() as u16 {
                if w.building(n).is_some_and(|b| b.kind == Kind::House && b.people > 0) { w.birth(n); }
            }
        });
    }
    if version <= DULL {
        w.everywhere(World::look_around);
    }
    if version < WASTE {
        let mut towns = 0;
        w.everywhere(|w| towns += u32::from(w.living() >= super::waste::TOWN));
        if towns > 0 { w.notes.push(super::world::Note::Litter); }
    }
    Some(w)
}

/// A cancelled trip may leave a harmless calendar entry. Every pending
/// handover, however, needs the right box, island and instant in the heap.
fn scheduled_papers(w: &World) -> bool {
    let mut needed = alloc::collections::BTreeSet::new();
    for (k, isle) in w.isles.iter().enumerate() {
        let bundles = if k == w.here as usize { &w.bundles } else { &isle.bundles };
        for t in &bundles.trips {
            if t.until > w.now {
                needed.insert((t.until, k as u8, t.reader));
            }
        }
    }
    if !needed.is_empty() {
        for e in &w.calendar.heap {
            if let (at, _, k, Event::Paper(n)) = e.0 {
                needed.remove(&(at, k, n));
            }
        }
    }
    needed.is_empty()
}

fn read_decks(i: &mut In, w: &mut World) -> Option<()> {
    for (n, most) in cards::MOST.into_iter().enumerate() {
        let count = i.upto(most as u64)?;
        w.decks[n].cards.clear();
        w.decks[n].spent = i.upto(most as u64 * u64::from(cards::PACE[n]))? as u32;
        for _ in 0..count {
            let (when, and) = (read_sign(i)??, read_sign(i)?);
            let kind = Kind::from(i.upto(i.1[2] as u64 - 1)? as u8).filter(|k| k.carded())?;
            let card = Card { when, and, kind, on: i.upto(1)? == 1 };
            if (when.level & cards::SHUTTER != 0 && kind != Kind::Observatory)
                || and.is_some_and(|s| s.level & cards::SHUTTER != 0)
                || (n == cards::LARGE && and.is_some()) {
                return None;
            }
            w.decks[n].cards.push(card);
        }
    }
    Some(())
}
/// Nothing at all if the file is damaged, otherwise the condition or none.
fn read_sign(i: &mut In) -> Option<Option<Sign>> {
    let what = match i.upto(254)? {
        0 => return Some(None),
        1 => What::Storm,
        2 => What::Night,
        254 => What::Warning,
        n if n <= i.1[0] as u64 + 2 => What::Good(Good::from(n as u8 - 3)?),
        _ => return None,
    };
    let above = i.upto(1)? == 1;
    let level = i.small(u16::MAX.into())?;
    if level & !cards::SHUTTER > 2000 { return None; }
    Some(Some(Sign { what, above, level }))
}

fn read_plans(i: &mut In, w: &mut World) -> Option<()> {
    for _ in 0..i.upto(LIMIT as u64)? {
        let length = i.upto(4 * NAME as u64)? as usize;
        let (bytes, rest) = i.0.split_at_checked(length)?;
        let name = core::str::from_utf8(bytes).ok()?;
        if name.is_empty() || clean_name(name) != name || w.plans.iter().any(|p| p.name == name) {
            return None;
        }
        i.0 = rest;
        let design = Design {
            kind: Kind::from(i.upto(i.1[2] as u64 - 1)? as u8)?,
            boiler: i.upto(2)? as u8,
            gears: i.upto(2)? as u8,
            tubes: i.upto(2)? as u8,
            board: i.upto(2)? as u8,
        };
        if !design.valid() || design.kind.spec().needs.is_some_and(|t| !w.knows(t)) {
            return None;
        }
        w.plans.push(Plan { name: String::from(name), design });
    }
    Some(())
}

/// Both installed machines and machines hanging below a crane refer to
/// the same book. A plan must match the building that carries its number.
fn read_plan(i: &mut In, w: &World, kind: Kind) -> Option<Option<u8>> {
    let plan = i.upto(w.plans.len() as u64)?.checked_sub(1).map(|n| n as u8);
    if plan.is_some_and(|n| w.plans[usize::from(n)].design.kind != kind) {
        return None;
    }
    Some(plan)
}

fn read_stock(i: &mut In, w: &mut World) -> Option<()> {
    w.stock = [0; goods::COUNT];
    for n in w.stock.iter_mut().take(i.1[0]) {
        *n = i.upto(1_000_000)? as i32;
    }
    Some(())
}
fn read_made(i: &mut In, w: &mut World) -> Option<()> {
    for n in w.made.iter_mut().take(i.1[0]) {
        *n = i.upto(MOST as u64)?;
    }
    Some(())
}
fn read_orders(i: &mut In, w: &mut World) -> Option<()> {
    for t in w.orders.iter_mut().take(i.1[0]) {
        let deal = [Deal::None, Deal::Sell, Deal::Buy][i.upto(2)? as usize];
        *t = Order { deal, level: i.small(5000)? };
    }
    Some(())
}
fn read_study(i: &mut In, w: &mut World) -> Option<()> {
    let (topic, since, until) = (i.upto(i.1[3] as u64)?, i.upto(w.now)?, i.upto(LATEST)?);
    w.studying = if topic == 0 { None } else { Some((research::topic(topic as u8 - 1)?, since, until)) };
    Some(())
}

fn read_fields(i: &mut In, w: &mut World, version: u16) -> Option<()> {
    for f in w.fields.iter_mut() {
        let (&b, rest) = i.0.split_first()?;
        i.0 = rest;
        let mut top = b >> 2 & 15;
        let mut above = b >> 6;
        if top == 14 && version >= INFRASTRUCTURE {
            let (&extra, rest) = i.0.split_first()?;
            i.0 = rest;
            top = extra & 15;
            match extra >> 4 {
                code if top == 0 && above == island::CABLE && b & 3 != 3 => {
                    if version < VOLTAGES && code != 1 { return None; }
                    above |= match code {
                        1 => island::PYLON | island::LEGACY,
                        3 => island::PYLON,
                        4 => island::PYLON | island::MEDIUM,
                        5 => island::PYLON | island::HIGH,
                        6 => island::STATION | island::MEDIUM,
                        7 => island::STATION | island::HIGH,
                        _ => return None,
                    };
                }
                2 if matches!(top, 1 | 11 | 12 | 13) && above & island::PIPE != 0 => above |= island::BURIED,
                _ => return None,
            }
        }
        *f = island::Field {
            ground: [Ground::Sky, Ground::Rock, Ground::Deck, Ground::Water][(b & 3) as usize],
            top: match top {
                0 => Top::Free,
                1 | 12 => Top::Road,
                2..=5 => Top::Belt(top - 2),
                6..=9 => Top::Splitter(top - 6),
                10 => Top::Rail,
                11 | 13 => Top::Crossing,
                _ => return None,
            },
            above,
            paved: top >= 12,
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
    w.land = land::flat();
    if version <= LEVEL {
        w.fields.iter_mut().for_each(|f| f.level = land::BASE);
        return Some(());
    }
    w.land = read_runs(i, w.land.len())?;
    let levels = read_runs(i, w.fields.len())?;
    if w.land.iter().chain(&levels).any(|v| v & 127 > land::TOP) || w.land.iter().any(|v| *v > land::TOP) {
        return None;
    }
    for (f, v) in w.fields.iter_mut().zip(levels) {
        (f.level, f.posts) = (v & 127, v & 128 != 0);
    }
    let water = read_runs(i, w.fields.len())?;
    for (f, v) in w.fields.iter_mut().zip(water) {
        (f.dug, f.pond, f.made) = (v & 1 != 0, v & 2 != 0, v & 4 != 0);
        if v > if version < RECLAIM { 3 } else { 7 } || (v & 3 > 0 && f.ground != Ground::Water) || (f.made && f.ground == Ground::Sky) {
            return None;
        }
    }
    read_digs(i, w, version)
}

/// Links and what the excavators still have to do.
fn read_digs(i: &mut In, w: &mut World, version: u16) -> Option<()> {
    for _ in 0..i.upto(1000)? {
        let link = read_link(i, w)?;
        if ![link.from, link.to].iter().all(|n| w.fields[usize::from(*n)].top.road()) {
            return None;
        }
        w.links.push(link);
    }
    for _ in 0..i.upto(earth::JOBS as u64)? {
        let whole = i.upto(u64::from(u16::MAX))? as u32;
        let task = match i.upto(if version < RECLAIM { 3 } else if version < SPRINGS { 4 } else { 5 })? {
            5 => Task::Bore(i.small(w.fields.len() as u64 - 1)?, i.small(1000)?),
            4 => Task::Fill(haul::read_fill(i, w, version)?),
            3 => Task::Tunnel(read_link(i, w)?, i.small(1000)?),
            kind => {
                let most = if kind == 2 { w.fields.len() } else { w.land.len() } as u64;
                let mut list = Vec::new();
                for _ in 0..i.upto(most)? {
                    list.push((i.small(most - 1)?, i.upto(u64::from(land::TOP))? as u8));
                }
                if kind == 2 { Task::Canal(list) } else { Task::Ground { rock: kind == 1, corners: list } }
            }
        };
        w.digs.push(Dig { task, whole });
    }
    Some(())
}

fn read_buildings(i: &mut In, w: &mut World, version: u16) -> Option<()> {
    let count = i.upto(u64::from(u16::MAX) - 1)?;
    w.buildings.clear();
    for n in 0..count {
        let kind = i.upto(i.1[2] as u64)?;
        if kind == 0 {
            w.buildings.push(None);
            continue;
        }
        let side = island::SIDE as u64 - 1;
        let mut b = Building::new(Kind::from(kind as u8 - 1)?, i.upto(side)? as i32, i.upto(side)? as i32, i.upto(3)? as u8);
        b.on = i.upto(1)? == 1;
        let kinds = if version < SHEDS { 2 } else { b.has.len() };
        for n in b.has.iter_mut().take(kinds).chain(b.done.iter_mut().take(kinds)) {
            *n = i.small(1000)?;
        }
        b.stamp = i.upto(u64::from(u32::MAX))? as u32;
        // A tuned dust trap can work at 170 % on top of the Glass isle's triple output.
        let top_rate = if version >= FAMILIES { 5667 } else if version > STANDARD { 5100 } else { 4000 };
        b.rate = i.small(top_rate)?;
        let (some, left, since, rate) = (i.upto(1)?, i.upto(1_000_000_000)?, i.upto(w.now)?, i.small(top_rate)?);
        b.work = (some == 1).then_some(Work { left, since, rate });
        b.level = i.upto(4)?.max(1) as u8;
        if b.kind == Kind::Digger { haul::check_level(w, b.level)?; }
        if b.kind == Kind::Council && b.level > 2 { return None; }
        b.people = i.small(u64::from(beds(b.level)))?;
        b.content = i.upto((1 << i.1[1]) - 1)? as u16;
        for n in b.hunger.iter_mut().take(i.1[1]) {
            *n = i.upto(20_000)? as u32;
        }
        b.visit = i.upto(w.now + 1)?.checked_sub(1);
        for _ in 0..i.upto(4)? {
            let trip = [Trip::Idle, Trip::Out, Trip::Back][i.upto(2)? as usize];
            let (other, load) = (i.small(65535)?, i.load()?);
            let (since, until) = (i.upto(w.now)?, i.upto(LATEST)?);
            let mut cart = Cart { trip, other, load, since, until, ..Cart::default() };
            if version >= INFRASTRUCTURE {
                let fields = w.fields.len() as u64;
                let length = i.upto(i.0.len() as u64)?;
                for _ in 0..length {
                    cart.route.push(i.small(fields - 1)?);
                }
                cart.waiting = (i.upto(length)? as usize).checked_sub(1);
            }
            if b.kind == Kind::Drones {
                cart.drone_level = 1;
                if version >= DRONE_MODELS {
                    cart.drone_level = i.upto(4)? as u8;
                    cart.refit = i.upto(1)? != 0;
                    if cart.drone_level == 0 || cart.drone_level + u8::from(cart.refit) > w.drone_level().max(1)
                        || (cart.refit && cart.trip == Trip::Idle) { return None; }
                }
            }
            b.carts.push(cart);
        }
        if version > SINGLE {
            b.charge = {
                // How large the lake of a screw is turns out later.
                b.pool = u16::MAX;
                let most = super::energy::store(&b).map_or(0, |s| u64::from(s.0));
                b.pool = 0;
                i.upto(most)? as u32
            };
            b.paused = i.upto(u64::from(cards::STOPPED))? as u8;
        }
        if version > PLAIN {
            let (to, good) = (i.upto(i.1[4] as u64)?, i.upto(goods::COUNT as u64 - 1)?);
            b.relay = if to == 0 { None } else { Some((to as u8 - 1, Good::from(good as u8)?)) };
        }
        if version > DULL {
            (b.quarter, b.mood) = (i.upto(63)? as u8, i.upto(100)? as u8);
        }
        if version > STANDARD {
            b.plan = read_plan(i, w, b.kind)?;
        }
        if version > HASTY {
            b.raise = read_span(i, w.now)?;
            if b.raise.is_some() && (b.kind != Kind::House || b.level > 3) {
                return None;
            }
        }
        if b.kind == Kind::Fusion {
            b.small = version < CHAMBERS || i.upto(1)? == 1;
        }
        b.education = read_school(i, b.kind, version)?;
        let floor = w.field(b.x, b.y).level;
        for [x, y] in b.fields() {
            let f = w.fields.get_mut(if island::inside(x, y) { island::index(x, y) } else { usize::MAX })?;
            if f.building != 0 || f.level != floor || matches!(f.ground, Ground::Sky | Ground::Water) || f.top != Top::Free || f.above != 0 {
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
        let recipe = w.recipe(other);
        if let Some(b) = w.building_mut(other) {
            if let Some(k) = recipe.as_ref().and_then(|r| r.takes.iter().position(|t| t.0 == good)) {
                b.coming[k] = b.coming[k].checked_add(n)?;
            }
        }
    }
    Some(())
}

fn read_calendar(i: &mut In, w: &mut World, old: bool, version: u16) -> Option<()> {
    let isles = w.isles.len();
    let (mut ticks, mut minutes, mut thoughts) = ([0; sites::COUNT], [0; sites::COUNT], 0);
    let mut trucks = haul::scheduled(w)?;
    let mut vans = waste::scheduled(w);
    let mut sweeps = council::scheduled(w);
    let (mut cases, mut cars) = health::scheduled(w);
    let mut watch = security::scheduled(w);
    let mut walks = BTreeMap::new();
    w.everywhere(|w| { walks.extend(w.springs.walk.map(|d| (w.here, d.until))); });
    for _ in 0..i.upto(1_000_000)? {
        let at = i.num().filter(|t| (w.now..=LATEST).contains(t))?;
        let isle = if old { 0 } else { i.upto(isles as u64 - 1)? as u8 };
        let (kind, a, b) = (i.upto(if old { 8 } else if version < DELIVERY { 13 } else if version < TRUCKS { 14 } else if version < SHEDS { 15 } else if version < SPRINGS { 16 } else if version < WASTE { 17 } else if version < COUNCIL { 18 } else if version < SERVICES { 19 } else { 22 })?, i.small(65535)?, i.upto(u64::from(u32::MAX))? as u32);
        let small = u8::try_from(a).unwrap_or(u8::MAX);
        w.calendar.push(at, isle, match kind {
            0 => Event::Done(a, b),
            1 => Event::Belt(a),
            2 => Event::Cart(a, u8::try_from(b).ok()?),
            3 => Event::House(a),
            4 => { ticks[usize::from(isle)] += 1; Event::Weather }
            5 => { minutes[usize::from(isle)] += 1; Event::Minute }
            6 => Event::Trader(a),
            7 => Event::Studied,
            8 => Event::Train(a),
            9 => Event::Ship(a),
            10 => Event::Settle(small),
            11 => Event::Flight(small),
            12 => { thoughts += 1; Event::Think }
            13 => Event::Raised(a),
            14 => Event::Paper(a),
            16 => Event::Way(a, u8::try_from(b).ok()?),
            17 => { if walks.remove(&isle)? != at { return None; } Event::Dowsed }
            18 => { if vans.remove(&(isle, a))? != at { return None; } Event::Van(a) }
            19 => { if sweeps.remove(&(isle, small))? != at { return None; } Event::Swept(small) }
            20 => { if cases.remove(&(isle, a))? != at { return None; } Event::Care(a) }
            21 => { if cars.remove(&(isle, a))? != at { return None; } Event::Rescue(a) }
            22 => {
                if watch.remove(&(isle, u8::try_from(b).ok()?, a))? != at { return None; }
                match b { 0 => Event::Crime, 1 => Event::Patrol(a), _ => Event::Sleuth(a) }
            }
            _ => {
                let slot = u8::try_from(b).ok()?;
                if trucks.remove(&(isle, a, slot))? != at { return None; }
                Event::Truck(a, slot)
            }
        });
    }
    let once = |list: &[i32; sites::COUNT]| list.iter().enumerate().all(|(k, n)| *n == i32::from(k < isles));
    (trucks.is_empty() && walks.is_empty() && vans.is_empty() && sweeps.is_empty() && cases.is_empty() && cars.is_empty() && watch.is_empty() && once(&ticks) && once(&minutes) && thoughts == i32::from(!old)).then_some(())
}

fn read_trains(i: &mut In, w: &mut World, none: bool) -> Option<()> {
    w.trains.clear();
    for _ in 0..if none { 0 } else { i.upto(1000)? } {
        let t = i.upto(2)?;
        w.trains.push(if t == 0 { None } else { Some(train(i, w, t == 2)?) });
    }
    Some(())
}

fn read_span(i: &mut In, now: u64) -> Option<Option<(u64, u64)>> {
    let (until, since) = (i.upto(LATEST)?, i.upto(now)?);
    Some(until.checked_sub(1).map(|u| (since, u.max(since))))
}

/// Settlers, flights, LOTSE and ships.
fn read_travels(i: &mut In, w: &mut World, version: u16) -> Option<()> {
    for k in 0..i.1[4] {
        w.settling[k] = read_span(i, w.now)?;
    }
    for k in 0..space::COUNT {
        w.flights[k] = read_span(i, w.now)?;
    }
    for n in w.flown.iter_mut() {
        *n = i.upto(u64::from(u32::MAX))? as u32;
    }
    w.ending = i.upto(3)? as u8;
    for m in w.lotse.modes.iter_mut() {
        *m = [Mode::Off, Mode::Ask, Mode::Act][i.upto(2)? as usize];
    }
    let l = &mut w.lotse;
    for n in l.rounds.iter_mut().chain([&mut l.count, &mut l.free, &mut l.own, &mut l.deeds]) {
        *n = i.upto(u64::from(u32::MAX) / 2)? as u32;
    }
    let isles = w.isles.len() as u64;
    for _ in 0..i.upto(SHIPS as u64)? {
        let class = i.upto(CLASSES.len() as u64)? as u8;
        if class == 0 {
            w.ships.push(None);
            continue;
        }
        let mut s = Ship {
            class: Class::from(class - 1)?, ends: [i.upto(isles - 1)? as u8, i.upto(isles - 1)? as u8], at: i.upto(1)? as u8, stands: i.upto(1)? == 1, new: i.upto(1)? == 1,
            since: i.upto(w.now)?, until: i.upto(LATEST)?, level: i.upto(3)? as u8, trips: i.upto(u64::from(u32::MAX))? as u32, load: [0; goods::COUNT], cargo: [0; goods::COUNT],
            paint: (class - 1) % 4, crest: 0, name: String::new(), kit: None,
        };
        for n in s.load.iter_mut().take(i.1[0]) {
            *n = i.small(1000)?;
        }
        for n in s.cargo.iter_mut().take(i.1[0]) {
            *n = i.upto(2)? as u8;
        }
        if version > PLAIN {
            (s.paint, s.crest) = (i.upto(u64::from(PAINTS) - 1)? as u8, i.upto(u64::from(CRESTS) - 1)? as u8);
            let long = i.upto(4 * NAME as u64)? as usize;
            let (name, rest) = i.0.split_at_checked(long)?;
            s.name = clean_name(core::str::from_utf8(name).ok()?);
            i.0 = rest;
            let (kind, level, people) = (i.upto(i.1[2] as u64)? as u8, i.upto(4)?.max(1) as u8, i.small(100)?);
            if kind > 0 {
                let kind = Kind::from(kind - 1).filter(|k| k.lifts() && s.class == Class::Crane)?;
                if kind == Kind::Digger { haul::check_level(w, level)?; }
                if kind == Kind::Council && level > 2 { return None; }
                let plan = if version > STANDARD { read_plan(i, w, kind)? } else { None };
                let (attachment, service_mode, electric) = if version > PRE_SEASONS {
                    (i.upto(3)? as u8, i.upto(2)? as u8, i.upto(1)? == 1)
                } else { (0, 0, false) };
                let education = read_school(i, kind, version)?;
                if education != education.packed() || (education.children > 0 && people == 0) || education.until > w.now.saturating_add(4 * super::seasons::LENGTH) { return None; }
                let mut drone_levels = [1; 4];
                if version >= DRONE_MODELS && kind == Kind::Drones {
                    for level in &mut drone_levels {
                        *level = i.upto(u64::from(w.drone_level().max(1)))? as u8;
                        if *level == 0 { return None; }
                    }
                }
                s.kit = Some(Kit { education, kind, level, plan, drone_levels, attachment, service_mode, electric, people: people.min(if kind == Kind::House { beds(level) } else { 0 }) });
            }
        }
        if s.ends[0] == s.ends[1] || s.until < s.since || s.load.iter().map(|n| u32::from(*n)).sum::<u32>() > u32::from(s.space()) {
            return None;
        }
        w.ships.push(Some(s));
    }
    if version > PLAIN {
        w.soundings = i.upto(u64::from(u32::MAX))? as u32;
    }
    if version > DULL {
        w.ideas = i.upto((1 << ideas::COUNT) - 1)? as u32;
        w.sparks = i.upto(u64::from(w.riddle().unwrap_or(0)))? as u32;
    }
    if version > UNPUNCHED {
        w.memories = i.upto((1 << memory::COUNT) - 1)? as u32;
    }
    Some(())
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
    for n in t.load.iter_mut().take(i.1[0]) {
        *n = i.small(1000)?;
    }
    (t.count() <= Train::space(large)).then_some(t)
}
