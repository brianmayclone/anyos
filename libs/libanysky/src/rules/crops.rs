//! Crops and workshops share the ordinary recipe buffers. A change of product
//! waits for the previous load to leave. The soil record stays on its island.

use alloc::{collections::BTreeMap, vec::Vec};
use super::{Kind, Refused, World};
use super::goods::Good::*;
use super::kinds::Recipe;
use super::{ideas, island, people};

pub const NAMES: [&str; 5] = ["Getreide", "Kartoffeln", "Bohnen", "Flachs", "Brache"];
pub const TOOLS: [&str; 4] = ["Ohne Anbaugerät", "Saatwalze", "Käfersammler", "Dosierwagen"];
const KITCHEN: &[Recipe] = &[
    Recipe { ms: 6000, takes: &[(Potato, 2), (Water, 1)], gives: &[(Food, 2)] },
    Recipe { ms: 6000, takes: &[(Bean, 2), (Water, 1)], gives: &[(Food, 1)] },
];
const WEAVER: &[Recipe] = &[Recipe { ms: 8000, takes: &[(Flax, 2)], gives: &[(Cloth, 1)] }];
const PHARMACY: &[Recipe] = &[Recipe { ms: 12000, takes: &[(Herb, 2), (Glass, 1)], gives: &[(Spray, 2)] }];
const COMPOST: &[Recipe] = &[Recipe { ms: 16000, takes: &[(Organic, 2), (Water, 1)], gives: &[(Soil, 2)] }];
const ACRE: &[Recipe] = &[
    Recipe { ms: 12000, takes: &[(Water, 2)], gives: &[(Potato, 3)] },
    Recipe { ms: 12000, takes: &[(Water, 1)], gives: &[(Bean, 2)] },
    Recipe { ms: 12000, takes: &[(Water, 2)], gives: &[(Flax, 2)] },
];

pub fn alternatives(kind: Kind) -> &'static [Recipe] {
    match kind {
        Kind::Acre => ACRE,
        Kind::Kitchen => KITCHEN,
        Kind::Weaver => WEAVER,
        Kind::Pharmacy => PHARMACY,
        Kind::Composter => COMPOST,
        _ => &[],
    }
}

#[derive(Default, Clone, PartialEq, Eq, Debug)]
pub struct Farming {
    plots: BTreeMap<(u8, u16), Plot>,
}

#[derive(Default, Clone, Copy, PartialEq, Eq, Debug)]
struct Plot {
    /// Recipe of the goods inside the machine, even across season boundaries.
    active: u8,
    current: u8,
    next: u8,
    attachment: u8,
    rotate: bool,
    auto: bool,
    /// Soil history and the last season with a completed harvest.
    last: u8,
    streak: u8,
    season: Option<u64>,
    treated: Option<u64>,
    /// A crop that has been planted retains its yield until the round ends.
    planted: u64,
    planned: u64,
    idle_since: bool,
    percent: u8,
    rest: [u8; 4],
    rounds: u8,
    after_beans: bool,
}

#[derive(Default, Clone, Copy, Debug)]
pub struct CropStatus {
    pub current: u8,
    pub next: u8,
    pub streak: u8,
    pub last: u8,
    pub yield_percent: u8,
    pub forecast: u8,
    pub attachment: u8,
    pub treated: bool,
    pub auto: bool,
    pub rotate: bool,
}

fn base(streak: u8) -> u8 {
    match streak {
        0 | 1 => 100,
        2 => 90,
        3 => 70,
        _ => 50,
    }
}

impl Plot {
    fn repeats(&self, season: u64) -> u8 {
        if self.current == 4 { return 0; }
        if self.current != self.last { return 1; }
        if self.season == Some(season) { self.streak } else { (self.streak + 1).min(4) }
    }
    fn yield_now(&self, season: u64, attachment: u8) -> u8 {
        if self.current == 4 { return 0; }
        let yield_ = base(self.repeats(season));
        if yield_ >= 90 { return yield_; }
        if self.treated == Some(season) { 90 } else if attachment == 2 { (yield_ + 15).min(90) } else { yield_ }
    }
}

