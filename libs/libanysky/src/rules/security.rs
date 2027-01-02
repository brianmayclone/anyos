//! What happens in the dark. Once a town has two depots somebody looks at what
//! lies there without being needed. Lamps and guards keep most of them away,
//! patrols catch others on their way out. Whoever succeeds too often at one
//! place comes back with friends, and then an investigator has work to do.
//! Food, water, warmth and medicine are never touched.

use alloc::collections::{BTreeMap, VecDeque};
use alloc::vec::Vec;
use core::cmp::Reverse;

use super::annals::Line;
use super::goods::Good::{self, *};
use super::island::{index, inside, place, Ground};
use super::kinds::Kind;
use super::mood::apart;
use super::projects::Project;
use super::rides::{Ride, LOOK};
use super::sites::Site;
use super::time::Event;
use super::waste::Ways;
use super::weather::DAY;
use super::world::{Note, World};
use super::Refused;
use crate::math::hash;

/// What thieves take, and how much has to lie above the level of its order.
pub const PREY: [Good; 3] = [Steel, Brass, Gear];
pub const SPARE: i32 = 10;
/// Of a hundred nights, without and with a lamp at the gate.
pub const RISK: u32 = 20;
pub const LIT: u32 = 10;
/// How far a lamp is seen.
pub const SEEN: i32 = 3;
/// Pieces one thief carries away, and a whole gang.
pub const BAG: u16 = 1;
pub const SACKS: u16 = 3;
/// Thefts at one depot after which a gang takes an interest in it.
pub const GANG: u8 = 2;
/// Depots on the tour of one patrol.
pub const TOUR: usize = 3;
/// Milliseconds at the gate, on watch at a depot, scouting, and for an investigation.
const GRAB: u64 = 5000;
pub const STAND: u64 = 20_000;
const SCOUT: u64 = 90_000;
pub const INQUIRY: u64 = 60_000;
/// How long a field takes, in hundredths of what a cart needs.
const SNEAK: u32 = 220;
const FLIGHT: u32 = 140;
const FOOT: u32 = 200;
const CAR: u32 = 60;
/// Entries of the book of cases.
pub const FILES: usize = 12;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Phase {
    /// Waits where the way out of the isle is.
    Lurk,
    /// The gang only looks.
    Scout,
    Sneak,
    Grab,
    Flee,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Crime {
    pub depot: u16,
    pub gang: bool,
    pub phase: Phase,
    pub ride: Ride,
    /// Already out of the stock.
    pub loot: Option<(Good, u16)>,
    /// When it goes on, or when somebody catches them.
    pub next: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Beat {
    Depot(u16),
    /// After somebody who runs.
    Chase,
    Home,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Patrol {
    pub beat: Beat,
    /// On the way, or on watch if it is stuck.
    pub ride: Ride,
}

/// What an investigator looks into.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Trail {
    /// The shed where the loot is.
    Hide,
    /// Traces at the gate of a depot, the day before a burglary.
    Traces,
    Home,
}
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Sleuth {
    pub trail: Trail,
    pub ride: Ride,
}

/// A gang keeps its loot in a shed until the next night is over.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Hide {
    pub field: u16,
    pub depot: u16,
    pub loot: (Good, u16),
    pub until: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum End {
    /// Nothing worth it was there any more.
    Empty,
    /// Somebody stood at the gate, caught them on their way, or knew before.
    Prevented,
    Caught,
    Foiled,
    Stolen,
    Hidden,
    /// Loot from a shed that came back, or did not.
    Found,
    Gone,
}
pub const ENDS: [End; 8] = [End::Empty, End::Prevented, End::Caught, End::Foiled, End::Stolen, End::Hidden, End::Found, End::Gone];

/// One entry in the book of cases.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct File {
    pub when: u64,
    pub depot: u16,
    pub gang: bool,
    pub end: End,
    pub loot: Option<(Good, u16)>,
}

/// What the watch tells the player.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tale {
    /// Strangers were seen, nothing more.
    Shadows,
    Traces(u16),
    Case(End),
}

