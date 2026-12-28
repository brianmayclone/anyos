//! What a world keeps of its simulation, the same for a game with a window
//! and for a server alone.

use crate::life::{Order, Species};
use crate::sim::{plant, ring, steam, Sim};

use super::{Animal, WeatherSnapshot, WorldSnapshot};

impl WorldSnapshot {
    /// Write down how everything stands.
    pub fn keep(&mut self, sim: &Sim) {
        self.modifications = sim.moored();
        self.rain = sim.world.rain.stored.clone();
        self.trains = sim.rails.trains.clone();
        self.weather = Some(WeatherSnapshot::of(&sim.weather));
        self.favours = sim.life.village.done.clone();
        self.markets = sim.life.village.markets.clone();
        self.lore = sim.life.lore.clone();
        self.lifts = sim.machines.lifts.heights().into_iter().collect();
        self.labs = sim.labs.vessels.clone();
        self.fires = sim.hearths.kept();
        self.science = sim.science.clone();
        self.cores = sim.reactors.units.iter().map(|(at, u)| (*at, u.core)).collect();
        self.boilers = sim.boilers.units.iter().map(|(at, u)| (*at, u.fire)).collect();
        self.rings = sim.rings.units.iter().map(|(at, u)| (*at, (u.ring, u.wish))).collect();
        self.shoots = sim.plants.trees.shoots.clone();
        let kept = sim.life.creatures.iter().filter(|c| c.farm.kept && !c.is_wild_spider() && !c.is_down() && c.species != Species::Helper);
        self.animals = kept.map(|c| Animal { species: c.species, pos: c.pos, health: c.health, farm: c.farm, nature: c.nature, owner: sim.life.owner(c), stays: c.order == Order::Stay }).collect();
    }

    /// Put it back into a new simulation of the same world.
    pub fn wake(&mut self, sim: &mut Sim) {
        use core::mem::take;
        if let Some(weather) = self.weather {
            weather.restore(&mut sim.weather);
        }
        for (at, level) in take(&mut self.rain) {
            sim.world.catch_rain(at, level);
        }
        sim.rails.trains = take(&mut self.trains);
        for old in take(&mut self.animals) {
            let c = sim.life.add(old.species, old.pos);
            (c.health, c.farm) = (old.health, old.farm);
            if old.species == Species::Spider {
                (c.nature, c.master) = (old.nature, old.owner);
                c.order = if old.stays { Order::Stay } else { Order::Follow };
            }
        }
        sim.life.village.done = take(&mut self.favours);
        sim.life.village.markets = take(&mut self.markets);
        sim.life.lore = take(&mut self.lore);
        sim.machines.lifts.told = take(&mut self.lifts);
        sim.labs.vessels = take(&mut self.labs);
        sim.hearths.restore(&take(&mut self.fires));
        sim.science = take(&mut self.science);
        sim.reactors.units = take(&mut self.cores).into_iter().map(|(at, core)| (at, plant::Unit::new(core))).collect();
        sim.boilers.units = take(&mut self.boilers).into_iter().map(|(at, fire)| (at, steam::Unit::new(fire))).collect();
        sim.rings.units = take(&mut self.rings).into_iter().map(|(at, (ring, wish))| (at, ring::Unit::new(ring, wish))).collect();
        if !self.player.vitals.survival {
            // Whoever only builds has nothing to find out first.
            sim.science.research.known = crate::research::ALL;
        }
        sim.plants.trees.shoots = take(&mut self.shoots);
    }
}
