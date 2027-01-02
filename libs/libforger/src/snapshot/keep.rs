//! What a world keeps of its simulation, the same for a game with a window
//! and for a server alone.

use crate::life::{Order, Species};
use crate::land::clearing::Taken;
use crate::land::kept::{Kept, Rows};
use crate::land::{cove, Origin};
use crate::world::World;
use crate::sim::{plant, ring, steam, Sim};

use super::{Animal, WeatherSnapshot, WorldSnapshot};

impl WorldSnapshot {
    /// The land of this save with all that people changed. A world of an
    /// older game gets its lake here, where nobody has anything yet; the
    /// save keeps the place from then on.
    pub fn world(&mut self) -> World {
        let of = Origin { seed: self.summary.seed, land: self.summary.land };
        let mut world = World::with_land(of.seed, of.land);
        // Previews have no name and live only for a moment.
        if self.lake.is_none() && !self.summary.id.is_empty() {
            let taken = Taken::new(&world.lines, self.modifications.keys().copied(), self.lived());
            self.lake = cove::find(&world.lines, &taken).map(|c| c.pos);
        }
        if self.lake.is_some() || !self.summary.id.is_empty() {
            let rows = self.kept.take().unwrap_or_else(|| self.settled(&world));
            let kept = Kept::of(&rows);
            self.kept = Some(rows);
            let rows = self.trodden.take().unwrap_or_else(|| {
                let mut trodden = Kept::default();
                trodden.changed(self.modifications.keys().map(|&(x, _, z)| [x, z]));
                trodden.rows()
            });
            let trodden = Kept::of(&rows);
            self.trodden = Some(rows);
            world.settle(self.lake, kept, trodden);
        }
        if !self.summary.id.is_empty() {
            match &self.cities {
                Some(rows) => world.found_cities(rows),
                None => {
                    let taken = Taken::new(&world.lines, self.modifications.keys().copied(), self.lived());
                    world.found_late(&taken);
                    // It stays there, also when this save is opened again.
                    self.cities = world.lines.ford.is_some().then(|| world.city_rows());
                }
            }
        }
        world.modifications = core::mem::take(&mut self.modifications);
        world
    }

    /// Chunks that stay as they are in a world of an older game.
    fn settled(&self, world: &World) -> Rows {
        let mut kept = Kept::default();
        kept.changed(self.modifications.keys().map(|&(x, _, z)| [x, z]));
        self.lived().for_each(|c| kept.lived(c, false));
        let player = (!self.player.new_spawn).then_some([self.player.x, self.player.y, self.player.z]);
        for p in player.into_iter().chain(self.guests.iter().map(|g| g.pos)) {
            let at = [p[0] as i32, p[2] as i32];
            kept.lived(at, p[1] < world.lines.height(at[0], at[1]) as f32 - 2.0);
        }
        kept.rows()
    }

    /// Columns where somebody is or was, or has something.
    fn lived(&self) -> impl Iterator<Item = [i32; 2]> + '_ {
        let at = |p: [f32; 3]| [p[0] as i32, p[2] as i32];
        let flat = |c: &[i32; 3]| [c[0], c[2]];
        let player = (!self.player.new_spawn).then(|| at([self.player.x, 0.0, self.player.z]));
        let guests = self.guests.iter().flat_map(move |g| core::iter::once(at(g.pos)).chain(g.home.iter().map(flat)));
        let theirs = self.helper.iter().map(move |h| at(h.pos)).chain(self.animals.iter().map(move |a| at(a.pos)));
        player.into_iter().chain(self.home.iter().map(flat)).chain(guests).chain(theirs).chain(self.charts.iter().map(move |c| flat(&c.at)))
    }

    /// Write down how everything stands.
    pub fn keep(&mut self, sim: &Sim) {
        self.lake = sim.world.lake();
        self.kept = Some(sim.world.lines.kept.rows());
        self.trodden = Some(sim.world.lines.trodden.rows());
        self.cities = (!sim.world.lines.cities.is_empty() || sim.world.lines.ford.is_some()).then(|| sim.world.city_rows());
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
            if sim.world.is_loaded(crate::math::floor(c.pos[0]), crate::math::floor(c.pos[2])) {
                c.make_room(&sim.world);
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

#[cfg(test)]
#[path = "clearing_tests.rs"]
mod tests;
#[cfg(test)]
#[path = "wayside_tests.rs"]
mod wayside_tests;