#[derive(Clone, PartialEq, Debug, Default)]
pub struct Security {
    /// Nights in which somebody could have come. The first one only warns.
    pub nights: u32,
    /// The night and the morning that began last, counted from one.
    pub dusk: u32,
    pub dawn: u32,
    pub crime: Option<Crime>,
    /// Depot: how often somebody got away with something.
    pub thefts: BTreeMap<u16, u8>,
    /// The depot a gang has looked at, and in which night.
    pub scouted: Option<(u16, u32)>,
    pub hide: Option<Hide>,
    /// Station: the depots of its patrol. Without any it takes the nearest one.
    pub tours: BTreeMap<u16, Vec<u16>>,
    pub patrols: BTreeMap<u16, Patrol>,
    pub sleuths: BTreeMap<u16, Sleuth>,
    /// What came back and found no room in the depots yet.
    pub vault: [u16; PREY.len()],
    pub files: VecDeque<File>,
}

/// Whether it is night. Nights are the second half of a day.
pub fn dark(now: u64) -> bool {
    now % DAY >= DAY / 2
}

impl World {
    /// Whether anybody would come at all: 30 people and two depots.
    pub fn tempting(&self) -> bool {
        self.site != Site::Orbit && self.count(Kind::Depot) > 1 && self.is_town()
    }
    /// What lies above the level of its standing order.
    pub fn excess(&self, good: Good) -> i32 {
        self.stock[good as usize] - i32::from(self.orders[good as usize].level)
    }
    /// What a thief would take tonight, and how much of it is there.
    pub fn prey(&self) -> Option<(Good, i32)> {
        PREY.into_iter().map(|g| (self.excess(g), Reverse(g as u8), g)).filter(|p| p.0 >= SPARE).max_by_key(|p| (p.0, p.1)).map(|p| (p.2, p.0))
    }
    pub fn lit(&self, depot: u16) -> bool {
        self.building(depot).is_some_and(|d| self.all().any(|(_, b)| b.kind == Kind::BrassLamp && b.on && apart(d, b) <= SEEN))
    }
    /// The depot somebody would choose: where most lies in the dark. What is lit counts half.
    pub fn target(&self) -> Option<u16> {
        let (_, much) = self.prey()?;
        self.all().filter(|(_, b)| b.kind == Kind::Depot).map(|(n, _)| (if self.lit(n) { much } else { 2 * much }, Reverse(n))).max().map(|t| t.1 .0)
    }
    /// What the night has in store for this isle, 0 to 99.
    pub fn roll(&self, night: u32) -> u32 {
        hash(hash(self.seed ^ 0x7E1F ^ (self.site as u32) << 24).wrapping_add(night)) % 100
    }
    /// Chance of a theft at this depot tonight, in hundredths.
    pub fn risk(&self, depot: u16) -> u32 {
        if !self.tempting() || self.target() != Some(depot) { return 0; }
        if self.lit(depot) { LIT } else { RISK }
    }
    /// Whether somebody stands at this depot who would stop a thief.
    pub fn guarded(&self, depot: u16) -> bool {
        dark(self.now) && self.projects.active.contains(&Some(Project::Watch(depot)))
            || self.security.patrols.values().any(|p| p.ride.stuck && p.beat == Beat::Depot(depot))
    }

    /// The nearest way off the isle: the door of a dock, or a road that ends at the sky.
    fn escape(&self, ways: &Ways) -> Option<usize> {
        let docks = self.all().filter(|(_, b)| b.kind == Kind::Dock).filter_map(|(n, _)| self.nearest(ways, n));
        let edge = (0..self.fields.len()).filter_map(|i| Some((ways.ms(i)?, i))).filter(|(_, i)| {
            let [x, y] = place(*i);
            (0..4).any(|k| { let [a, b] = World::neighbour(x, y, k); !inside(a, b) || self.fields[index(a, b)].ground == Ground::Sky })
        });
        docks.chain(edge).min().map(|e| e.1)
    }

