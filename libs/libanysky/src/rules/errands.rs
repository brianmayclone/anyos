//! Ships with an errand of their own. The crane ship lifts whole buildings
//! and sets them down on another isle, whoever lives inside stays there. The
//! research ship measures the sky: what it brings makes the labs faster, now
//! and then it finds a wreck, and one day an isle nobody knew.

use alloc::vec::Vec;

use super::goods::Good::{self, *};
use super::kinds::Kind;
use super::people::upgrade;
use super::ships::{Class, Ship};
use super::sites::Site;
use super::time::Event;
use super::world::{Building, Note, World};
use super::Refused;
use crate::math::hash2;

/// What hangs below a crane ship.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Kit {
    pub education: super::education::Education,
    pub kind: Kind,
    pub plan: Option<u8>,
    pub level: u8,
    pub people: u16,
    /// Tractor attachment or repair-shop mode and electrician training.
    pub attachment: u8,
    pub drone_levels: [u8; 4],
    pub service_mode: u8,
    pub electric: bool,
}

/// So many measurements until the lost isle is sighted.
pub const SIGHT: u32 = 6;
/// Every so many flights end at a wreck.
const WRECK: u32 = 3;
/// Milliseconds one measurement saves the labs, and each step of a storm more.
const CALM: u64 = 15_000;
const STORMY: u64 = 25_000;

/// Packing recalls every aircraft, including any prepaid refit.
fn paid_levels(b: &Building) -> [u8; 4] {
    core::array::from_fn(|i| b.carts.get(i).map_or(1, |c| c.drone_level.max(1) + u8::from(c.refit)))
}

impl Kit {
    /// Everything that was paid for it.
    pub fn value(self, world: &World) -> (i64, Vec<(Good, u16)>) {
        let s = self.kind.spec();
        let mut crowns = s.crowns;
        if self.kind == Kind::School && self.education.shift { crowns += super::education::SHIFT; }
        let mut goods = self.plan.map_or_else(|| s.goods.to_vec(), |p| world.plans[usize::from(p)].design.price());
        if self.kind == Kind::House {
            for (more, list, _) in (1..self.level).filter_map(upgrade) {
                crowns += more;
                goods.extend(list);
            }
        }
        let mut add_refit = |price: i64, parts: &[(Good, u16)]| {
            crowns += price;
            for &(good, count) in parts {
                if let Some(item) = goods.iter_mut().find(|item| item.0 == good) {
                    item.1 += count;
                } else {
                    goods.push((good, count));
                }
            }
        };
        if self.kind == Kind::Digger {
            for stage in 2..=self.level {
                let model = super::haul::spec(stage);
                add_refit(model.crowns, model.goods);
            }
        }
        if self.kind == Kind::Council && self.level > 1 {
            add_refit(super::council::HALL.0, super::council::HALL.1);
        }
        if self.kind == Kind::Drones {
            for level in self.drone_levels {
                for stage in 2..=level {
                    let model = super::drones::spec(stage);
                    add_refit(model.crowns, model.goods);
                }
            }
        }
        (crowns, goods)
    }
}

impl Kind {
    /// Whether a crane can lift it at all.
    pub fn lifts(self) -> bool {
        !matches!(self, Kind::Heart | Kind::Acre | Kind::Station | Kind::Pad | Kind::Radiator | Kind::CrystalOven | Kind::Weir | Kind::Screw | Kind::BeamPump)
    }
}

impl World {
    fn crane(&self, n: u16) -> Result<&Ship, Refused> {
        self.ship(n).filter(|s| s.class == Class::Crane && !s.new && s.stands).ok_or(Refused::NoCrane)
    }
    /// The first crane ship that waits here, with a load or without.
    pub fn crane_here(&self, loaded: bool) -> Option<u16> {
        (0..self.ships.len() as u16).find(|n| self.crane(*n).is_ok_and(|s| s.berth() == self.here && s.kit.is_some() == loaded))
    }

