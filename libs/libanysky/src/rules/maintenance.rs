//! Wear belongs to an island. Lines are identified by their anchor field, not
//! by a net number, which changes when the player extends another line.
use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec;
use alloc::vec::Vec;
use super::energy::Net;
use super::island::{self, index, place, SIDE, AROUND};
use super::research::Topic;
use super::world::Building;
use super::{Good, Kind, Refused, World};

mod calls;

const AREA: u16 = (SIDE * SIDE) as u16;
const MOBILE: u16 = u16::MAX;
const HELP: u16 = MOBILE - 1;
const START: u64 = 1_200_000;
const MINUTE: u64 = 60_000;
/// Maintenance jobs advance on the weather tick.
pub(super) const INTERVAL: u64 = 5_000;
pub const PRICE: i64 = 120;
const PATCH_TIME: u64 = 2 * MINUTE;
const BREAK: u8 = 20;
pub const FUSION_TRIP: u8 = 25;
/// The saved wear remainder also travels with a crane's cargo. Its top bit
/// records a shutdown even after a temporary patch raises health to 40.
const REVISION_BIT: u32 = 1 << 31;

pub(super) fn line_id(i: usize, power: bool) -> u16 {
    i as u16 + if power { 2 * AREA } else { AREA }
}

#[derive(Clone, Copy, PartialEq, Debug)]
struct Wear {
    health: u8,
    revision: bool,
    partial: u32,
    running: Option<u64>,
    waiting: u64,
}

impl Default for Wear {
    fn default() -> Self {
        Self { health: 100, revision: false, partial: 0, running: None, waiting: 0 }
    }
}

impl Wear {
    fn saved_partial(self) -> u32 {
        self.partial | if self.revision { REVISION_BIT } else { 0 }
    }

    fn from_saved(health: u8, saved_partial: u32, period: u32) -> Option<Self> {
        let revision = saved_partial & REVISION_BIT != 0;
        let partial = saved_partial & !REVISION_BIT;
        if health > 100 || partial >= period { return None; }
        // A tripped chamber can only have its shutdown health or a 40% patch.
        if revision && health >= FUSION_TRIP && health != 40 { return None; }
        Some(Self { health, revision, partial, ..Self::default() })
    }

    fn trip_fusion(&mut self, b: &mut Building) -> bool {
        if b.kind != Kind::Fusion || (self.health >= FUSION_TRIP && !self.revision) {
            return false;
        }
        self.revision = true;
        self.running = None;
        let was_on = b.on;
        b.on = false;
        b.paused = 0;
        was_on
    }

    fn restore(&mut self, now: u64, health: u8) {
        self.health = health;
        if health == 100 { self.revision = false; }
        self.partial = 0;
        self.waiting = now;
        if self.running.is_some() { self.running = Some(now); }
    }

    fn harm(&mut self, damage: u8, now: u64) {
        if self.health > 50 && self.health.saturating_sub(damage) <= 50 {
            self.waiting = now;
        }
        self.health = self.health.saturating_sub(damage);
    }

    /// Return true on the first sample with heavy damage.
    fn accrue(&mut self, now: u64, duration: u64) -> bool {
        let Some(last) = self.running.replace(now) else { return false };
        let old = self.health;
        let elapsed = now.saturating_sub(last) + u64::from(self.partial);
        self.partial = (elapsed % duration) as u32;
        self.harm((elapsed / duration).min(100) as u8, now);
        old > BREAK && self.health <= BREAK
    }
}

#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Shop {
    mode: u8,
    electric: bool,
}

#[derive(Clone, PartialEq, Debug)]
struct Job {
    road: Vec<u16>,
    crew: u16,
    target: u16,
    arrival: u64,
    finish: u64,
    back: u64,
    extra: Option<Good>,
}

#[derive(Default, Clone, PartialEq, Debug)]
pub struct Maintenance {
    wear: BTreeMap<u16, Wear>,
    shops: BTreeMap<u16, Shop>,
    jobs: Vec<Job>,
    /// Who waits for the contractor. All of them have paid.
    calls: Vec<u16>,
    forecast: Vec<u16>,
    warned: u64,
}

pub fn output(health: u8) -> i32 {
    match health { 0..=20 => 70, 21..=39 => 90, _ => 100 }
}