    pub(super) fn security_minute(&mut self) {
        let today = (self.now / DAY) as u32 + 1;
        if self.security.dawn < today {
            self.security.dawn = today;
            self.close_day();
            self.daybreak();
        }
        if dark(self.now) && self.security.dusk < today {
            self.security.dusk = today;
            self.nightfall(today);
        }
        self.send_patrols();
        // What is left in a shed when its time is over is gone.
        let searched = self.security.sleuths.values().any(|s| s.trail == Trail::Hide && s.ride.stuck);
        if let Some(h) = self.security.hide.filter(|h| h.until <= self.now && !searched) {
            self.security.hide = None;
            self.book(Line::Lost, i64::from(h.loot.1));
            self.close_case(h.depot, true, End::Gone, Some(h.loot));
        }
        let room = self.room();
        for (k, good) in PREY.into_iter().enumerate() {
            let fits = (room - self.stock[good as usize]).clamp(0, i32::from(self.security.vault[k]));
            self.security.vault[k] -= fits as u16;
            self.stock[good as usize] += fits;
        }
    }

    fn nightfall(&mut self, night: u32) {
        if self.security.crime.is_some() { return; }
        // Who was here last night comes back with friends, whatever the dice say.
        if let Some((depot, _)) = self.security.scouted.take() {
            self.lurk(depot, true, Phase::Lurk, night);
            return;
        }
        if !self.tempting() { return; }
        self.security.nights += 1;
        if self.security.nights == 1 {
            self.say(Note::Watch(self.site, Tale::Shadows));
            return;
        }
        let known = self.security.thefts.iter().find(|t| *t.1 >= GANG).map(|t| *t.0);
        if let Some(depot) = known.filter(|_| self.security.hide.is_none()) {
            self.security.scouted = Some((depot, night));
            self.lurk(depot, true, Phase::Scout, night);
            return;
        }
        let Some(depot) = self.target() else { return };
        if self.roll(night) < self.risk(depot) { self.lurk(depot, false, Phase::Lurk, night); }
    }
    /// Somebody appears at the edge of the isle and waits for the right moment.
    fn lurk(&mut self, depot: u16, gang: bool, phase: Phase, night: u32) {
        let Some(b) = self.building(depot) else { return };
        let ways = self.ways(&self.street_doors(b));
        let Some(end) = self.escape(&ways) else { return };
        let at = if phase == Phase::Scout { self.nearest(&ways, depot).map_or(end, |d| d.1) } else { end };
        let wait = if phase == Phase::Scout { SCOUT } else { 20_000 + u64::from(hash(self.roll(night) ^ night) % 70) * 1000 };
        let ride = self.stand(at, wait);
        self.commit(Crime { depot, gang, phase, next: ride.until, ride, loot: None });
    }
    /// This is what goes on from now on.
    fn commit(&mut self, mut crime: Crime) {
        self.unschedule(|e| e == Event::Crime);
        if crime.phase == Phase::Flee {
            let meets = self.security.patrols.values().filter_map(|p| crime.ride.meets(&p.ride, self.now)).min();
            crime.next = meets.unwrap_or(crime.ride.until).min(crime.ride.until);
        }
        self.at(crime.next, Event::Crime);
        self.security.crime = Some(crime);
    }