    /// Take a building on board and fly to the other isle.
    pub(super) fn hoist(&mut self, ship: u16, building: u16) -> Result<(), Refused> {
        let s = self.crane(ship)?;
        if s.berth() != self.here || s.kit.is_some() {
            return Err(Refused::NoCrane);
        }
        let b = self.building(building).ok_or(Refused::Nothing)?;
        if !b.kind.lifts() {
            return Err(Refused::Fixed);
        }
        if b.raise.is_some() {
            return Err(Refused::Rebuilding);
        }
        let kit = Kit { education: b.education.packed(), kind: b.kind, plan: b.plan, level: b.level, people: b.people,
            drone_levels: paid_levels(b),
            attachment: if b.kind == Kind::TractorYard { self.crop_status(building).attachment } else { 0 },
            service_mode: self.repair_mode(building), electric: self.electric_service(building) };
        let tower = self.scope(building);
        let condition = self.maintenance_pack(building);
        self.take_down(building)?;
        self.observatory.pack(ship, tower, condition);
        self.lay_out();
        if let Some(s) = self.ships[ship as usize].as_mut() {
            s.kit = Some(kit);
        }
        self.send(ship)
    }
    /// Over to the other isle, whatever hangs below.
    pub(super) fn send(&mut self, ship: u16) -> Result<(), Refused> {
        let mut s = self.crane(ship)?.clone();
        let here = self.here;
        self.enter(s.berth());
        self.sail(&mut s);
        self.at(s.until, Event::Ship(ship));
        self.enter(here);
        self.ships[ship as usize] = Some(s);
        Ok(())
    }
    pub(super) fn set_down(&mut self, ship: u16, x: i32, y: i32, turn: u8) -> Result<(), Refused> {
        let s = self.crane(ship)?;
        let kit = s.kit.filter(|_| s.berth() == self.here).ok_or(Refused::NoCrane)?;
        if let Some(plan) = kit.plan {
            self.can_build_plan(plan, x, y, turn)?;
        } else {
            self.can_build(kit.kind, x, y, turn)?;
        }
        let n = self.found(kit.kind, x, y, turn % 4);
        if let Some(b) = self.building_mut(n) {
            (b.level, b.people, b.plan) = (kit.level, kit.people, kit.plan);
            b.education = kit.education;
        }
        if let Some(s) = self.ships[ship as usize].as_mut() {
            s.kit = None;
        }
        self.unpack_scope(ship, n);
        if kit.kind == Kind::RepairShop { self.restore_shop(n, kit.service_mode, kit.electric); }
        if kit.kind == Kind::TractorYard { self.restore_attachment(n, kit.attachment); }
        self.lay_out();
        if kit.kind == Kind::House { self.birth(n); }
        if matches!(kit.kind, Kind::House | Kind::School) { self.assign_classes(); }
        if kit.kind == Kind::Drones {
            for (cart, level) in self.building_mut(n).unwrap().carts.iter_mut().zip(kit.drone_levels) {
                cart.drone_level = level;
            }
            self.find_flights(n);
        }
        Ok(())
    }

    /// Whether anybody knows that this place exists.
    pub fn sighted(&self, site: Site) -> bool {
        site != Site::Wreck || self.soundings >= SIGHT
    }

    /// The research ship has arrived here with what it measured on the way.
    pub(super) fn sound(&mut self, ship: u16) {
        self.soundings = self.soundings.saturating_add(1);
        self.hurry(CALM + STORMY * u64::from(self.storm));
        if self.soundings == SIGHT {
            self.say(Note::Sighted(Site::Wreck));
        }
        if self.soundings % WRECK == 0 {
            const FINDS: [(Good, i32); 5] = [(Steel, 40), (Gear, 12), (Cloth, 20), (Tube, 6), (Tool, 12)];
            let (good, n) = FINDS[(hash2(self.soundings as i32, i32::from(ship), self.seed ^ 0xF1D) % 5) as usize];
            let n = n.min(self.room() - self.stock[good as usize]).max(0);
            self.stock[good as usize] += n;
            if n > 0 {
                self.say(Note::Found(good, n as u16));
            }
        }
    }
    /// The labs are ready so much sooner.
    fn hurry(&mut self, ms: u64) {
        let Some((topic, since, until)) = self.studying else { return };
        let until = until.saturating_sub(ms).max(self.now);
        self.studying = Some((topic, since, until));
        self.calendar.heap.retain(|e| e.0 .3 != Event::Studied);
        self.at(until, Event::Studied);
    }