impl World {
    pub fn crop_speed(&self, n: u16) -> u16 {
        if self.building(n).is_some_and(|b| b.work.is_some()) {
            [1150, 1000, 1100, 1000][self.plot(n).planted as usize % 4]
        } else {
            self.season_speed()
        }
    }

    fn plot_key(&self, n: u16) -> Option<(u8, u16)> {
        let b = self.building(n)?;
        Some((self.here, island::index(b.x, b.y) as u16))
    }

    fn plot(&self, n: u16) -> Plot {
        self.plot_key(n).and_then(|key| self.farming.plots.get(&key)).copied().unwrap_or_default()
    }

    fn plot_mut(&mut self, n: u16) -> &mut Plot {
        let key = self.plot_key(n).unwrap();
        self.farming.plots.entry(key).or_default()
    }

    pub fn crop_status(&self, n: u16) -> CropStatus {
        let p = self.plot(n);
        let season = self.season_index();
        let yard = self.building(n).filter(|b| b.kind == Kind::Acre).and_then(|b| b.near.first()).copied().unwrap_or(n);
        let attachment = self.plot(yard).attachment;
        let streak = p.repeats(season);
        CropStatus {
            current: p.current, next: p.next, streak, last: p.last,
            yield_percent: p.yield_now(season, attachment),
            forecast: if p.next == 4 { 0 } else if p.next == p.current { base(streak + 1) } else { 100 },
            attachment, treated: p.treated == Some(season), auto: p.auto, rotate: p.rotate,
        }
    }

    /// The recipe in the building now, used by all three freight systems.
    pub fn recipe(&self, n: u16) -> Option<Recipe> {
        let b = self.building(n)?;
        self.island_recipe(self.here, b)
    }

    pub(super) fn island_recipe(&self, isle: u8, b: &super::world::Building) -> Option<Recipe> {
        let normal = b.kind.spec().recipe;
        if alternatives(b.kind).is_empty() { return normal; }
        let key = (isle, island::index(b.x, b.y) as u16);
        let mode = self.farming.plots.get(&key).map_or(0, |p| p.active);
        if mode == 0 { return normal; }
        alternatives(b.kind).get(usize::from(mode - 1)).copied()
    }

    fn medicine_needed(&self) -> bool {
        let kept = people::NEEDS.iter().position(|t| t.0 == Medicine).map_or(0, |i| self.kept[i]);
        self.stock[Medicine as usize] < kept.max(4)
    }

    /// Wait for a cart or belt to drain the old batch before changing the
    /// identity of the output slot. Return incompatible ingredients intact.
    pub(super) fn next_recipe(&mut self, n: u16) -> Option<Recipe> {
        let b = self.building(n)?;
        let kind = b.kind;
        if alternatives(kind).is_empty() { return kind.spec().recipe; }
        let p = self.plot(n);
        let mode = if kind == Kind::Pharmacy && self.medicine_needed() { 0 } else if kind == Kind::Composter { self.composts(b, p.active) } else { p.current };
        if p.active != mode {
            if b.work.is_some() || b.done != [0; 3] || b.coming != [0; 3] { return None; }
            let has = b.has;
            let old = self.recipe(n);
            let next = if mode == 0 { kind.spec().recipe } else { alternatives(kind).get(usize::from(mode - 1)).copied() };
            if let Some(r) = old {
                for (i, (good, _)) in r.takes.iter().enumerate() {
                    if next.is_none_or(|t| t.takes.get(i).is_none_or(|k| k.0 != *good)) {
                        self.stock[*good as usize] += i32::from(has[i]);
                        self.building_mut(n)?.has[i] = 0;
                    }
                }
            }
            self.plot_mut(n).active = mode;
        }
        let mut r = self.recipe(n)?;
        if self.irrigated(n) {
            r.takes = &[];
        } else if kind == Kind::Acre && (p.after_beans || p.last == 2) && mode != 2 && self.season_elapsed() < super::seasons::LENGTH / 3 && p.rounds % 2 == 1 {
            r.takes = &[(Water, 1)];
        }
        Some(r)
    }