    /// Thieves go on, or somebody has them.
    pub(super) fn crime(&mut self) {
        let Some(mut c) = self.security.crime.take() else { return };
        match c.phase {
            Phase::Scout => {}
            Phase::Lurk => {
                let here = c.ride.end();
                let ways = self.ways(&[here]);
                let Some((_, door)) = self.nearest(&ways, c.depot).filter(|_| self.building(c.depot).is_some_and(|b| b.kind == Kind::Depot)) else { return };
                self.book(Line::Attempts, 1);
                c.ride = self.ride(&ways, door, 0, SNEAK);
                (c.phase, c.next) = (Phase::Sneak, c.ride.until);
                self.commit(c);
            }
            Phase::Sneak | Phase::Grab if self.guarded(c.depot) => self.end_case(&c, End::Prevented),
            Phase::Sneak => {
                c.ride = self.stand(c.ride.end(), GRAB);
                (c.phase, c.next) = (Phase::Grab, c.ride.until);
                self.commit(c);
            }
            Phase::Grab => {
                let prey = self.prey().filter(|_| self.building(c.depot).is_some_and(|b| b.kind == Kind::Depot));
                let Some((good, much)) = prey else { return self.end_case(&c, End::Empty) };
                let ways = self.ways(&[c.ride.end()]);
                // The way out may be gone. Then they drop everything and hide until morning.
                let Some(end) = self.escape(&ways) else { return self.end_case(&c, End::Empty) };
                let n = (if c.gang { SACKS } else { BAG }).min(much as u16);
                self.stock[good as usize] -= i32::from(n);
                c.loot = Some((good, n));
                c.ride = self.ride(&ways, end, 0, FLIGHT);
                c.phase = Phase::Flee;
                self.commit(c);
                self.raise_alarm(end);
            }
            Phase::Flee => {
                let here = c.ride.field_at(self.now);
                if self.security.patrols.values().any(|p| p.ride.since <= self.now && p.ride.field_at(self.now) == here) {
                    if let Some((good, n)) = c.loot { self.bring_back(good, n); }
                    self.end_case(&c, End::Caught);
                } else if self.now < c.ride.until {
                    self.commit(c);
                } else if c.gang {
                    let night = self.now / DAY + 1;
                    self.security.hide = c.loot.map(|loot| Hide { field: c.ride.end() as u16, depot: c.depot, loot, until: (night + 1) * DAY });
                    self.end_case(&c, End::Hidden);
                } else {
                    self.book(Line::Lost, c.loot.map_or(0, |l| i64::from(l.1)));
                    if self.building(c.depot).is_some_and(|b| b.kind == Kind::Depot) {
                        let n = self.security.thefts.entry(c.depot).or_insert(0);
                        *n = n.saturating_add(1);
                    }
                    self.end_case(&c, End::Stolen);
                }
            }
        }
    }
    fn end_case(&mut self, c: &Crime, end: End) {
        if matches!(end, End::Prevented | End::Caught) { self.book(Line::Prevented, 1); }
        // After a gang was here the count begins anew.
        if c.gang { self.security.thefts.remove(&c.depot); }
        self.close_case(c.depot, c.gang, end, c.loot);
    }
    fn close_case(&mut self, depot: u16, gang: bool, end: End, loot: Option<(Good, u16)>) {
        let files = &mut self.security.files;
        files.truncate(FILES - 1);
        files.push_front(File { when: self.now, depot, gang, end, loot });
        self.say(Note::Watch(self.site, Tale::Case(end)));
    }
    /// Into the depots, or into the vault of the watch until there is room.
    fn bring_back(&mut self, good: Good, n: u16) {
        let fits = (self.room() - self.stock[good as usize]).clamp(0, i32::from(n));
        self.stock[good as usize] += fits;
        if let Some(k) = PREY.iter().position(|g| *g == good) { self.security.vault[k] += n - fits as u16; }
    }

