//! Research unlocks workshop designs. Each airframe keeps its own installed
//! model over dispatches, changes of destination and flights between islands.
use super::carts::{Trip, CLAW, GLIDE, RANGE};
use super::goods::Good::{self, *};
use super::research::Topic;
use super::space::Mission;
use super::{Kind, Refused, World};

pub struct Model {
    pub topic: Topic,
    pub capacity: u16,
    /// Milliseconds per field, excluding loading.
    pub glide: u64,
    range: i32,
    leap: u64,
    pub(super) pace: u64,
    pub crowns: i64,
    pub goods: &'static [(Good, u16)],
}

static MODELS: [Model; 4] = [
    Model {
        topic: Topic::Drones,
        capacity: CLAW,
        glide: GLIDE,
        range: RANGE,
        leap: 48,
        pace: 700,
        crowns: 0,
        goods: &[],
    },
    Model {
        topic: Topic::DroneLift,
        capacity: 6,
        glide: 100,
        range: 10,
        leap: 54,
        pace: 640,
        crowns: 180,
        goods: &[(Gear, 4), (Brass, 6)],
    },
    Model {
        topic: Topic::DroneRotor,
        capacity: 8,
        glide: 85,
        range: 12,
        leap: 63,
        pace: 540,
        crowns: 360,
        goods: &[(Tube, 4), (Tool, 4)],
    },
    Model {
        topic: Topic::DroneNav,
        capacity: 10,
        glide: 70,
        range: 14,
        leap: 75,
        pace: 450,
        crowns: 650,
        goods: &[(Radio, 2), (Alloy, 6)],
    },
];

pub fn spec(level: u8) -> &'static Model {
    &MODELS[usize::from(level.clamp(1, 4) - 1)]
}

impl World {
    /// Highest design available in the laboratory, not the level of the fleet.
    pub fn drone_level(&self) -> u8 {
        MODELS.iter().take_while(|m| self.knows(m.topic)).count() as u8
    }
    pub fn drone_capacity(&self) -> u16 {
        spec(self.drone_level()).capacity
    }
    pub fn drone_glide(&self) -> u64 {
        spec(self.drone_level()).glide
    }
    pub fn drone_range(&self, level: u8) -> i32 {
        spec(level).range + if self.flew(Mission::Satellite) { 5 } else { 0 }
    }
    pub fn drone_leap(&self, level: u8) -> u64 {
        spec(level).leap + if self.flew(Mission::Satellite) { 27 } else { 0 }
    }
    pub fn tower_level(&self, n: u16) -> u8 {
        self.building(n)
            .filter(|b| b.kind == Kind::Drones)
            .and_then(|b| b.carts.iter().map(|c| c.drone_level).max())
            .unwrap_or(1)
    }
    pub fn can_upgrade_drone(&self, building: u16, slot: u8) -> Result<(), Refused> {
        let c = self
            .building(building)
            .filter(|b| b.kind == Kind::Drones)
            .and_then(|b| b.carts.get(usize::from(slot)))
            .ok_or(Refused::Nothing)?;
        if c.refit {
            return Err(Refused::Busy);
        }
        if !(1..4).contains(&c.drone_level) {
            return Err(Refused::Nothing);
        }
        if c.drone_level >= self.drone_level() {
            return Err(Refused::Unknown);
        }
        let m = spec(c.drone_level + 1);
        if self.crowns < m.crowns {
            return Err(Refused::Crowns);
        }
        for &(g, count) in m.goods {
            if self.stock[g as usize] < i32::from(count) {
                return Err(Refused::Missing(g));
            }
        }
        Ok(())
    }
    pub(super) fn upgrade_drone(&mut self, building: u16, slot: u8) -> Result<(), Refused> {
        self.can_upgrade_drone(building, slot)?;
        let index = usize::from(slot);
        let m = spec(self.building(building).unwrap().carts[index].drone_level + 1);
        self.pay(m.crowns, m.goods)?;
        let c = &mut self.building_mut(building).unwrap().carts[index];
        if c.trip == Trip::Idle {
            c.drone_level += 1;
            self.find_flights(building);
        } else {
            // Reserve the parts now, keep cargo and both flight times intact.
            c.refit = true;
        }
        Ok(())
    }
}