    pub(super) fn planted(&mut self, n: u16) {
        if self.building(n).is_none_or(|b| b.kind != Kind::Acre) { return; }
        let season = self.season_index();
        let percent = self.crop_status(n).yield_percent;
        let p = self.plot_mut(n);
        p.planted = season;
        p.percent = percent;
        p.rounds ^= 1;
    }

    pub(super) fn harvest_recipe(&mut self, n: u16) -> Option<Recipe> {
        let mut r = self.recipe(n)?;
        if self.building(n)?.kind != Kind::Acre { return Some(r); }
        let p = self.plot_mut(n);
        let i = usize::from(p.active);
        if i >= 4 { return None; }
        if p.season != Some(p.planted) {
            p.streak = if p.last == p.active { (p.streak + 1).min(4) } else { 1 };
            p.season = Some(p.planted);
            p.last = p.active;
        }
        let (good, count) = r.gives[0];
        let units = count * u16::from(if p.percent == 0 { 100 } else { p.percent }) + u16::from(p.rest[i]);
        p.rest[i] = (units % 100) as u8;
        r.gives = match (good, units / 100) {
            (_, 0) => &[],
            (Grain, 1) => &[(Grain, 1)],
            (Grain, 2) => &[(Grain, 2)],
            (Potato, 1) => &[(Potato, 1)],
            (Potato, 2) => &[(Potato, 2)],
            (Bean, 1) => &[(Bean, 1)],
            (Flax, 1) => &[(Flax, 1)],
            _ => r.gives,
        };
        Some(r)
    }

    pub(super) fn restore_attachment(&mut self, n: u16, attachment: u8) {
        if attachment != 0 { self.plot_mut(n).attachment = attachment; }
    }

    pub fn farm_remove(&mut self, n: u16) {
        let Some(key) = self.plot_key(n) else { return };
        if let Some(p) = self.farming.plots.get_mut(&key) {
            *p = Plot { last: p.last, season: p.season, streak: p.streak, rest: p.rest, ..Plot::default() };
            if p.season.is_none() { self.farming.plots.remove(&key); }
        }
    }

    fn treat(&mut self, n: u16) -> Result<(), Refused> {
        let season = self.season_index();
        let status = self.crop_status(n);
        if status.streak < 3 || status.treated { return Err(Refused::Busy); }
        let second = if status.attachment == 3 {
            self.building(n).and_then(|b| b.near.first()).and_then(|yard| self.building(*yard)).and_then(|b| {
                b.near.iter().copied().find(|&a| a != n && self.crop_status(a).streak >= 3 && !self.crop_status(a).treated)
            })
        } else { None };
        self.pay(0, &[(Spray, 1)])?;
        self.plot_mut(n).treated = Some(season);
        if let Some(a) = second { self.plot_mut(a).treated = Some(season); }
        Ok(())
    }

    pub fn crop_action(&mut self, n: u16, action: u8) -> Result<(), Refused> {
        let b = self.building(n).ok_or(Refused::Nothing)?;
        let kind = b.kind;
        match kind {
            Kind::Acre if action <= 4 => {
                let first = self.plot(n).season.is_none() && b.work.is_none();
                let p = self.plot_mut(n);
                p.next = action;
                if first { p.current = action; p.idle_since = action == 4; }
                p.rotate = false;
            }
            Kind::Acre if action == 5 => return self.treat(n),
            Kind::Acre if action == 6 => {
                let p = self.plot_mut(n);
                p.auto = !p.auto;
            }
            Kind::TractorYard if action <= 3 => {
                if self.plot(n).attachment == action { return Ok(()); }
                if action != 0 {
                    if !self.invented(ideas::SEEDER + action - 1) { return Err(Refused::Unknown); }
                    self.pay(0, &[(Gear, 2), (Tool, 2)])?;
                }
                self.plot_mut(n).attachment = action;
            }
            Kind::TractorYard if action == 4 && self.plot(n).attachment == 1 => {
                let fields = b.near.clone();
                for (i, a) in fields.into_iter().enumerate() {
                    let free = self.plot(a).season.is_none() && self.building(a).is_some_and(|f| f.work.is_none());
                    let p = self.plot_mut(a);
                    let seed = (i % 3) as u8;
                    if free { p.current = seed; }
                    p.next = if free { (seed + 1) % 3 } else { seed };
                    p.rotate = true;
                    self.begin(a);
                }
            }
            // It decides by itself.
            Kind::Composter => return Err(Refused::Nothing),
            _ if action as usize <= alternatives(kind).len() && !alternatives(kind).is_empty() => {
                self.plot_mut(n).current = action;
            }
            _ => return Err(Refused::Nothing),
        }
        self.begin(n);
        Ok(())
    }

