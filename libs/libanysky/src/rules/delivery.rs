//! One bundle of morning papers per island. A press sends one cyclist, who
//! comes back for the next copy. Arrival is a function of game time, so the
//! same timetable works for a live town and for catch-up after loading.

use alloc::vec;
use alloc::vec::Vec;

use super::goods::Good;
use super::kinds::Kind;
use super::pleas::Plea;
use super::sites::Site;
use super::time::Event;
use super::weather::DAY;
use super::world::{Building, Note, World};

#[derive(Default)]
pub(super) struct Bundles {
    pub copies: Vec<CopyAtBox>,
    /// The local notice at the time of printing, even when the front page
    /// carried a classified from another island.
    pub notice: Option<Plea>,
    pub trips: Vec<Delivery>,
}

pub(super) struct CopyAtBox {
    pub reader: u16,
    pub number: u32,
    pub notice: Option<Plea>,
}

/// One round trip, including the time that the rider spends coming back.
pub struct Delivery {
    pub number: u32,
    pub press: u16,
    pub reader: u16,
    pub since: u64,
    pub until: u64,
    pub back: u64,
    /// Frozen when the morning bundle leaves the press.
    pub route: Vec<[i32; 2]>,
}

impl Bundles {
    pub(super) fn razed(&mut self, n: u16) {
        self.trips.retain(|t| t.press != n && t.reader != n);
        self.copies.retain(|c| c.reader != n);
        for c in &mut self.copies {
            if c.notice.is_some_and(|p| p.house == n) {
                c.notice = None;
            }
        }
        if self.notice.is_some_and(|p| p.house == n) {
            self.notice = None;
        }
    }
}

fn ready_press(b: &Building) -> bool {
    b.kind == Kind::Printworks && b.on && b.runs()
}

impl World {
    /// The global switch also stops the drive and the steam sounds.
    pub fn running(&self, b: &Building) -> bool {
        b.runs() && (b.kind != Kind::Printworks || self.paper.press_on)
    }

    /// The original door press still works in old towns. Once either part
    /// of a distribution network is built, only that network prints here.
    pub fn home_press(&self) -> bool {
        self.buildings_of(0).any(|b| b.kind == Kind::Makerspace && b.on)
            && !self.buildings_of(0).any(|b| matches!(b.kind, Kind::Printworks | Kind::ReadingBox))
    }

    pub fn paper_workshop(&self) -> bool {
        self.home_press() || self.everyone().any(ready_press)
    }

    pub fn press_reach(&self, n: u16) -> usize {
        self.building(n).filter(|b| b.kind == Kind::Printworks).map_or(0, |b| b.reach.len())
    }

    pub fn box_connected(&self, n: u16) -> bool {
        self.all().any(|(_, b)| b.kind == Kind::Printworks && b.reach.iter().any(|r| r.0 == n))
    }

    /// A thousand milliseconds loading the copy and 400 per road field.
    pub(super) fn ride_time(fields: usize) -> u64 {
        1000 + fields as u64 * 400
    }

    /// Outbound and return rides on the island in view.
    pub fn deliveries(&self) -> impl Iterator<Item = &Delivery> {
        self.bundles.trips.iter().filter(|t| t.since <= self.now && self.now < t.back)
    }