    /// Remove a building. What lay in it and in its carts goes into the depot.
    pub(super) fn take_down(&mut self, n: u16) -> Result<Building, Refused> {
        let b = self.building(n).filter(|b| b.kind != Kind::Heart).ok_or(Refused::Nothing)?.clone();
        // The last depot stays, or nothing could ever be moved again.
        if b.kind == Kind::Depot && self.count(Kind::Depot) == 1 {
            return Err(Refused::Busy);
        }
        if b.kind == Kind::Weir {
            self.open_weir(n)?;
        }
        let recipe = self.recipe(n);
        let mut back = |good: Good, n: u16| self.stock[good as usize] += i32::from(n);
        if let Some(r) = recipe {
            r.takes.iter().zip(b.has).for_each(|(t, n)| back(t.0, n));
            r.gives.iter().zip(b.done).for_each(|(t, n)| back(t.0, n));
        }
        for cart in &b.carts {
            if let Some((good, n)) = cart.load {
                back(good, n);
            }
        }
        // What these carts were bringing will not arrive.
        for cart in b.carts.iter().filter(|c| c.trip == super::carts::Trip::Out) {
            let Some((good, n)) = cart.load else { continue };
            let slot = self.recipe(cart.other).and_then(|r| r.takes.iter().position(|t| t.0 == good));
            if let Some(o) = self.building_mut(cart.other) {
                if let Some(i) = slot {
                    o.coming[i] = o.coming[i].saturating_sub(n);
                }
            }
        }
        for f in self.fields.iter_mut().filter(|f| f.building == n + 1) {
            f.building = 0;
        }
        self.education_remove(n);
        self.paper_razed(n);
        self.farm_remove(n);
        self.maintenance_remove(n);
        self.observatory_remove(n);
        if b.kind == Kind::Digger {
            self.recall_trucks(n);
        }
        self.waste_remove(n, &b);
        self.council_remove(n, b.kind);
        self.projects_remove(n, b.kind);
        self.health_remove(n);
        self.security_remove(n);
        self.buildings[n as usize] = None;
        // Its place may be used again, so its old events must go.
        let here = self.here;
        self.calendar.heap.retain(|e| e.0 .2 != here || !matches!(e.0 .3, Event::Done(k, _) | Event::Cart(k, _) | Event::House(k) | Event::Raised(k) | Event::Trader(k) if k == n));
        Ok(b)
    }
    /// The same quote is used by the clearing tool and when the building
    /// comes down. Freight, loose goods and unused crew supplies return in full.
    pub fn demolition_value(&self, n: u16) -> Option<(i64, Vec<(Good, u16)>)> {
        let b = self.building(n)?;
        // Work that is not done yet was paid for too.
        let level = b.level + u8::from(b.raise.is_some());
        let (crowns, mut goods) = Kit { education: b.education, kind: b.kind, plan: b.plan, level, people: 0, drone_levels: paid_levels(b), attachment: 0, service_mode: 0, electric: false }.value(self);
        let health = self.condition(n);
        for (_, count) in &mut goods {
            *count = (u32::from(*count) * u32::from(health) / 100) as u16;
        }
        goods.retain(|(_, count)| *count > 0);
        Some((crowns * i64::from(health) / 100, goods))
    }

    pub(super) fn demolish(&mut self, n: u16) -> Result<(), Refused> {
        let (crowns, goods) = self.demolition_value(n).ok_or(Refused::Nothing)?;
        self.take_down(n)?;
        self.crowns += crowns;
        goods.iter().for_each(|(g, n)| self.stock[*g as usize] += i32::from(*n));
        Ok(())
    }
}