impl World {
    /// The anchor names the one opening in each damaged underground section.
    pub fn road_closed(&self, x: i32, y: i32) -> bool {
        self.field(x, y).above & island::BURIED != 0
            && self.condition(line_id(index(x, y), false)) <= BREAK
    }

    pub(crate) fn roadworks(&self) -> impl Iterator<Item = [i32; 2]> + '_ {
        self.maintenance.wear.range(AREA..2 * AREA).filter_map(|(&n, state)| {
            let i = usize::from(n - AREA);
            (state.health <= BREAK && self.fields[i].above & island::BURIED != 0).then(|| place(i))
        })
    }

    pub fn condition(&self, n: u16) -> u8 {
        self.maintenance.wear.get(&n).map_or(100, |h| h.health)
    }

    pub fn fusion_locked(&self, n: u16) -> bool {
        self.building(n).is_some_and(|b| b.kind == Kind::Fusion)
            && self.maintenance.wear.get(&n).is_some_and(|w| w.revision || w.health < FUSION_TRIP)
    }

    // Older saves can contain an operating chamber already below the threshold.
    pub(super) fn restore_fusion_shutdowns(&mut self) -> Option<()> {
        for (&n, wear) in self.maintenance.wear.range_mut(..AREA) {
            let building = self.buildings.get_mut(usize::from(n)).and_then(Option::as_mut);
            if let Some(b) = building.filter(|b| b.kind == Kind::Fusion) {
                wear.trip_fusion(b);
            } else if wear.revision {
                return None;
            }
        }
        Some(())
    }

    pub(super) fn efficiency(&self, n: u16) -> i32 {
        output(self.condition(n))
    }

    pub(super) fn line_efficiency(&self, net: &Net) -> i32 {
        net.sections.iter().map(|&n| self.efficiency(n)).min().unwrap_or(100)
    }

    pub fn maintainable(&self, n: u16) -> bool {
        if n >= AREA {
            return self.nets.iter().any(|t| t.sections.contains(&n));
        }
        self.building(n).is_some_and(|b| b.kind == Kind::Wind || b.kind.spec().recipe.is_some())
    }

    fn wears(&self) -> bool {
        self.now.saturating_sub(self.season_origin) >= START && self.knows(Topic::Mechanics)
    }

    // Events that change production settle the elapsed time at the old speed.
    pub(super) fn maintenance_work(&mut self, n: u16, working: bool) -> bool {
        if !self.wears() { return false; }
        let Some(b) = self.buildings.get_mut(usize::from(n)).and_then(Option::as_mut)
            .filter(|b| b.work.is_some() && b.kind != Kind::Observatory) else { return false };

        let wear = self.maintenance.wear.entry(n).or_default();
        wear.accrue(self.now, MINUTE);
        wear.running = working.then_some(self.now);
        let tripped = wear.trip_fusion(b);
        if tripped { self.count_hands(); }
        tripped
    }

    pub(super) fn maintenance_minute(&mut self) {
        if !self.wears() { return; }
        let mut changes = false;
        let mut tripped = false;
        let mut blocked = false;
        for (&id, wear) in &mut self.maintenance.wear {
            let old = output(wear.health);
            if wear.running.is_none() { continue; }
            let pipe = (AREA..2 * AREA).contains(&id);
            let broken = wear.accrue(self.now, if pipe { 2 * MINUTE } else { MINUTE });
            changes |= old != output(wear.health);
            if let Some(Some(b)) = self.buildings.get_mut(usize::from(id)) {
                tripped |= wear.trip_fusion(b);
            }
            if broken && pipe && self.fields[usize::from(id - AREA)].above & island::BURIED != 0 {
                wear.waiting = self.now;
                blocked = true;
            }
        }
        if blocked { self.refresh_traffic(); }
        if tripped { self.count_hands(); }
        if changes || tripped {
            self.share_energy();
        }
    }

    /// Keep one anchor per connected part of a line inside an eight-field
    /// square. Two parts may be joined outside it or through the same boiler.
    pub(super) fn section_anchor(&self, start: usize, line: u8, regions: &mut [usize]) -> usize {
        if regions[start] != usize::MAX { return regions[start]; }
        // Every tower and transformer has its own repair order. A damaged
        // high-voltage terminal cannot be serviced through a nearby cable.
        if line == island::CABLE && self.fields[start].above & (island::PYLON | island::STATION) != 0 {
            regions[start] = start;
            return start;
        }
        let [x, y] = place(start);
        // A riser joins the steam net, but maintenance on an overhead pipe
        // must never close a road further down the line.
        let layer = if line == island::PIPE { island::BURIED } else { island::PYLON | island::STATION | island::VOLTAGE };
        let mut stack = vec![start];
        regions[start] = start;
        while let Some(i) = stack.pop() {
            let [a, b] = place(i);
            for [dx, dy] in AROUND {
                let (nx, ny) = (a + dx, b + dy);
                if !island::inside(nx, ny) || nx / 8 != x / 8 || ny / 8 != y / 8 { continue; }
                let k = index(nx, ny);
                if regions[k] == usize::MAX && self.fields[k].above & line != 0
                    && self.fields[k].above & layer == self.fields[start].above & layer {
                    regions[k] = start;
                    stack.push(k);
                }
            }
        }
        start
    }

    /// Extending a worn line must not heal it or cancel an order. When joining
    /// two sections retain the worse condition and use the field as tie breaker.
    pub(super) fn prefer_anchor(&self, new: usize, old: usize, power: bool) -> bool {
        let rank = |i| {
            let id = line_id(i, power);
            (self.condition(id), !self.repair_busy(id), !self.maintenance.forecast.contains(&id),
                !self.maintenance.wear.contains_key(&id), i)
        };
        rank(new) < rank(old)
    }

    pub fn line_return(&self, x: i32, y: i32) -> i64 {
        let field = self.field(x, y);
        let mut value = 0;
        for (mask, power) in [(island::PIPE, false), (island::CABLE, true)] {
            if field.above & mask != 0 {
                let refund = if power { island::grid_price(field.above) } else { 2 };
                value += refund * i64::from(self.condition(line_id(index(x, y), power))) / 100;
            }
        }
        value
    }

    pub(super) fn maintenance_lines(&mut self) {
        let missing: Vec<_> = self.maintenance.wear.keys().chain(&self.maintenance.forecast).copied()
            .filter(|&n| n >= AREA && !self.maintainable(n)).collect();
        for n in missing {
            self.maintenance_remove(n);
        }
    }

    pub(super) fn maintenance_remove(&mut self, n: u16) {
        self.maintenance.wear.remove(&n);
        self.maintenance.shops.remove(&n);
        self.maintenance.forecast.retain(|&k| k != n);
        let _ = self.cancel_call(n);
        let mut jobs = core::mem::take(&mut self.maintenance.jobs);
        jobs.retain(|job| {
            if job.target != n && job.crew != n { return true; }
            if job.target != MOBILE {
                if job.crew == MOBILE {
                    self.crowns += PRICE;
                } else if job.crew != HELP {
                    self.stock[Good::Tool as usize] += 1;
                    if let Some(g) = job.extra { self.stock[g as usize] += 1; }
                }
            }
            false
        });
        self.maintenance.jobs = jobs;
    }

    pub(super) fn maintenance_pack(&mut self, n: u16) -> (u8, u32) {
        self.maintenance_work(n, false);
        let wear = self.maintenance.wear.get(&n).copied().unwrap_or_default();
        self.maintenance_remove(n);
        (wear.health, wear.saved_partial())
    }

    pub(super) fn maintenance_unpack(&mut self, n: u16, health: u8, partial: u32) {
        // Imported cargo has already passed valid_packed_wear.
        let mut wear = Wear::from_saved(health, partial, MINUTE as u32).unwrap();
        wear.waiting = self.now;
        if let Some(b) = self.building_mut(n) { wear.trip_fusion(b); }
        self.maintenance.wear.insert(n, wear);
        self.share_energy();
    }

    /// Sample line pressure, the wind shaft and the dome on the weather beat.
    pub(super) fn maintenance_weather(&mut self, old_storm: u8) {
        self.complete_repairs();
        if !self.wears() { return; }
        let now = self.now;
        let mut tripped = false;
        for i in 0..self.buildings.len() {
            let n = i as u16;
            let Some(b) = self.building(n) else { continue };
            let runs = match b.kind {
                Kind::Wind => b.on && b.rate > 0,
                Kind::Observatory => self.tracking(n),
                _ if b.work.is_some() => b.runs(),
                _ => continue,
            };
            let state = self.maintenance.wear.entry(n).or_default();
            if state.running.is_some() != runs {
                state.accrue(now, MINUTE);
                state.running = runs.then_some(now);
                if let Some(b) = &mut self.buildings[i] {
                    tripped |= state.trip_fusion(b);
                }
            }
        }
        if tripped { self.count_hands(); }
        let mut blocked = false;
        for net in self.nets.iter().filter(|net| !net.power) {
            let pressure = net.supply > 0;
            for &n in &net.sections {
                let state = self.maintenance.wear.entry(n).or_default();
                if state.running.is_some() != pressure {
                    if state.accrue(now, 2 * MINUTE) && self.fields[usize::from(n - AREA)].above & island::BURIED != 0 {
                        state.waiting = now;
                        blocked = true;
                    }
                    state.running = pressure.then_some(now);
                }
            }
        }
        if let Some((begin, _, strength)) = self.next_storm() {
            if strength >= 2 && begin <= now + 90_000 && begin > now && self.maintenance.warned != begin {
                self.maintenance.warned = begin;
                self.maintenance.forecast = self.storm_targets(begin, strength);
            }
        }
        if old_storm == 0 && self.storm >= 2 {
            let damage = if self.storm == 3 { 12 } else { 6 };
            for n in core::mem::take(&mut self.maintenance.forecast) {
                if self.maintainable(n) && !self.knows(Topic::Shield) {
                    self.maintenance.wear.entry(n).or_default().harm(damage, now);
                }
            }
        }
        if blocked { self.refresh_traffic(); }
        self.dispatch_shops();
    }

    fn storm_targets(&self, begin: u64, strength: u8) -> Vec<u16> {
        if self.knows(Topic::Shield) { return Vec::new(); }
        let cables = self.nets.iter().filter(|t| t.power).flat_map(|t| t.sections.iter().copied());
        let wind = self.all().filter(|(_, b)| b.kind == Kind::Wind).map(|(n, _)| n);
        let mut options: Vec<_> = cables.chain(wind).collect();
        options.sort_unstable_by_key(|&n| {
            let [x, y] = self.repair_position(n);
            let edge = AROUND.iter().any(|[dx,dy]| self.field(x + dx, y + dy).ground == island::Ground::Sky);
            let salt = self.seed ^ (begin as u32) ^ (u32::from(self.here) << 24);
            (!edge, crate::math::hash2(x, y, salt), n)
        });
        options.truncate(usize::from(strength - 1));
        options
    }

    pub fn repair_position(&self, n: u16) -> [i32; 2] {
        if n >= AREA {
            place((n % AREA) as usize)
        } else {
            self.building(n).map_or([0, 0], |b| [b.x, b.y])
        }
    }

    fn terminal(&self, n: u16) -> Option<u8> {
        if !(2 * AREA..3 * AREA).contains(&n) { return None; }
        let flags = self.fields.get(usize::from(n - 2 * AREA))?.above;
        if flags & (island::PYLON | island::STATION) == 0 { return None; }
        Some(if flags & island::LEGACY != 0 { flags | island::HIGH } else { flags })
    }

    pub fn check_repair_crew(&self, n: u16) -> Result<(), Refused> {
        if let Some(flags) = self.terminal(n) {
            let voltage = flags & island::VOLTAGE;
            if !self.qualified(voltage) { return Err(Refused::Electricians(voltage)); }
        }
        Ok(())
    }

    pub fn repair_label(&self, n: u16) -> &'static str {
        if let Some(flags) = self.terminal(n) {
            return island::grid_name(flags);
        }
        if n >= 2 * AREA { "Stromkabel" }
        else if n >= AREA && self.fields[usize::from(n - AREA)].above & island::BURIED != 0 { "Dampfrohr im Boden" }
        else if n >= AREA { "Dampfrohr" }
        else { self.building(n).map_or("Anlage", |b| b.kind.spec().name) }
    }

    pub fn repair_part(&self, n: u16) -> Option<Good> {
        if self.condition(n) >= 40 { return None; }
        Some(if n >= 2 * AREA { Good::Alloy }
        else if n >= AREA || self.building(n).is_some_and(|b| matches!(b.kind, Kind::Boiler | Kind::ElectricBoiler)) { Good::Steel }
        else { Good::Gear })
    }

    pub fn forecast_damage(&self, n: u16) -> u8 {
        if !self.maintenance.forecast.contains(&n) || self.knows(Topic::Shield) { return 0; }
        if self.storm_at(self.maintenance.warned) == 3 { 12 } else { 6 }
    }

    pub fn repair_list(&self) -> Vec<u16> {
        let mut list: Vec<u16> = self.maintenance.wear.iter().filter(|(_, w)| w.health <= 50).map(|(&n, _)| n).collect();
        for &n in &self.maintenance.forecast {
            if !list.contains(&n) { list.push(n); }
        }
        list.sort_unstable_by_key(|&n| (self.condition(n).saturating_sub(self.forecast_damage(n)), n));
        list
    }

    pub(super) fn restore_shop(&mut self, n: u16, mode: u8, electric: bool) {
        if mode > 0 || electric {
            self.maintenance.shops.insert(n, Shop { mode: mode.min(2), electric });
        }
    }

    pub fn repair_mode(&self, shop: u16) -> u8 {
        self.maintenance.shops.get(&shop).map_or(0, |s| s.mode)
    }

    pub fn electric_service(&self, shop: u16) -> bool {
        self.maintenance.shops.get(&shop).is_some_and(|s| s.electric)
    }

    pub fn repair_busy(&self, n: u16) -> bool {
        self.maintenance.jobs.iter().any(|job| job.target == n) || self.repair_place(n).is_some()
    }

    pub fn repair_status(&self, n: u16) -> Option<(&'static str, u64, u16)> {
        let job = self.maintenance.jobs.iter().find(|j| j.crew == n || j.target == n);
        if job.is_none() && (AREA..2 * AREA).contains(&n) {
            let [x, y] = self.repair_position(n);
            if self.road_closed(x, y) {
                let until = self.maintenance.wear[&n].waiting.saturating_add(PATCH_TIME);
                return Some(("Baustelle", until.saturating_sub(self.now).div_ceil(1000), n));
            }
        }
        if job.is_none() && self.repair_place(n).is_some() {
            return Some(("Wartet auf Fremddienst", self.call_eta(n).div_ceil(1000), n));
        }
        let j = job?;
        if self.now >= j.arrival && self.check_repair_crew(j.target).is_err() {
            return Some(("Wartet auf Fachpersonal", 0, j.target));
        }
        let (text, until) = if self.now < j.arrival {
            ("Unterwegs", j.arrival)
        } else if self.now < j.finish {
            ("In Arbeit", j.finish)
        } else {
            ("Rückfahrt", j.back)
        };
        Some((text, until.saturating_sub(self.now).div_ceil(1000), j.target))
    }

    pub fn repair_vehicles(&self) -> impl Iterator<Item = ([i32; 2], [i32; 2], f32)> + '_ {
        self.maintenance.jobs.iter().filter_map(|j| {
            let end = j.road.len().checked_sub(1)?;
            let travel = (j.back - j.finish).max(1);
            let away = if j.target == MOBILE { j.back.saturating_sub(self.now) } else {
                travel.saturating_sub(j.arrival.saturating_sub(self.now))
            };
            let step = away.min(travel) as f32 / travel as f32 * end as f32;
            let at = (step as usize).min(end);
            let from = place(j.road[at] as usize);
            let to = place(j.road[(at + 1).min(end)] as usize);
            Some((from, to, step - at as f32))
        })
    }

    pub fn repair_action(&mut self, n: u16, action: u8) -> Result<(), Refused> {
        if action == 3 || action == 4 {
            if self.building(n).is_none_or(|b| b.kind != Kind::RepairShop) { return Err(Refused::Nothing); }
            if action == 3 {
                let shop = self.maintenance.shops.entry(n).or_default();
                shop.mode = (shop.mode + 1) % 3;
            } else {
                if !self.knows(Topic::Signals) { return Err(Refused::Unknown); }
                if self.electric_service(n) { return Err(Refused::Busy); }
                self.pay(200, &[(Good::Alloy, 4), (Good::Tool, 2)])?;
                self.maintenance.shops.entry(n).or_default().electric = true;
            }
            return Ok(());
        }
        if action == 5 { return self.cancel_call(n); }
        if !self.maintainable(n) || self.condition(n) > 50 { return Err(Refused::Nothing); }
        if self.repair_busy(n) { return Err(Refused::Busy); }
        self.check_repair_crew(n)?;
        match action {
            0 => {
                let (crew, travel) = self.own_crew(n, true)?;
                self.send_repair(n, crew, travel);
            }
            1 => self.call(n)?,
            2 if self.condition(n) < 40 => {
                if self.maintenance.jobs.iter().any(|j| j.crew == HELP) { return Err(Refused::Busy); }
                self.send_repair(n, HELP, 0);
            }
            _ => return Err(Refused::Nothing),
        }
        Ok(())
    }

    pub fn repair_eta(&self, target: u16) -> Result<u64, Refused> {
        self.own_crew(target, true).map(|(_, trip)| trip)
    }

    fn own_crew(&self, target: u16, manual: bool) -> Result<(u16, u64), Refused> {
        self.check_repair_crew(target)?;
        let extra = self.repair_part(target);
        let reserve = if !manual && extra.is_none() { 2 } else { 0 };
        if self.stock[Good::Tool as usize] <= reserve { return Err(Refused::Missing(Good::Tool)); }
        if let Some(g) = extra.filter(|&g| self.stock[g as usize] < 1) {
            return Err(Refused::Missing(g));
        }
        let electricity = target >= 2 * AREA || self.building(target).is_some_and(|b| b.kind == Kind::Wind);
        let mut best = None;
        let mut refusal = Refused::NoTrack;
        for (crew, _) in self.all().filter(|(_, b)| b.kind == Kind::RepairShop && b.on && b.rate > 0) {
            if self.maintenance.jobs.iter().any(|j| j.crew == crew) {
                refusal = Refused::Busy;
                continue;
            }
            if !manual {
                match self.repair_mode(crew) {
                    0 if self.condition(target) >= 40 && !self.fusion_locked(target) => continue,
                    2 => continue,
                    _ => {}
                }
            }
            if electricity && !self.electric_service(crew) { continue; }
            if !self.all().any(|(_, d)| d.kind == Kind::Depot && d.reach.iter().any(|r| r.0 == crew)) { continue; }
            if let Some(road) = self.repair_way(crew, target) {
                let travel: u64 = road.iter().map(|&i| if self.fields[i as usize].paved {
                    super::carts::PAVED
                } else {
                    super::carts::PACE
                }).sum();
                let ms = travel.div_ceil(INTERVAL) * INTERVAL;
                best = Some(best.map_or((ms, crew), |previous| (ms, crew).min(previous)));
            }
        }
        best.map(|(ms, crew)| (crew, ms)).ok_or(refusal)
    }

    fn repair_way(&self, crew: u16, target: u16) -> Option<Vec<u16>> {
        let b = self.building(crew)?;
        let mut queue = VecDeque::new();
        let mut previous = vec![None; self.fields.len()];
        for ([x, y], _) in b.around() {
            if self.field(x, y).top.road() && !self.road_closed(x, y) {
                let k = index(x, y);
                queue.push_back(k);
                previous[k] = Some(k);
            }
        }
        let [tx, ty] = self.repair_position(target);
        while let Some(k) = queue.pop_front() {
            let [x, y] = place(k);
            let reaches = if target >= AREA {
                (x - tx).abs().max((y - ty).abs()) <= 2
            } else {
                AROUND.iter().any(|[dx, dy]| self.field(x + dx, y + dy).building == target + 1)
            };
            if reaches {
                let mut road = Vec::new();
                let mut i = k;
                loop {
                    road.push(i as u16);
                    let from = previous[i]?;
                    if from == i { break; }
                    i = from;
                }
                road.reverse();
                return Some(road);
            }
            for [dx, dy] in AROUND {
                let (a, b) = (x + dx, y + dy);
                if !island::inside(a, b) { continue; }
                let i = index(a, b);
                if previous[i].is_none() && self.fields[i].top.road() && !self.road_closed(a, b) {
                    previous[i] = Some(k);
                    queue.push_back(i);
                }
            }
        }
        None
    }

    fn dispatch_shops(&mut self) {
        if !self.all().any(|(n,b)| b.kind == Kind::RepairShop && b.on &&
            self.repair_mode(n) != 2 && !self.maintenance.jobs.iter().any(|j| j.crew == n)) {
            return;
        }
        let mut candidates = self.repair_list();
        candidates.retain(|&n| self.condition(n) <= 50 && !self.repair_busy(n));
        candidates.sort_unstable_by_key(|&n| {
            let health = self.condition(n);
            let supply = n >= AREA || self.building(n).is_some_and(|b| matches!(b.kind, Kind::Boiler | Kind::ElectricBoiler | Kind::Wind));
            let priority = if supply && health <= 20 { 0 } else if health < 40 { 1 } else { 2 };
            (priority, self.maintenance.wear[&n].waiting, n)
        });
        for target in candidates {
            if let Ok((crew, travel)) = self.own_crew(target, false) {
                self.send_repair(target, crew, travel);
            }
        }
    }

    fn send_repair(&mut self, target: u16, crew: u16, travel: u64) {
        let extra = self.repair_part(target);
        if crew < AREA {
            self.stock[Good::Tool as usize] -= 1;
            if let Some(good) = extra { self.stock[good as usize] -= 1; }
        }
        let duration = if crew == HELP { PATCH_TIME } else { self.repair_time(target) };
        let arrival = self.now + travel;
        let finish = arrival + duration;
        let back = if crew < AREA { finish + travel } else { finish };
        let road = if crew < AREA { self.repair_way(crew, target).unwrap_or_default() } else { Vec::new() };
        self.maintenance.jobs.push(Job { road, target, crew, arrival, finish, back, extra });
    }

    fn complete_repairs(&mut self) {
        // Even without a workshop or spare steel, a temporary patch must
        // reopen a cut-off street. A dispatched crew finishes its own job.
        let mut reopened = false;
        for (&id, state) in self.maintenance.wear.range_mut(AREA..2 * AREA) {
            if state.health <= BREAK && self.fields[usize::from(id - AREA)].above & island::BURIED != 0
                && self.now.saturating_sub(state.waiting) >= PATCH_TIME
                && !self.maintenance.jobs.iter().any(|j| j.target == id) {
                state.restore(self.now, 40);
                reopened = true;
            }
        }
        // Travel continues while the island looks for specialists. Once on
        // site, only staffed ticks count towards the repair.
        let mut jobs = core::mem::take(&mut self.maintenance.jobs);
        for job in &mut jobs {
            if job.target == MOBILE || job.arrival >= self.now { continue; }
            if self.check_repair_crew(job.target).is_err() {
                let pause = INTERVAL.min(self.now - job.arrival);
                job.finish += pause;
                job.back += pause;
                continue;
            }
            if job.finish > self.now { continue; }
            if let Some(state) = self.maintenance.wear.get_mut(&job.target) {
                reopened |= (AREA..2 * AREA).contains(&job.target) && state.health <= BREAK
                    && self.fields[usize::from(job.target - AREA)].above & island::BURIED != 0;
                state.restore(self.now, if job.crew == HELP { 40 } else { 100 });
            }
            job.target = MOBILE;
        }
        jobs.retain(|j| j.target != MOBILE || j.back > self.now);
        self.maintenance.jobs = jobs;
        self.next_call();
        if reopened { self.refresh_traffic(); }
    }
}