    pub(crate) fn filled_boxes(&self) -> impl Iterator<Item = u16> + '_ {
        self.bundles.copies.iter().map(|c| c.reader)
    }

    fn box_trip(&self, n: u16) -> Option<&Delivery> {
        self.bundles.trips.iter().find(|t| t.reader == n)
    }

    /// Scheduled arrival, while the paper is still on its way.
    pub fn box_arrival(&self, n: u16) -> Option<u64> {
        self.box_trip(n).filter(|t| t.until > self.now).map(|t| t.until)
    }

    fn box_copy(&self, n: u16) -> Option<&CopyAtBox> {
        if self.building(n)?.kind != Kind::ReadingBox { return None; }
        self.bundles.copies.iter().find(|c| c.reader == n)
    }

    /// Yesterday's paper stays on the stand until the next one is handed over.
    pub fn box_issue(&self, n: u16) -> Option<u32> {
        Some(self.box_copy(n)?.number)
    }

    pub fn box_plea(&self, n: u16) -> Option<Plea> {
        let ad = self.box_copy(n)?.notice?;
        (self.paper_plea(self.site) == Some(ad)).then_some(ad)
    }

    pub(super) fn hand_over(&mut self, n: u16) {
        // A street may have been torn up and the building number reused.
        let Some(t) = self.box_trip(n).filter(|t| t.until == self.now) else { return };
        let copy = CopyAtBox { reader: n, number: t.number, notice: self.bundles.notice };
        self.bundles.copies.retain(|c| c.reader != n);
        self.bundles.copies.push(copy);
    }

    /// Use the cart search including slopes, links and temporary closures.
    /// The press keeps only destinations that accept newspapers.
    pub(super) fn newspaper_roads(&mut self) {
        for n in 0..self.buildings.len() as u16 {
            if self.building(n).is_some_and(|b| b.kind == Kind::Printworks) {
                let reach = self.roads(n, true);
                if let Some(b) = self.building_mut(n) {
                    b.reach = reach;
                }
            }
        }
        // No new riders after dawn. A disconnected box keeps a copy already
        // handed over, but a pending copy cannot arrive through a missing road.
        let mut trips = core::mem::take(&mut self.bundles.trips);
        trips.retain(|t| t.back > self.now && self.paper_route(t));
        self.bundles.trips = trips;
    }

    /// Riders follow the way printed on their slips. A shortcut built later
    /// must not move them across town, nor can a detour be driven for free.
    pub(super) fn paper_route(&self, t: &Delivery) -> bool {
        let Some(press) = self.building(t.press) else { return false };
        let Some(reader) = self.building(t.reader) else { return false };
        let door = |b: &Building, p: Option<&[i32; 2]>| {
            b.around().any(|([x, y], side)| p == Some(&[x, y]) && self.touches(x, y, side + 2))
        };
        if !door(press, t.route.first()) || !door(reader, t.route.last()) {
            return false;
        }
        let links = self.on_links(&t.route);
        for (i, &[x, y]) in t.route.iter().enumerate() {
            if links[i].is_some() { continue; }
            if !self.field(x, y).top.road() || self.road_closed(x, y) {
                return false;
            }
            if i > 0 && links[i - 1].is_none() {
                let previous = t.route[i - 1];
                if !(0..4).any(|s| World::neighbour(x, y, s) == previous && self.joins(x, y, s)) {
                    return false;
                }
            }
        }
        true
    }

    /// Called immediately after the morning issue has been archived.
    pub(super) fn print_bundles(&mut self) {
        self.bundles.trips.clear();
        self.bundles.notice = None;
        if !self.paper.press_on || self.stock[Good::Cloth as usize] <= 0 {
            return;
        }
        let legacy = self.site == Site::Home && self.home_press();
        if !legacy {
            self.schedule_papers();
            if self.bundles.trips.is_empty() {
                return;
            }
        }
        self.stock[Good::Cloth as usize] -= 1;
        self.paper.delivered = self.paper.delivered.saturating_add(1);
        if legacy {
            if let Some(ad) = self.paper_ad() {
                self.say(Note::Plea(ad.site, ad.plea.what));
            }
        }
    }

    fn schedule_papers(&mut self) {
        // Shortest route wins, then the lower building number. Give each
        // rider the nearest boxes first and never print twice for one box.
        if !self.all().any(|(_, b)| ready_press(b) && !b.reach.is_empty()) { return; }
        let mut best: Vec<Option<(u16, u16, &[[i32; 2]])>> = vec![None; self.buildings.len()];
        for (press, b) in self.all().filter(|(_, b)| ready_press(b)) {
            for (reader, distance, way) in &b.reach {
                let slot = &mut best[*reader as usize];
                let trip = (*distance, press, way.as_slice());
                if slot.is_none_or(|old| (*distance, press) < (old.0, old.1)) {
                    *slot = Some(trip);
                }
            }
        }
        let mut stops: Vec<_> = best.into_iter().enumerate().filter_map(|(n, best)| {
            let (distance, press, way) = best?;
            Some((press, distance, n as u16, way))
        }).collect();
        stops.sort_unstable_by_key(|&(press, distance, n, _)| (press, distance, n));
        let mut trips = Vec::new();
        let mut last = None;
        let mut since = self.now;
        for (press, _, reader, way) in stops {
            if last != Some(press) {
                since = self.now;
                last = Some(press);
            }
            let until = since + Self::ride_time(way.len());
            let back = until + (until - since);
            if back <= self.now + DAY {
                trips.push(Delivery { number: self.paper.number, press, reader, since, until, back, route: way.to_vec() });
                since = back;
            }
        }
        if !trips.is_empty() {
            self.bundles.notice = self.paper_plea(self.site);
            for t in &trips {
                self.at(t.until, Event::Paper(t.reader));
            }
            self.bundles.trips = trips;
        }
    }
}