    /// The depots a patrol looks after.
    pub fn beat_of(&self, station: u16) -> Vec<u16> {
        if let Some(t) = self.security.tours.get(&station).filter(|t| !t.is_empty()) { return t.clone(); }
        let Some(b) = self.building(station) else { return Vec::new() };
        let ways = self.ways(&self.street_doors(b));
        self.all().filter(|(_, b)| b.kind == Kind::Depot).filter_map(|(n, _)| Some((self.nearest(&ways, n)?.0, n))).min().map(|d| d.1).into_iter().collect()
    }
    pub(super) fn mark_depot(&mut self, station: u16, depot: u16) -> Result<(), Refused> {
        let is = |n: u16, kinds: &[Kind]| self.building(n).is_some_and(|b| kinds.contains(&b.kind));
        if !is(station, &[Kind::GuardPost, Kind::Precinct]) || !is(depot, &[Kind::Depot]) { return Err(Refused::Nothing); }
        let tour = self.security.tours.entry(station).or_default();
        if let Some(k) = tour.iter().position(|d| *d == depot) {
            tour.remove(k);
            if tour.is_empty() { self.security.tours.remove(&station); }
        } else if tour.len() >= TOUR {
            return Err(Refused::Tour);
        } else {
            tour.push(depot);
        }
        Ok(())
    }
    fn pace(&self, station: u16) -> u32 {
        if self.building(station).is_some_and(|b| b.kind == Kind::Precinct) { CAR } else { FOOT }
    }
    /// Whether patrols are on duty: from the first minute of the night until morning.
    fn on_duty(&self) -> bool {
        dark(self.now) && u64::from(self.security.dusk) == self.now / DAY + 1
    }
    /// Everybody who should be on duty and is not. Changes nothing if nothing else has changed.
    pub(super) fn send_patrols(&mut self) {
        if !self.on_duty() { return; }
        let idle: Vec<u16> = self.all().filter(|(n, b)| matches!(b.kind, Kind::GuardPost | Kind::Precinct) && b.on && !self.security.patrols.contains_key(n)).map(|(n, _)| n).collect();
        for n in idle {
            let Some(b) = self.building(n) else { continue };
            let ways = self.ways(&self.street_doors(b));
            if let Some(next) = self.next_beat(n, Beat::Home, &ways) { self.walk_beat(n, next); }
        }
    }
    /// From where these ways begin to the next depot of the tour.
    fn next_beat(&self, station: u16, last: Beat, ways: &Ways) -> Option<Patrol> {
        let tour = self.beat_of(station);
        let from = tour.iter().position(|d| last == Beat::Depot(*d)).map_or(0, |k| k + 1);
        (0..tour.len()).map(|k| tour[(from + k) % tour.len()]).find_map(|d| {
            let (_, door) = self.nearest(ways, d)?;
            Some(Patrol { beat: Beat::Depot(d), ride: if last == Beat::Depot(d) { self.stand(door, STAND) } else { self.ride(ways, door, 0, self.pace(station)) } })
        })
    }
    fn walk_beat(&mut self, station: u16, patrol: Patrol) {
        self.unschedule(|e| e == Event::Patrol(station));
        self.at(patrol.ride.until, Event::Patrol(station));
        self.security.patrols.insert(station, patrol);
        // Whoever runs may now run into them.
        if let Some(c) = self.security.crime.take_if(|c| c.phase == Phase::Flee) { self.commit(c); }
    }
    /// A patrol has arrived or has stood long enough.
    pub(super) fn patrol(&mut self, station: u16) {
        let Some(p) = self.security.patrols.remove(&station) else { return };
        let here = p.ride.end();
        if !p.ride.stuck {
            if p.beat == Beat::Home { return; }
            let ride = self.stand(here, STAND);
            return self.walk_beat(station, Patrol { beat: p.beat, ride });
        }
        let ways = self.ways(&[here]);
        if self.on_duty() && self.building(station).is_some_and(|b| b.on) {
            if let Some(next) = self.next_beat(station, p.beat, &ways) { return self.walk_beat(station, next); }
        }
        let ride = match self.nearest(&ways, station) {
            Some((_, door)) => self.ride(&ways, door, 0, self.pace(station)),
            None => self.stand(here, LOOK),
        };
        self.walk_beat(station, Patrol { beat: Beat::Home, ride });
    }
    /// The bell rings, and steam cars try to be at the way out first.
    fn raise_alarm(&mut self, end: usize) {
        let cars: Vec<u16> = self.all().filter(|(_, b)| b.kind == Kind::Precinct && b.on).map(|(n, _)| n).collect();
        for n in cars {
            let starts = match self.security.patrols.get(&n) {
                Some(p) => alloc::vec![usize::from(p.ride.field_at(self.now))],
                None => self.building(n).map_or(Vec::new(), |b| self.street_doors(b)),
            };
            let ways = self.ways(&starts);
            if !ways.reached(end) { continue; }
            let ride = self.ride(&ways, end, 0, CAR);
            self.walk_beat(n, Patrol { beat: Beat::Chase, ride });
        }
    }
    /// When a patrol is at this depot the next time, if it is on its way tonight.
    pub fn next_patrol(&self, depot: u16) -> Option<u64> {
        if !self.on_duty() { return None; }
        self.security.patrols.iter().filter_map(|(n, p)| {
            if p.beat == Beat::Depot(depot) { return Some(if p.ride.stuck { self.now } else { p.ride.until }); }
            let (mut at, mut here, mut last) = (p.ride.until + if p.ride.stuck { 0 } else { STAND }, p.ride.end(), p.beat);
            for _ in 0..TOUR {
                let next = self.next_beat(*n, last, &self.ways(&[here]))?;
                at += next.ride.until - self.now;
                if next.beat == Beat::Depot(depot) { return Some(at); }
                (here, last) = (next.ride.end(), next.beat);
                at += STAND;
            }
            None
        }).min()
    }