pub(super) fn valid_packed_wear(kind: Kind, health: u8, partial: u32) -> bool {
    Wear::from_saved(health, partial, MINUTE as u32)
        .is_some_and(|wear| !wear.revision || kind == Kind::Fusion)
}

pub fn encode(m: &Maintenance) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend(m.warned.to_le_bytes());
    out.push(m.forecast.len() as u8);
    for &id in &m.forecast { out.extend(id.to_le_bytes()); }
    out.extend((m.wear.len() as u16).to_le_bytes());
    for (&id, state) in &m.wear {
        out.extend(id.to_le_bytes());
        out.push(state.health);
        out.extend(state.saved_partial().to_le_bytes());
        out.extend(state.running.unwrap_or(u64::MAX).to_le_bytes());
        out.extend(state.waiting.to_le_bytes());
    }
    out.extend((m.shops.len() as u16).to_le_bytes());
    for (&id, shop) in &m.shops {
        out.extend(id.to_le_bytes());
        out.push(shop.mode);
        out.push(shop.electric as u8);
    }
    out.extend((m.jobs.len() as u16).to_le_bytes());
    for job in &m.jobs {
        out.extend((job.road.len() as u16).to_le_bytes());
        for &i in &job.road { out.extend(i.to_le_bytes()); }
        out.extend(job.crew.to_le_bytes());
        out.extend(job.target.to_le_bytes());
        out.extend(job.arrival.to_le_bytes());
        out.extend(job.finish.to_le_bytes());
        out.extend(job.back.to_le_bytes());
        out.push(job.extra.map_or(0, |g| g as u8 + 1));
    }
    out.extend((m.calls.len() as u16).to_le_bytes());
    for &id in &m.calls { out.extend(id.to_le_bytes()); }
    out
}

