//! The tinkering bench. A plan keeps a machine's footprint, recipe, crew
//! and connections. The parts change how the machine works on those lines.

use alloc::string::String;
use alloc::vec::Vec;

use super::mood::HEARD;
use super::ships::clean_name;
use super::world::Building;
use super::{Good, Kind, Refused, World};

/// Number of plans shared by all the islands. A plan's number never changes.
pub const LIMIT: usize = 8;
pub const MACHINES: &[Kind] = &[
    Kind::GearShop, Kind::Sorter, Kind::Foundry, Kind::Weaver, Kind::Smith,
    Kind::GlassWorks, Kind::Bakery, Kind::DustTrap, Kind::TubeShop, Kind::CoreShop,
    Kind::RadioShop, Kind::Pharmacy, Kind::SuitShop, Kind::HullShop, Kind::FuelShop,
];

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Plan {
    pub name: String,
    pub design: Design,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Design {
    pub kind: Kind,
    pub boiler: u8,
    pub gears: u8,
    pub tubes: u8,
    pub board: u8,
}

impl Default for Design {
    fn default() -> Self {
        Design { kind: Kind::GearShop, boiler: 0, gears: 1, tubes: 0, board: 0 }
    }
}

impl Design {
    pub fn valid(self) -> bool {
        let parts = [self.boiler, self.gears, self.tubes, self.board];
        MACHINES.contains(&self.kind) && parts.iter().all(|&n| n <= 2) && parts != [0; 4]
    }

    /// Percent of ordinary speed at full supply. A jacket saves heat but
    /// takes time to fill. Gears are faster, tubes quieter and more hungry.
    pub fn speed(self) -> i32 {
        100 + 20 * i32::from(self.gears) + 15 * i32::from(self.tubes) - 5 * i32::from(self.boiler)
    }

    fn draw(self, kw: i32) -> i32 {
        let percent = 100 + 20 * i32::from(self.gears) + 30 * i32::from(self.tubes) - 20 * i32::from(self.boiler);
        (kw * percent + 50) / 100
    }
    pub fn steam(self) -> i32 {
        self.draw(self.kind.spec().steam)
    }
    pub fn power(self) -> i32 {
        self.draw(self.kind.spec().power)
    }

    /// Fields from its walls, zero for a quiet machine.
    pub fn noise(self) -> i32 {
        let base = if self.kind.loud() { HEARD } else { 0 };
        (base + i32::from(self.gears) - i32::from(self.boiler) - i32::from(self.board)).max(0)
    }
    /// Percent of the slowdown avoided in a grade two storm. The machine
    /// still needs its share of power if the whole grid goes down.
    pub fn shield(self) -> i32 {
        if self.kind.spec().power == 0 { 100 } else { 50 * i32::from(self.board) }
    }

    pub fn cost(self) -> [(Good, u16); 4] {
        [(Good::Brass, 3 * u16::from(self.boiler)), (Good::Gear, u16::from(self.gears)),
         (Good::Tube, u16::from(self.tubes)), (Good::Core, u16::from(self.board))]
    }
    /// Add parts to the normal price before checking stock. The workshop
    /// itself can already need some of these same goods.
    pub fn price(self) -> Vec<(Good, u16)> {
        let mut goods = self.kind.spec().goods.to_vec();
        for (part, count) in self.cost().into_iter().filter(|(_, count)| *count > 0) {
            if let Some((_, n)) = goods.iter_mut().find(|(g, _)| *g == part) {
                *n += count;
            } else {
                goods.push((part, count));
            }
        }
        goods
    }
}

impl World {
    pub fn can_design(&self, name: &str, design: Design) -> Result<(), Refused> {
        self.check_design(name, design, None)
    }

    /// Machines on other islands and buildings carried by cranes also use this book.
    pub fn can_replace_plan(&self, id: u8) -> bool {
        usize::from(id) < self.plans.len()
            && !self.everyone().any(|b| b.plan == Some(id))
            && !self.ships.iter().flatten().any(|ship| ship.kit.is_some_and(|kit| kit.plan == Some(id)))
    }

    pub fn can_replace_design(&self, id: u8, name: &str, design: Design) -> Result<(), Refused> {
        if usize::from(id) >= self.plans.len() {
            return Err(Refused::Nothing);
        }
        if !self.can_replace_plan(id) {
            return Err(Refused::PlanUsed);
        }
        self.check_design(name, design, Some(id))
    }

    fn check_design(&self, name: &str, design: Design, replacing: Option<u8>) -> Result<(), Refused> {
        if !self.all().any(|(_, b)| b.kind == Kind::Makerspace && b.on) {
            return Err(Refused::NoBench);
        }
        if design.kind.spec().needs.is_some_and(|t| !self.knows(t)) {
            return Err(Refused::Unknown);
        }
        if !design.valid() {
            return Err(Refused::Parts);
        }
        if replacing.is_none() && self.plans.len() >= LIMIT {
            return Err(Refused::PlanFull);
        }
        let name = clean_name(name);
        if name.is_empty() {
            return Err(Refused::PlanName);
        }
        if self.plans.iter().enumerate().any(|(i, p)| Some(i as u8) != replacing && p.name == name) {
            return Err(Refused::PlanTaken);
        }
        Ok(())
    }

    pub fn design(&mut self, name: &str, design: Design) -> Result<u8, Refused> {
        self.can_design(name, design)?;
        let plan = self.plans.len() as u8;
        self.plans.push(Plan { name: clean_name(name), design });
        Ok(plan)
    }

    pub fn replace_plan(&mut self, id: u8, name: &str, design: Design) -> Result<u8, Refused> {
        self.can_replace_design(id, name, design)?;
        self.plans[usize::from(id)] = Plan { name: clean_name(name), design };
        Ok(id)
    }

    pub fn design_of(&self, b: &Building) -> Option<Design> {
        Some(self.plans.get(usize::from(b.plan?))?.design)
    }

    /// Kilowatts demanded by this particular building.
    pub fn demand(&self, b: &Building, power: bool) -> i32 {
        let spec = b.kind.spec();
        let kw = if power { spec.power } else { spec.steam };
        self.design_of(b).map_or(kw, |d| d.draw(kw))
    }

    pub fn can_build_plan(&self, plan: u8, x: i32, y: i32, turn: u8) -> Result<(), Refused> {
        let d = self.plans.get(usize::from(plan)).ok_or(Refused::Nothing)?.design;
        let burden = if self.site == super::sites::Site::Orbit { d.power() } else { d.kind.spec().tons };
        self.can_place(d.kind, x, y, turn, burden)
    }

    pub(super) fn build_plan(&mut self, plan: u8, x: i32, y: i32, turn: u8) -> Result<(), Refused> {
        self.can_build_plan(plan, x, y, turn)?;
        let d = self.plans[usize::from(plan)].design;
        self.pay(d.kind.spec().crowns, &d.price())?;
        let n = self.found(d.kind, x, y, turn % 4);
        self.building_mut(n).unwrap().plan = Some(plan);
        self.lay_out();
        Ok(())
    }
}
