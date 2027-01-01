//! A telescope belongs to a building. A measured course belongs to the fleet.
use alloc::vec::Vec;
use super::goods::Good;
use super::goods::Good::{Brass, Core, Gear, Glass, Tool, Tube};
use super::lotse::{Mode, COST};
use super::space::Mission;
use super::world::{Note, World};
use super::{Kind, Refused};

pub const UPGRADE: u8 = 0;
pub const MANUAL: u8 = 1;
pub const PLAN: u8 = 2;
pub const REPEAT: u8 = 3;
pub const BLOCK: u8 = 4;
pub const LOTSE: u8 = 5;
pub const ACCEPT: u8 = 6;
pub const NEXT: u8 = 7;
pub const SELECT: u8 = 10;
pub const NAMES: [&str; 4] = ["Messingfernrohr", "Linsenfernrohr", "Uhrwerkteleskop", "Großer Refraktor"];
pub const TARGETS: [&str; 4] = ["Sternkatalog", "Mondkarte", "Sternbahn", "Asteroidenkurs"];
const SECONDS: [u16; 4] = [30, 60, 120, 180];

pub fn upgrade(level: u8) -> Option<(&'static [(Good, u16)], u64)> {
    match level {
        1 => Some((&[(Glass, 8), (Brass, 4)], 60_000)),
        2 => Some((&[(Gear, 4), (Brass, 6), (Tool, 2)], 120_000)),
        3 => Some((&[(Glass, 12), (Tube, 6), (Core, 2)], 180_000)),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Scope {
    pub level: u8,
    pub until: u64,
    pub enabled: bool,
    pub planner: bool,
    pub repeat: bool,
    pub first: u8,
    pub target: u8,
    pub seconds: [u16; 4],
    pub pages: [u32; 4],
    pub completed: u8,
    pub recorded: u64,
}

impl Default for Scope {
    fn default() -> Self {
        Self {
            level: 1, until: 0, enabled: true, planner: false, repeat: false,
            first: 0, target: 0, seconds: [0; 4], pages: [0; 4], completed: 0, recorded: 0,
        }
    }
}

impl Scope {
    pub fn duration(self) -> u16 { SECONDS[self.target as usize] }
    pub fn remaining(self) -> u16 { self.duration() - self.seconds[self.target as usize] }
    pub fn done(self, goal: u8) -> bool { goal >= self.level || (!self.repeat && self.completed & (1 << goal) != 0) }
    pub fn ready(&self, now: u64) -> bool { self.until <= now }
}

/// 255 marks a telescope slung under a crane. Its upgrade clock runs in world time.
const CRANE: u8 = 255;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Observatory {
    towers: Vec<(u8, u16, Scope)>,
    cargo: Vec<(u16, u8, u32)>,
    warnings: Vec<(u8, u64)>,
    releases: Vec<(u8, bool)>,
    pub course: bool,
    pub mode: Mode,
}

impl Observatory {
    fn set(&mut self, isle: u8, n: u16, scope: Scope) {
        if let Some(t) = self.towers.iter_mut().find(|t| t.0 == isle && t.1 == n) {
            t.2 = scope;
        } else {
            self.towers.push((isle, n, scope));
        }
    }

    pub(super) fn pack(&mut self, ship: u16, scope: Scope, (health, left): (u8, u32)) {
        if scope != Scope::default() {
            self.set(CRANE, ship, scope);
        }
        if (health, left) != (100, 0) {
            self.cargo.push((ship, health, left));
        }
    }

    pub(super) fn forget_crane(&mut self, ship: u16) {
        self.towers.retain(|t| t.0 != CRANE || t.1 != ship);
        self.cargo.retain(|t| t.0 != ship);
    }

    pub(super) fn computing(&self) -> i32 {
        let plans = self.towers.iter().filter(|t| t.0 != CRANE && t.2.planner).count();
        COST * (plans as i32 + i32::from(self.mode != Mode::Off && self.towers.iter().any(|t| t.0 != CRANE)))
    }
}

impl World {
    /// Check keys only after all islands, buildings and crane kits have been read.
    pub(super) fn sound_observatory(&self) -> bool {
        let isles = self.isles.len();
        let kit = |n| self.ship(n).and_then(|s| s.kit);
        self.observatory.towers.iter().all(|&(isle, n, s)| {
            if s.recorded > self.now || s.until > self.now.saturating_add(180_000) { return false; }
            if isle == CRANE { return kit(n).is_some_and(|k| k.kind == Kind::Observatory); }
            if isle as usize >= isles { return false; }
            let buildings = if isle == self.here { &self.buildings } else { &self.isles[isle as usize].buildings };
            buildings.get(n as usize).and_then(Option::as_ref).is_some_and(|b| b.kind == Kind::Observatory)
        }) && self.observatory.cargo.iter().all(|&(ship, health, partial)|
            kit(ship).is_some_and(|k| super::maintenance::valid_packed_wear(k.kind, health, partial)))
           && self.observatory.warnings.iter().all(|e| (e.0 as usize) < isles)
           && self.observatory.releases.iter().all(|e| (e.0 as usize) < isles)
    }

    pub fn scope(&self, n: u16) -> Scope {
        self.observatory.towers.iter().find(|t| t.0 == self.here && t.1 == n).map_or_else(Scope::default, |t| t.2)
    }
    pub(super) fn unpack_scope(&mut self, ship: u16, n: u16) {
        if let Some(t) = self.observatory.towers.iter_mut().find(|t| t.0 == CRANE && t.1 == ship) {
            (t.0, t.1) = (self.here, n);
        }
        if let Some(i) = self.observatory.cargo.iter().position(|t| t.0 == ship) {
            let (_, health, left) = self.observatory.cargo.remove(i);
            self.maintenance_unpack(n, health, left);
        }
    }
    pub(super) fn observatory_remove(&mut self, n: u16) {
        let here = self.here;
        self.observatory.towers.retain(|t| t.0 != here || t.1 != n);
    }

    pub(super) fn telescope(&mut self, n: u16, action: u8) -> Result<(), Refused> {
        if !self.building(n).is_some_and(|b| b.kind == Kind::Observatory) {
            return Err(Refused::Nothing);
        }
        let mut s = self.scope(n);
        match action {
            UPGRADE => {
                if s.until != 0 { return Err(Refused::Busy); }
                let (goods, time) = upgrade(s.level).ok_or(Refused::Nothing)?;
                self.pay(0, goods)?;
                s.until = self.now + time;
            }
            MANUAL => s.enabled = !s.enabled,
            PLAN => s.planner = !s.planner,
            REPEAT => s.repeat = !s.repeat,
            BLOCK => s.completed = 0,
            LOTSE => {
                if !self.knows(super::research::Topic::Lotse) { return Err(Refused::Unknown); }
                self.observatory.mode = match self.observatory.mode {
                    Mode::Off => Mode::Ask, Mode::Ask => Mode::Act, Mode::Act => Mode::Off,
                };
            }
            ACCEPT if self.sky_proposal() == Some(n) => {
                s.target = 3;
                s.completed &= !(1 << 3);
            }
            NEXT => {
                s.first = (s.first + 1) % s.level;
            }
            a if (SELECT..SELECT + s.level).contains(&a) => {
                s.first = a - SELECT;
                s.target = s.first;
                s.completed &= !(1 << s.target);
            }
            _ => return Err(Refused::Nothing),
        }
        self.observatory.set(self.here, n, s);
        Ok(())
    }

    pub(super) fn release_telescopes(&mut self, on: bool) {
        if let Some(t) = self.observatory.releases.iter_mut().find(|t| t.0 == self.here) {
            t.1 = on;
        } else {
            self.observatory.releases.push((self.here, on));
        }
    }
    pub fn observation_card(&self) -> Option<bool> {
        if !self.shutter_reader(super::cards::LARGE) && !self.shutter_reader(super::cards::SMALL) { return None; }
        self.observatory.releases.iter().find(|t| t.0 == self.here).map(|t| t.1)
    }

    pub fn weather_time(&self) -> u64 {
        if self.flew(Mission::Satellite) { return 600_000; }
        self.all().filter(|(n, b)| b.kind == Kind::Observatory && self.opened(*n))
            .map(|(n, _)| match self.condition(n) { 0..=20 => 90_000, 21..=39 => 120_000, _ => 180_000 })
            .max().unwrap_or(90_000)
    }
    /// A warning remains valid if the dome loses power before the storm.
    pub fn storm_warning(&self) -> u64 {
        let lead = self.weather_time();
        if let Some((start, _, _)) = self.next_storm() {
            if self.observatory.warnings.contains(&(self.here, start)) {
                return lead.max(start.saturating_sub(self.now));
            }
        }
        lead
    }
    pub fn island_warning(&self) -> bool {
        self.next_storm().is_some_and(|(start, _, _)| start <= self.now + self.storm_warning())
    }

    pub fn planner_online(&self) -> bool {
        let (supply, need) = self.thinking();
        supply >= need && supply > 0
    }
    fn dark_sky(&self) -> bool {
        self.site == super::sites::Site::Orbit || self.sun() == 0
    }
    fn free_course(&self, n: u16) -> bool {
        !self.observatory.course && !self.observatory.towers.iter().any(|&(isle, id, s)| {
            isle != CRANE && (isle, id) != (self.here, n) && s.target == 3 && s.seconds[3] > 0
        })
    }
    fn permitted(&self, n: u16, s: Scope) -> bool {
        s.enabled && self.observation_card() != Some(false) && self.opened(n) && s.ready(self.now)
    }
    pub fn sky_proposal(&self) -> Option<u16> {
        if self.observatory.mode == Mode::Off || !self.awake() || self.observatory.course { return None; }
        self.all().filter(|(_, b)| b.kind == Kind::Observatory).find_map(|(n, _)| {
            let s = self.scope(n);
            (s.level == 4 && self.permitted(n, s) && self.free_course(n) && !s.done(3)).then_some(n)
        })
    }
    pub fn tracking(&self, n: u16) -> bool {
        if !self.dark_sky() || self.storm != 0 || !self.building(n).is_some_and(|b| b.kind == Kind::Observatory) { return false; }
        let s = self.scope(n);
        self.permitted(n, s) && !s.done(s.target) && (s.target != 3 || self.free_course(n))
    }

    /// Called with the weather every five seconds on each island, including catch-up.
    pub(super) fn observatory_tick(&mut self) {
        if let Some((start, _, strength)) = self.next_storm() {
            if self.storm == 0 && start <= self.now + self.weather_time() && !self.observatory.warnings.contains(&(self.here, start)) {
                let here = self.here;
                self.observatory.warnings.retain(|e| e.0 != here);
                self.observatory.warnings.push((self.here, start));
                let note = Note::Storm(strength);
                if self.viewing() { self.say(note); } else { self.paper_note(note); }
            }
        }
        for n in 0..self.buildings.len() as u16 {
            if !self.building(n).is_some_and(|b| b.kind == Kind::Observatory) { continue; }
            let mut s = self.scope(n);
            if s.until > 0 && self.now >= s.until {
                s.until = 0;
                s.level += 1;
                self.observatory.set(self.here, n, s);
            }
            if !self.permitted(n, s) || !self.dark_sky() || self.storm != 0 { continue; }
            if planning_round(self.now) {
                let prev = s.target;
                if s.planner && self.planner_online() {
                    if let Some(t) = (0..s.level).map(|i| (s.first + i) % s.level)
                        .find(|&t| !s.done(t) && (t != 3 || self.free_course(n))) {
                        s.target = t;
                    }
                }
                if self.observatory.mode == Mode::Act && self.sky_proposal() == Some(n) {
                    s.target = 3;
                }
                if prev != s.target { self.observatory.set(self.here, n, s); }
            }
            if !self.tracking(n) { continue; }
            let t = s.target as usize;
            s.seconds[t] += 5;
            if s.seconds[t] >= SECONDS[t] {
                s.seconds[t] = 0;
                s.pages[t] = s.pages[t].saturating_add(1);
                s.recorded = self.now;
                s.completed |= 1 << t;
                if t == 3 { self.observatory.course = true; }
            }
            self.observatory.set(self.here, n, s);
        }
    }
}

/// Fixed width, little endian. The containing save section bounds all reads.
pub fn encode(state: &Observatory) -> Vec<u8> {
    let mut bytes = Vec::new();
    bytes.extend([state.course as u8, state.mode as u8]);
    bytes.extend((state.warnings.len() as u16).to_le_bytes());
    for &(isle, start) in &state.warnings {
        bytes.push(isle);
        bytes.extend(start.to_le_bytes());
    }
    bytes.extend((state.releases.len() as u16).to_le_bytes());
    for &(isle, on) in &state.releases { bytes.extend([isle, on as u8]); }
    bytes.extend((state.cargo.len() as u16).to_le_bytes());
    for &(ship, health, left) in &state.cargo {
        bytes.extend(ship.to_le_bytes());
        bytes.push(health);
        bytes.extend(left.to_le_bytes());
    }
    for &(isle, n, t) in &state.towers {
        bytes.push(isle);
        bytes.extend(n.to_le_bytes());
        bytes.extend([t.level, t.enabled as u8, t.planner as u8, t.repeat as u8, t.first, t.target, t.completed]);
        bytes.extend(t.until.to_le_bytes());
        bytes.extend(t.recorded.to_le_bytes());
        for seconds in t.seconds { bytes.extend(seconds.to_le_bytes()); }
        for pages in t.pages { bytes.extend(pages.to_le_bytes()); }
    }
    bytes
}

pub fn decode(bytes: &[u8]) -> Option<Observatory> {
    let mut bytes = bytes.iter().copied();
    macro_rules! read {
        ($t:ty) => {{
            let mut buf = [0u8; core::mem::size_of::<$t>()];
            for v in &mut buf { *v = bytes.next()?; }
            <$t>::from_le_bytes(buf)
        }};
    }
    macro_rules! flag {
        () => { match bytes.next()? { 0 => false, 1 => true, _ => return None } };
    }
    let course = flag!();
    let mode = [Mode::Off, Mode::Ask, Mode::Act].get(bytes.next()? as usize).copied()?;
    let mut state = Observatory { course, mode, ..Default::default() };
    for _ in 0..read!(u16) {
        let isle = bytes.next()?;
        if isle as usize >= super::sites::COUNT || state.warnings.iter().any(|w| w.0 == isle) { return None; }
        state.warnings.push((isle, read!(u64)));
    }
    for _ in 0..read!(u16) {
        let isle = bytes.next()?;
        if isle as usize >= super::sites::COUNT || state.releases.iter().any(|w| w.0 == isle) { return None; }
        state.releases.push((isle, flag!()));
    }
    for _ in 0..read!(u16) {
        let (ship, health, left) = (read!(u16), bytes.next()?, read!(u32));
        if health > 100 || ship as usize >= super::ships::MOST || state.cargo.iter().any(|e| e.0 == ship) { return None; }
        state.cargo.push((ship, health, left));
    }
    while bytes.len() > 0 {
        let (isle, n, level) = (bytes.next()?, read!(u16), bytes.next()?);
        if !(1..=4).contains(&level) || (isle != CRANE && isle as usize >= super::sites::COUNT) { return None; }
        let mut s = Scope {
            level, enabled: flag!(), planner: flag!(), repeat: flag!(),
            first: bytes.next()?, target: bytes.next()?, completed: bytes.next()?,
            until: read!(u64), recorded: read!(u64), ..Default::default()
        };
        if s.first >= level || s.target >= level || (level == 4 && s.until != 0) || s.completed >= 1 << level { return None; }
        for (seconds, duration) in s.seconds.iter_mut().zip(SECONDS) {
            *seconds = read!(u16);
            if *seconds >= duration { return None; }
        }
        for pages in &mut s.pages { *pages = read!(u32); }
        if s.seconds[level as usize..].iter().any(|v| *v != 0) || s.pages[level as usize..].iter().any(|v| *v > 0) {
            return None;
        }
        state.towers.push((isle, n, s));
    }
    // Preserve insertion order. A reload during an upgrade must yield the same bytes.
    let mut keys: Vec<_> = state.towers.iter().map(|t| (t.0,t.1)).collect();
    keys.sort_unstable();
    if keys.windows(2).any(|pair| pair[0] == pair[1]) { return None; }
    Some(state)
}

/// Newly settled islands start their weather clock at arbitrary offsets.
fn planning_round(now: u64) -> bool {
    now / 15_000 != now.saturating_sub(5_000) / 15_000
}

#[cfg(test)]
mod tests {
    #[test]
    fn computer_runs_once_each_quarter_minute_even_on_late_islands() {
        for offset in [0, 1, 1937, 4999] {
            let moments = (1..=12).map(|i| i*5_000 + offset).filter(|&at| super::planning_round(at));
            assert!(moments.eq((1..=4).map(|i| i*15_000 + offset)));
        }
    }
}