pub fn decode(mut bytes: &[u8]) -> Option<Maintenance> {
    fn take<const N: usize>(data: &mut &[u8]) -> Option<[u8; N]> {
        let (head, rest) = data.split_at_checked(N)?;
        *data = rest;
        head.try_into().ok()
    }
    let mut m = Maintenance { warned: u64::from_le_bytes(take(&mut bytes)?), ..Maintenance::default() };
    let [count] = take(&mut bytes)?;
    if count > 2 { return None; }
    for _ in 0..count {
        let id = u16::from_le_bytes(take(&mut bytes)?);
        if id >= 3 * AREA || m.forecast.contains(&id) { return None; }
        m.forecast.push(id);
    }
    for _ in 0..u16::from_le_bytes(take(&mut bytes)?) {
        let id = u16::from_le_bytes(take(&mut bytes)?);
        let [health] = take(&mut bytes)?;
        let saved_partial = u32::from_le_bytes(take(&mut bytes)?);
        let since = u64::from_le_bytes(take(&mut bytes)?);
        let running = (since != u64::MAX).then_some(since);
        let waiting = u64::from_le_bytes(take(&mut bytes)?);
        let period = if (AREA..2*AREA).contains(&id) { 120_000 } else { 60_000 };
        let mut wear = Wear::from_saved(health, saved_partial, period)?;
        if id >= 3*AREA || (wear.revision && id >= AREA) { return None; }
        wear.running = running;
        wear.waiting = waiting;
        if m.wear.insert(id, wear).is_some() { return None; }
    }
    for _ in 0..u16::from_le_bytes(take(&mut bytes)?) {
        let id = u16::from_le_bytes(take(&mut bytes)?);
        let [mode, electric] = take(&mut bytes)?;
        if id >= AREA || mode > 2 || electric > 1 { return None; }
        if m.shops.insert(id, Shop { mode, electric: electric != 0 }).is_some() { return None; }
    }
    for _ in 0..u16::from_le_bytes(take(&mut bytes)?) {
        let mut road = Vec::new();
        let fields = u16::from_le_bytes(take(&mut bytes)?);
        if fields > AREA { return None; }
        for _ in 0..fields {
            let i = u16::from_le_bytes(take(&mut bytes)?);
            if i >= AREA { return None; }
            road.push(i);
        }
        let crew = u16::from_le_bytes(take(&mut bytes)?);
        let target = u16::from_le_bytes(take(&mut bytes)?);
        let arrival = u64::from_le_bytes(take(&mut bytes)?);
        let finish = u64::from_le_bytes(take(&mut bytes)?);
        let back = u64::from_le_bytes(take(&mut bytes)?);
        let [part] = take(&mut bytes)?;
        let extra = if part == 0 { None } else { Some(Good::from(part - 1)?) };
        if crew >= AREA && crew != HELP && crew != MOBILE { return None; }
        if target != MOBILE && !m.wear.contains_key(&target) { return None; }
        if arrival > finish || finish > back || back > 3_155_760_000_000 { return None; }
        if m.jobs.iter().any(|j| j.crew == crew || (target != MOBILE && j.target == target)) { return None; }
        if !matches!(extra, None | Some(Good::Gear | Good::Alloy | Good::Steel)) { return None; }
        m.jobs.push(Job { road, crew, target, arrival, finish, back, extra });
    }
    // Before version 25 nobody could wait for the contractor.
    if !bytes.is_empty() {
        for _ in 0..u16::from_le_bytes(take(&mut bytes)?) {
            let id = u16::from_le_bytes(take(&mut bytes)?);
            if !World::valid_call(&m, id) { return None; }
            m.calls.push(id);
        }
    }
    bytes.is_empty().then_some(m)
}