    pub(super) fn farm_minute(&mut self) {
        let season = self.season_index();
        let active: Vec<_> = self.all().filter(|(_, b)| !alternatives(b.kind).is_empty()).map(|(n, b)| (n, b.kind)).collect();
        for (n, kind) in active {
            if kind == Kind::Acre {
                let status = self.crop_status(n);
                let rotates = status.attachment == 1 && status.rotate;
                let p = self.plot_mut(n);
                let last = p.planned;
                if last != season {
                    if p.current == 4 && last.checked_add(1) == Some(season) && p.idle_since { p.streak = 0; p.last = 4; }
                    p.after_beans = p.last == 2 && p.current != 4;
                    p.current = p.next;
                    if rotates { p.next = (p.current + 1) % 3; }
                    p.rounds = 0;
                    p.planned = season;
                    p.idle_since = p.current == 4;
                }
                if p.auto && self.stock[Spray as usize] > 0 {
                    let _ = self.treat(n);
                }
            }
            self.begin(n);
        }
    }
}

/// Little-endian records. Keys are island and location, never a building slot.
pub fn encode(farming: &Farming) -> Vec<u8> {
    let mut bytes = Vec::new();
    for (&(isle, tile), p) in &farming.plots {
        bytes.push(isle);
        bytes.extend_from_slice(&tile.to_le_bytes());
        bytes.extend_from_slice(&[
            p.active, p.current, p.next, p.attachment, u8::from(p.rotate), u8::from(p.auto),
            p.last, p.streak, p.percent, p.rounds, u8::from(p.idle_since) | (u8::from(p.after_beans) << 1),
        ]);
        bytes.extend_from_slice(&p.rest);
        for value in [p.season.unwrap_or(u64::MAX), p.treated.unwrap_or(u64::MAX), p.planted, p.planned] {
            bytes.extend_from_slice(&value.to_le_bytes());
        }
    }
    bytes
}

pub fn decode(bytes: &[u8]) -> Option<Farming> {
    const RECORD: usize = 50;
    if bytes.len() % RECORD != 0 { return None; }
    let mut farming = Farming::default();
    for row in bytes.chunks_exact(RECORD) {
        let tile = u16::from_le_bytes([row[1], row[2]]);
        if usize::from(row[0]) >= super::sites::COUNT || usize::from(tile) >= (island::SIDE * island::SIDE) as usize
            || row[3] > 4 || row[4] > 4 || row[5] > 4 || row[6] > 3 || row[7] > 1 || row[8] > 1
            || row[9] > 4 || row[10] > 4 || row[11] > 100 || row[12] > 1 || row[13] > 3
            || row[14..18].iter().any(|&v| v >= 100) { return None; }
        let number = |i: usize| u64::from_le_bytes(row[i..i+8].try_into().unwrap());
        let opt = |i| (number(i) != u64::MAX).then_some(number(i));
        let p = Plot {
            active: row[3], current: row[4], next: row[5], attachment: row[6], rotate: row[7] != 0, auto: row[8] != 0,
            last: row[9], streak: row[10], percent: row[11], rounds: row[12], idle_since: row[13] & 1 == 1, after_beans: row[13] & 2 != 0,
            rest: row[14..18].try_into().ok()?, season: opt(18), treated: opt(26), planted: number(34), planned: number(42),
        };
        if farming.plots.insert((row[0], tile), p).is_some() { return None; }
    }
    Some(farming)
}