    fn daybreak(&mut self) {
        if let Some((depot, _)) = self.security.scouted { self.say(Note::Watch(self.site, Tale::Traces(depot))); }
        // Investigators without an order begin with what they find on their desk.
        let idle: Vec<u16> = self.all().filter(|(n, b)| b.kind == Kind::Precinct && b.on && !self.security.sleuths.contains_key(n)).map(|(n, _)| n).collect();
        for n in idle {
            for trail in [Trail::Hide, Trail::Traces] {
                if self.investigate(n, trail).is_ok() { break; }
            }
        }
    }
    /// Where this trail begins, if there is one.
    pub fn trail(&self, trail: Trail) -> Option<u16> {
        match trail {
            Trail::Hide => self.security.hide.map(|h| h.field),
            Trail::Traces => {
                let (depot, night) = self.security.scouted?;
                if (self.now / DAY) as u32 + 1 <= night { return None; }
                self.street_doors(self.building(depot)?).first().map(|i| *i as u16)
            }
            Trail::Home => None,
        }
    }
    pub fn can_investigate(&self, station: u16, trail: Trail) -> Result<(), Refused> {
        self.building(station).filter(|b| b.kind == Kind::Precinct && b.on).ok_or(Refused::Nothing)?;
        self.trail(trail).ok_or(Refused::Nothing)?;
        if self.security.sleuths.contains_key(&station) || self.security.sleuths.values().any(|s| s.trail == trail) { return Err(Refused::Case); }
        Ok(())
    }
    pub(super) fn investigate(&mut self, station: u16, trail: Trail) -> Result<(), Refused> {
        self.can_investigate(station, trail)?;
        let (Some(b), Some(goal)) = (self.building(station), self.trail(trail)) else { return Err(Refused::Nothing) };
        let ways = self.ways(&self.street_doors(b));
        if !ways.reached(usize::from(goal)) { return Err(Refused::Apart); }
        let ride = self.ride(&ways, usize::from(goal), 0, FOOT);
        self.follow(station, Sleuth { trail, ride });
        Ok(())
    }
    fn follow(&mut self, station: u16, sleuth: Sleuth) {
        self.at(sleuth.ride.until, Event::Sleuth(station));
        self.security.sleuths.insert(station, sleuth);
    }
    /// An investigator has arrived, or is done there.
    pub(super) fn sleuth(&mut self, station: u16) {
        let Some(s) = self.security.sleuths.remove(&station) else { return };
        let here = s.ride.end();
        if !s.ride.stuck {
            if s.trail == Trail::Home { return; }
            let ride = self.stand(here, INQUIRY);
            return self.follow(station, Sleuth { trail: s.trail, ride });
        }
        match s.trail {
            Trail::Hide => if let Some(h) = self.security.hide.take() {
                self.bring_back(h.loot.0, h.loot.1);
                self.close_case(h.depot, true, End::Found, Some(h.loot));
            },
            // Once they know that somebody waits for them they stay away.
            Trail::Traces => if let Some((depot, _)) = self.security.scouted.take() {
                self.security.thefts.remove(&depot);
                self.book(Line::Attempts, 1);
                self.book(Line::Prevented, 1);
                self.close_case(depot, true, End::Foiled, None);
            },
            Trail::Home => {}
        }
        let ways = self.ways(&[here]);
        let ride = match self.nearest(&ways, station) {
            Some((_, door)) => self.ride(&ways, door, 0, FOOT),
            None => self.stand(here, LOOK),
        };
        self.follow(station, Sleuth { trail: Trail::Home, ride });
    }

    /// A building is taken away.
    pub(super) fn security_remove(&mut self, n: u16) {
        let s = &mut self.security;
        s.tours.remove(&n);
        s.tours.values_mut().for_each(|t| t.retain(|d| *d != n));
        s.tours.retain(|_, t| !t.is_empty());
        s.thefts.remove(&n);
        if s.scouted.is_some_and(|d| d.0 == n) { s.scouted = None; }
        if s.crime.take_if(|c| c.depot == n && c.phase != Phase::Flee).is_some() { self.unschedule(|e| e == Event::Crime); }
        if self.security.patrols.remove(&n).is_some() { self.unschedule(|e| e == Event::Patrol(n)); }
        if self.security.sleuths.remove(&n).is_some() { self.unschedule(|e| e == Event::Sleuth(n)); }
    }
}

impl Security {
    /// Whether this depot is on the way of any patrol.
    pub fn beats(&self, w: &World, depot: u16) -> bool {
        w.all().any(|(n, b)| matches!(b.kind, Kind::GuardPost | Kind::Precinct) && b.on && w.beat_of(n).contains(&depot))
    }
    pub(super) fn sound(&self, w: &World) -> bool {
        let is = |n: u16, kinds: &[Kind]| w.building(n).is_some_and(|b| kinds.contains(&b.kind));
        let depot = |n: u16| is(n, &[Kind::Depot]);
        let today = w.now / DAY + 1;
        let prey = |l: (Good, u16)| PREY.contains(&l.0) && (1..=SACKS).contains(&l.1);
        u64::from(self.dusk) <= today && u64::from(self.dawn) <= today && self.files.len() <= FILES
            && self.files.iter().all(|f| f.when <= w.now)
            && self.crime.as_ref().is_none_or(|c| {
                let stands = matches!(c.phase, Phase::Lurk | Phase::Scout | Phase::Grab);
                c.ride.sound(w) && c.ride.stuck == stands && c.next >= w.now && c.next <= c.ride.until && (c.phase == Phase::Flee) == c.loot.is_some()
                    && (c.phase == Phase::Flee || c.next == c.ride.until && depot(c.depot)) && c.loot.is_none_or(prey)
            })
            && self.thefts.iter().all(|(n, k)| depot(*n) && *k > 0)
            && self.scouted.is_none_or(|(n, night)| depot(n) && u64::from(night) <= today)
            && self.hide.is_none_or(|h| usize::from(h.field) < w.fields.len() && prey(h.loot))
            && self.tours.iter().all(|(n, t)| is(*n, &[Kind::GuardPost, Kind::Precinct]) && (1..=TOUR).contains(&t.len()) && t.iter().enumerate().all(|(k, d)| depot(*d) && !t[..k].contains(d)))
            && self.patrols.iter().all(|(n, p)| is(*n, &[Kind::GuardPost, Kind::Precinct]) && p.ride.sound(w))
            && self.sleuths.iter().all(|(n, s)| is(*n, &[Kind::Precinct]) && s.ride.sound(w))
            && self.sleuths.values().enumerate().all(|(k, s)| s.trail == Trail::Home || !self.sleuths.values().take(k).any(|o| o.trail == s.trail))
    }
}
