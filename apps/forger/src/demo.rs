//! Scenes of the showcase, for pictures and measurements.

use crate::block;
use crate::state::GameState;

/// The game itself, for scenes that need a server or more guests.
pub const FORGER: &str = "/Applications/Forger.app/Forger";

#[path = "demo/scenes.rs"]
pub mod scenes;
pub mod lastrail;
pub mod light;
#[path = "demo/siege.rs"]
pub mod siege;
#[path = "demo/shadows.rs"]
pub mod shadows;
#[path = "demo/night.rs"]
pub mod night;
#[path = "demo/together.rs"]
pub mod together;
#[path = "demo/crowd.rs"]
pub mod crowd;
#[path = "demo/fog.rs"]
pub mod fog;
#[path = "demo/bedside.rs"]
pub mod bedside;
#[path = "demo/flood.rs"]
pub mod flood;
#[path = "demo/stone.rs"]
pub mod stone;
#[path = "demo/northway.rs"]
pub mod northway;
#[path = "demo/worth.rs"]
pub mod worth;
pub mod home;
#[path = "demo/farm.rs"]
pub mod farm;
#[path = "demo/blaze.rs"]
pub mod blaze;
#[path = "demo/fishing.rs"]
pub mod fishing;
#[path = "demo/garden.rs"]
pub mod garden;
#[path = "demo/diving.rs"]
pub mod diving;
#[path = "demo/rolling.rs"]
pub mod rolling;
#[path = "demo/casting.rs"]
pub mod casting;
#[path = "demo/apprentice.rs"]
pub mod apprentice;
#[path = "demo/ring.rs"]
pub mod ring;
#[path = "demo/ring_yard.rs"]
mod ring_yard;
#[path = "demo/builder.rs"]
mod builder;
#[path = "demo/plant_yard.rs"]
mod plant_yard;
#[path = "demo/way.rs"]
pub mod way;
#[path = "demo/plant.rs"]
pub mod plant;
#[path = "demo/works.rs"]
pub mod works;
#[path = "demo/crypt.rs"]
pub mod crypt;
#[path = "demo/portraits.rs"]
pub mod portraits;
#[path = "demo/sandbox.rs"]
pub mod sandbox;
#[path = "demo/cave.rs"]
pub mod cave;
#[path = "demo/burrow.rs"]
pub mod burrow;
#[path = "demo/peaks.rs"]
pub mod peaks;
#[path = "demo/storm.rs"]
pub mod storm;
#[path = "demo/chapel.rs"]
pub mod chapel;
#[path = "demo/chemistry.rs"]
pub mod chemistry;
#[path = "demo/ice.rs"]
pub mod ice;
#[path = "demo/glasshouse.rs"]
pub mod glasshouse;
#[path = "demo/second.rs"]
pub mod second;
#[path = "demo/wolves.rs"]
pub mod wolves;
pub mod spiders;
#[path = "demo/debts.rs"]
pub mod debts;
#[path = "demo/mine.rs"]
pub mod mine;
#[path = "demo/wildfire.rs"]
pub mod wildfire;
#[path = "demo/errands.rs"]
pub mod errands;
#[path = "demo/coal.rs"]
pub mod coal;
#[path = "demo/rigging.rs"]
mod rigging;
#[path = "demo/express.rs"]
pub mod express;
#[path = "demo/coal_yard.rs"]
pub mod coal_yard;
#[path = "demo/cape.rs"]
pub mod cape;
#[path = "demo/sun.rs"]
pub mod sun;
#[path = "demo/hunt.rs"]
pub mod hunt;
#[path = "demo/line.rs"]
pub mod line;
pub mod hull;
pub mod litter;
pub mod prints;
pub mod rails;
pub mod ride;

/// A tower and a tree in front of the player that come down one after the
/// other, again and again.
pub struct Demo {
    tower: [i32; 3],
    begin: u32,
    stage: u32,
    scene: Scene,
    /// Only set the scene. Mouse and keys do the rest.
    pub by_hand: bool,
    /// Save and load the world after so many seconds.
    pub reload_at: Option<u32>,
    /// Corner of the furnished house, where things happen at the stops.
    home: Option<[i32; 3]>,
    pasture: Option<[i32; 3]>,
    /// A bank, and the way to the water.
    shore: Option<([f32; 3], [f32; 3])>,
    /// Plants grow faster than they should.
    grows: bool,
}

#[derive(PartialEq)]
enum Scene {
    /// A lighthouse.
    Cape,
    /// A lake in winter.
    Ice,
    /// The beginning of the campaign.
    Chapter,
    /// The track wagon at work.
    Wagon,
    Light,
    Northway,
    Fog,
    Stone,
    Flood(u8),
    Sun(u8),
    Errands,
    Wildfire,
    Mine,
    Debts,
    /// The engine in the fallen shed.
    Second,
    Glasshouse,
    /// The trail of the wolves, and which way it goes on.
    Wolves(u8),
    /// With the train along a line.
    Journey,
    Collapse,
    /// The weather of a year.
    Year,
    /// Save the world, load it from disk and compare.
    Reload,
    /// Regions and places of the open world, one after the other.
    Tour(alloc::vec::Vec<Stop>),
    Talk,
    Craft(ride::Cruise),
    Passenger,
    Train(rails::Trip),
    /// Somebody at the shore, from cast to catch.
    Angler,
    /// Somebody with a bow behind a deer.
    Hunter,
    /// Under water.
    Diver([f32; 3]),
    /// Work at a laboratory.
    Chemist,
    /// A nuclear plant from its start to its end.
    Plant,
    Coal,
    Express(express::Part),
    /// A Tokamak from the first cold on.
    Ring,
    /// Both of them built block by block.
    Way(way::Way),
    Mason,
    Sandbox,
    /// A helper watches and builds the same.
    Apprentice([i32; 3]),
    /// Somebody walks against a coach.
    Hull,
    Prints,
    /// A helper comes out of a pasture.
    Gate([i32; 3]),
    /// The middle of the tower.
    Crypt([i32; 3]),
    Works(works::Yard),
    Portraits([i32; 3]),
    /// Every size and mood of spiders.
    Spiders([i32; 3]),
    /// One of them on the line of a rod.
    Lure,
    /// The people of the campaign in a row.
    Cast([i32; 3]),
    /// The bed of the host.
    Night([i32; 3]),
    Siege([i32; 3]),
    Shadows(bool),
    Together,
    /// Bottom of a pit.
    Burrow([i32; 3]),
    /// Distant mountains in changing light.
    Peaks,
    /// Nothing happens here.
    Look,
    /// Top of the slope and the way down.
    Rocks([i32; 3], [i32; 2]),
}

/// Where to stand and what to look at.
#[derive(PartialEq, Clone, Copy)]
pub struct Stop {
    from: [f32; 3],
    to: [f32; 3],
}

const W: i32 = 6;
const H: i32 = 11;

impl Demo {
    pub fn build(s: &mut GameState) -> Demo {
        let (x, _, z) = s.sim.world.spawn();
        let (x, z) = (x as i32 - W / 2, z as i32 - 17);
        let y = (0..=W).flat_map(|i| [s.sim.world.top(x + i, z), s.sim.world.top(x + i, z + W)]).max().unwrap_or(70);
        let demo = Demo { tower: [x, y + 1, z], begin: anyos_std::sys::uptime_ms(), stage: 0, scene: Scene::Collapse, by_hand: false, reload_at: None, home: None, pasture: None, shore: None, grows: false };
        demo.raise(s);
        demo
    }

    fn of(scene: Scene) -> Demo {
        Demo { tower: [0; 3], begin: anyos_std::sys::uptime_ms(), stage: u32::MAX, scene, by_hand: false, reload_at: None, home: None, pasture: None, shore: None, grows: false }
    }

    /// Begin at a later stop of a tour.
    pub fn skip(&mut self, stops: u32) {
        self.begin = self.begin.wrapping_sub(stops * 4000);
    }

    pub fn year() -> Demo {
        Demo::of(Scene::Year)
    }

    pub fn tour(s: &GameState) -> Demo {
        use crate::land::{self, Kind, Region};
        let seed = s.sim.world.seed;
        let (x0, z0) = s.sim.world.start;
        let mut stops = alloc::vec::Vec::new();
        for kind in [Kind::Village, Kind::Temple, Kind::Tower] {
            let near = (0..13 * 13).map(|i| (i % 13 - 6, i / 13 - 6));
            let site = near.filter_map(|(x, z)| s.sim.world.site(x0 + x * 192, z0 + z * 192)).filter(|p| p.kind == kind);
            if let Some(p) = site.min_by_key(|p| (p.pos[0] - x0).abs() + (p.pos[2] - z0).abs()) {
                let [x, y, z] = p.pos.map(|v| v as f32);
                let far = if kind == Kind::Village { 30.0 } else { 19.0 };
                stops.push(Stop { from: [x + far * 0.55, y + far * 0.42, z + far], to: [x, y + 3.0, z] });
                if kind == Kind::Village {
                    stops.push(Stop { from: [x + 1.0, y + 2.7, z + 21.0], to: [x, y + 2.5, z] });
                }
            }
        }
        for region in [Region::North, Region::Mountains, Region::Desert, Region::Forest, Region::Meadow] {
            let spot = (0..4000i32).find_map(|i| {
                let (sin, cos) = crate::math::sin_cos(i as f32 * 0.37 % 6.283);
                let (x, z) = (x0 + (sin * i as f32 * 0.25) as i32, z0 + (cos * i as f32 * 0.25) as i32);
                let all = [(0, 0), (30, 0), (-30, 0), (0, -30), (0, -60)];
                let same = all.iter().all(|&(dx, dz)| land::column(seed, x + dx, z + dz, None, None).region == region);
                (same && s.sim.world.height(x, z) > 67).then_some((x, z))
            });
            if let Some((x, z)) = spot {
                let highest = (0..24).map(|i| s.sim.world.height(x, z - i)).max().unwrap_or(80);
                let y = highest as f32 + 8.0;
                stops.push(Stop { from: [x as f32 + 0.5, y, z as f32 + 0.5], to: [x as f32 + 6.0, y - 8.0, z as f32 - 32.0] });
            }
        }
        Demo::of(Scene::Tour(stops))
    }

    /// Four seconds at every stop.
    fn travel(&mut self, s: &mut GameState, second: u32) {
        let Scene::Tour(stops) = &self.scene else { return };
        let stage = second / 4 % stops.len().max(1) as u32;
        let Some(stop) = stops.get(stage as usize).filter(|_| stage != self.stage) else { return };
        self.stage = stage;
        if let Some(place) = self.home {
            home::arrive(s, place, stage);
        }
        if let Some(place) = self.pasture {
            farm::arrive(s, place, stage);
        }
        s.player.set_flying(true);
        s.player.move_to(stop.from[0], stop.from[1], stop.from[2]);
        let way = crate::math::sub(stop.to, stop.from);
        let level = crate::math::length([way[0], 0.0, way[2]]);
        s.player.yaw = crate::math::atan2(way[0], -way[2]);
        s.player.pitch = crate::math::atan2(-way[1], level);
    }

    /// Go to somebody, ask, ask again to swap.
    fn converse(&mut self, s: &mut GameState, second: u32) {
        let (x, y, z) = s.player.position();
        let far = |c: &crate::life::Creature| crate::math::length(crate::math::sub(c.pos, [x, y, z]));
        let people = s.sim.life.creatures.iter().filter(|c| c.species == crate::life::Species::Villager);
        let Some(near) = people.min_by(|a, b| far(a).total_cmp(&far(b))) else { return };
        let (at, away) = (near.pos, far(near));
        if away > 3.5 {
            s.player.move_to(at[0], at[1], at[2] - 2.2);
        }
        let (px, py, pz) = s.player.position();
        let way = crate::math::sub([at[0], at[1] + 1.4, at[2]], [px, py + 1.6, pz]);
        s.player.yaw = crate::math::atan2(way[0], -way[2]);
        s.player.pitch = crate::math::atan2(-way[1], crate::math::length([way[0], 0.0, way[2]]));
        if second / 5 != self.stage && second > 3 && !self.by_hand && crate::session::speak(s) {
            self.stage = second / 5;
            anyos_std::println!("forger: spoke, {} favours done, tasks {:b}", s.goals.favours, s.goals.done);
        }
    }

    pub fn reload() -> Demo {
        Demo { reload_at: Some(5), ..Demo::of(Scene::Reload) }
    }

    /// What has to be the same after loading.
    fn sums(s: &GameState) -> alloc::string::String {
        // A craft counts as the blocks it is moored as.
        let edits = s.sim.moored();
        let hash = edits.iter().fold(0u32, |h, (&(x, y, z), &id)| {
            [x as u32, y as u32, z as u32, id as u32].iter().fold(h, |h, v| (h ^ v).wrapping_mul(0x0100_0193))
        });
        let supplies: u32 = s.inventory.counts_snapshot().iter().map(|&n| n as u32).sum();
        let (x, _, z) = s.player.position();
        let w = &s.sim.weather;
        let helpers = s.sim.life.creatures.iter().filter(|c| c.species == crate::life::Species::Helper).count();
        alloc::format!(
            "story={:?} tasks={:b} favours={} houses={} edits={} hash={:08x} supplies={} helpers={} place={},{} season={} weather={:?} wet={} snow={}",
            s.campaign.as_ref().map(|c| c.story.pack()), s.goals.done, s.goals.favours, s.sim.life.village.done.len(), edits.len(), hash, supplies, helpers, x as i32, z as i32,
            (w.season * 100.0) as i32, w.kind, (w.wet * 20.0 + 0.5) as i32, (w.snow * 20.0 + 0.5) as i32
        )
    }

    /// Vehicles with their places and goods.
    fn vehicles(s: &GameState) -> alloc::string::String {
        let all = s.sim.rails.trains.iter().flat_map(|t| &t.cars).map(|c| alloc::format!("{}:{:?}:{}:{:?} ", c.kind, c.front.cell, c.coal, c.load));
        let farm = s.sim.life.creatures.iter().filter(|c| c.farm.kept).map(|c| {
            let f = &c.farm;
            let n = &c.nature;
            alloc::format!("{:?}:{}:{}:{}:{:?}:{}{}{}{}:{} ", c.species, (f.young * 0.1) as i32, (f.full * 0.1) as i32, (f.wares * 0.1) as i32, f.tie, n.tame as u8, n.stage, n.plates, n.meals, c.master)
        });
        all.chain(farm).collect()
    }

    /// Open saved worlds one after the other, say what is in them and whether
    /// a file changed that could not be opened.
    pub fn check_saves(s: &mut GameState, ids: &str) {
        for id in ids.split(',') {
            let text = || anyos_std::fs::read_to_string(&crate::save::world_file_path(id)).unwrap_or_default();
            let before = text();
            s.current_world_id.clear();
            crate::menu::open_world(s, id);
            let opened = s.current_world_id == id;
            if opened {
                anyos_std::println!("[forger/open] {} {}", id, Self::sums(s));
                anyos_std::println!("[forger/open] {} trains {}", id, Self::vehicles(s));
            }
            crate::state::save_if_needed(s);
            let copy = anyos_std::fs::read_to_string(&crate::save::original_path(id, 1)).is_ok_and(|kept| kept == before);
            anyos_std::println!("[forger/open] {} opened={} bytes={} untouched={} copy={}", id, opened, before.len(), before == text(), copy);
        }
    }

    fn check_reload(s: &mut GameState) {
        let Some(summary) = crate::save::create_world("Reload", s.sim.world.seed, s.vitals.survival) else {
            anyos_std::println!("[forger/reload] cannot create a world");
            return;
        };
        s.current_world_id = summary.id.clone();
        s.current_world_name = summary.name;
        crate::state::save_if_needed(s);
        let (before, trains) = (Self::sums(s), Self::vehicles(s));
        let flasks = s.sim.labs.vessels.clone();
        let lore = s.sim.life.lore.clone();
        let charts = s.sim.charts.clone();
        let markets = s.sim.life.village.markets.clone();
        let lifts = s.sim.machines.lifts.heights();
        let (science, cores, rings) = (s.sim.science.clone(), s.sim.reactors.units.clone(), s.sim.rings.units.clone());
        crate::menu::open_world(s, &summary.id);
        let kept = flasks.iter().all(|(at, v)| s.sim.labs.vessels.get(at).is_some_and(|n| n.burner == v.burner && (n.full() - v.full()).abs() < 0.01 && (n.heat - v.heat).abs() < 0.1));
        anyos_std::println!("[forger/reload] flasks same={} {}", kept && flasks.len() == s.sim.labs.vessels.len(), flasks.len());
        let (old, new) = (lore.helpers.get(&crate::net::server::HOST), s.sim.life.lore.helpers.get(&crate::net::server::HOST));
        let same = lore.tactics == s.sim.life.lore.tactics && old.map(|h| (&h.works, h.skills, &h.taste)) == new.map(|h| (&h.works, h.skills, &h.taste));
        anyos_std::println!("[forger/reload] learnt same={} parts={}", same, new.map_or(0, |h| h.works.now.parts.len()));
        let now = &s.sim.life.village.markets;
        let near = |a: &crate::life::market::Market, b: &crate::life::market::Market| {
            a.trades == b.trades && a.seen == b.seen && (a.grudge - b.grudge).abs() < 0.01 && a.stock.iter().all(|(id, n)| b.stock.get(id).is_some_and(|m| (m - n).abs() < 0.01))
        };
        let same = now.now == markets.now && now.all.len() == markets.all.len() && markets.all.iter().all(|(at, m)| now.all.get(at).is_some_and(|n| near(m, n)));
        anyos_std::println!("[forger/reload] markets same={} {}", same, now.all.len());
        anyos_std::println!("[forger/reload] charts same={} {}", charts == s.sim.charts, charts.values().map(|c| c.len()).sum::<usize>());
        anyos_std::println!("[forger/reload] lifts {:?} told {:?}", lifts, s.sim.machines.lifts.told);
        let found = &s.sim.science;
        let same = found.visited == science.visited && found.made == science.made && found.research.deeds == science.research.deeds && found.research.known & science.research.known == science.research.known;
        anyos_std::println!("[forger/reload] science same={} {:?}", same, found.research.deeds);
        let near = |a: &crate::reactor::Core, b: &crate::reactor::Core| (a.heat - b.heat).abs() < 1.0 && (a.fuel - b.fuel).abs() < 0.01 && (a.rods - b.rods).abs() < 0.01 && (a.flux - b.flux).abs() < 0.01;
        let same = cores.iter().all(|(at, u)| s.sim.reactors.units.get(at).is_some_and(|n| near(&u.core, &n.core)));
        anyos_std::println!("[forger/reload] cores same={} {}", same, s.sim.reactors.units.len());
        let near = |a: &crate::sim::ring::Unit, b: &crate::sim::ring::Unit| a.wish == b.wish && (a.ring.heat - b.ring.heat).abs() < 1.0 && (a.ring.cold - b.ring.cold).abs() < 0.1 && (a.ring.fuel - b.ring.fuel).abs() < 0.01 && a.ring.wear == b.ring.wear;
        let same = rings.iter().all(|(at, u)| s.sim.rings.units.get(at).is_some_and(|n| near(u, n)));
        anyos_std::println!("[forger/reload] rings same={} {}", same, s.sim.rings.units.len());
        let after = Self::sums(s);
        anyos_std::println!("[forger/reload] trains same={} {}", trains == Self::vehicles(s), trains);
        anyos_std::println!("[forger/reload] same={} {} | {}", before == after, before, after);
    }

    /// The seconds since the last picture. A slow one takes longer than a
    /// second, and no step of a scene may be left out then.
    fn missed(&mut self, second: u32) -> core::ops::RangeInclusive<u32> {
        let first = self.stage.wrapping_add(1);
        self.stage = second;
        first..=second
    }

    /// Work on every second since the last picture, or once more on the same.
    fn each(&mut self, second: u32, mut work: impl FnMut(u32, bool)) {
        if second == self.stage {
            return work(second, false);
        }
        self.missed(second).for_each(|second| work(second, true));
    }

    /// Every four seconds another season or weather.
    fn show_year(&mut self, s: &mut GameState, second: u32) {
        use crate::weather::Kind::*;
        let days = [(0.5, Clear, 0.0, 0.0), (2.5, Clear, 0.0, 0.0), (2.6, Rain, 1.0, 0.0), (1.5, Storm, 1.0, 0.0), (3.5, Rain, 0.0, 0.8), (3.6, Clear, 0.0, 1.0)];
        let stage = second / 4 % days.len() as u32;
        if stage != self.stage {
            self.stage = stage;
            let (season, kind, wet, snow) = days[stage as usize];
            s.sim.weather.set(season, kind, wet, snow);
            s.sim.weather.settle();
        }
    }

    fn raise(&self, s: &mut GameState) {
        let [x0, y0, z0] = self.tower;
        for x in 0..=W {
            for z in 0..=W {
                let edge = x == 0 || z == 0 || x == W || z == W;
                let corner = (x == 0 || x == W) && (z == 0 || z == W);
                // Foundations down to the ground, then walls and floors.
                let mut y = y0 - 1;
                while y > 1 && !s.sim.world.is_solid(x0 + x, y, z0 + z) {
                    s.sim.world.set_block(x0 + x, y, z0 + z, block::STONE);
                    y -= 1;
                }
                for y in 0..=H {
                    let id = if y == 0 || y == 5 || y == H {
                        block::WOOD_PLANKS
                    } else if corner {
                        block::COBBLESTONE
                    } else if edge && y % 5 >= 2 && y % 5 <= 3 && (x + z) % 2 == 1 {
                        block::GLASS
                    } else if edge {
                        block::BRICK
                    } else {
                        continue;
                    };
                    s.sim.world.set_block(x0 + x, y0 + y, z0 + z, id);
                }
            }
        }
    }

    pub fn play(&mut self, s: &mut GameState, now: u32) {
        let second = now.wrapping_sub(self.begin) / 1000;
        if self.grows && second > 12 {
            garden::hurry(s, 1.0 / 50.0);
        }
        if self.reload_at.is_some_and(|at| second >= at) {
            self.reload_at = None;
            return Self::check_reload(s);
        }
        match self.scene {
            Scene::Year => return self.show_year(s, second),
            Scene::Angler if second < 2 || self.by_hand => return,
            Scene::Angler => return fishing::angle(s),
            Scene::Diver(deep) => return diving::act(s, second, deep),
            Scene::Chemist => return chemistry::work(s, second),
            Scene::Rocks(top, way) if second >= 4 && second / 3 != self.stage => {
                self.stage = second / 3;
                return rolling::release(s, top, way);
            }
            Scene::Way(ref mut way) => return way.step(s),
            Scene::Ring if second != self.stage => {
                return self.missed(second).for_each(|second| ring::act(s, second));
            }
            Scene::Express(part) if second != self.stage => {
                return self.missed(second).for_each(|second| express::act(s, part, second));
            }
            Scene::Express(_) => return,
            Scene::Coal if second != self.stage => {
                return self.missed(second).for_each(|second| coal::act(s, second));
            }
            Scene::Plant if second != self.stage => {
                return self.missed(second).for_each(|second| plant::act(s, second));
            }
            Scene::Works(yard) if second != self.stage => {
                return self.missed(second).for_each(|second| works::act(s, yard, second));
            }
            Scene::Crypt(at) if second != self.stage => {
                return self.missed(second).for_each(|second| crypt::act(s, at, second));
            }
            Scene::Burrow(at) if second != self.stage => {
                return self.missed(second).for_each(|second| burrow::each(s, at, second));
            }
            Scene::Burrow(_) => return,
            Scene::Peaks if second != self.stage => {
                return self.missed(second).for_each(|second| peaks::act(s, second));
            }
            Scene::Peaks => return,
            Scene::Portraits(at) => return portraits::act(s, at, now.wrapping_sub(self.begin)),
            Scene::Spiders(at) => return spiders::act(s, at, now.wrapping_sub(self.begin)),
            Scene::Lure => return spiders::lure(s),
            Scene::Cast(at) => return portraits::stand(s, at, now.wrapping_sub(self.begin)),
            Scene::Apprentice(at) if second != self.stage => {
                return self.missed(second).for_each(|second| apprentice::act(s, at, second));
            }
            Scene::Prints if second != self.stage => {
                return self.missed(second).for_each(|second| prints::act(s, second));
            }
            Scene::Hull if second != self.stage => {
                return self.missed(second).for_each(|second| hull::act(s, second));
            }
            Scene::Gate(at) if second != self.stage => {
                return self.missed(second).for_each(|second| farm::call(s, at, second));
            }
            Scene::Sandbox if second != self.stage => {
                return self.missed(second).for_each(|second| sandbox::act(s, second));
            }
            Scene::Rocks(..) | Scene::Crypt(_) | Scene::Works(_) | Scene::Plant | Scene::Coal | Scene::Ring | Scene::Look | Scene::Sandbox | Scene::Apprentice(_) | Scene::Gate(_) | Scene::Hull | Scene::Prints => return,
            Scene::Mason => return casting::work(s, second),
            Scene::Hunter if self.by_hand => return,
            Scene::Hunter => return hunt::stalk(s, now.wrapping_sub(self.begin)),
            Scene::Reload => return,
            Scene::Tour(_) => return self.travel(s, second),
            Scene::Talk => return self.converse(s, second),
            Scene::Chapter if second != self.stage => {
                return self.missed(second).for_each(|second| lastrail::tell(s, second));
            }
            Scene::Chapter => return,
            Scene::Light => {
                return self.each(second, |second, new| light::work(s, second, new));
            }
            Scene::Northway => {
                return self.each(second, |second, new| northway::work(s, second, new));
            }
            Scene::Fog => {
                return self.each(second, |second, new| fog::work(s, second, new));
            }
            Scene::Second => {
                return self.each(second, |second, new| second::work(s, second, new));
            }
            Scene::Glasshouse => {
                return self.each(second, |second, new| glasshouse::work(s, second, new));
            }
            Scene::Together => {
                together::work(s, second, second != self.stage);
                self.stage = second;
            }
            Scene::Night(bed) => {
                night::work(s, second, second != self.stage, bed);
                self.stage = second;
            }
            Scene::Shadows(one) => {
                shadows::work(s, second, second != self.stage, one);
                self.stage = second;
            }
            Scene::Siege(at) => {
                siege::work(s, second, second != self.stage, at);
                self.stage = second;
            }
            Scene::Ice => {
                return self.each(second, |second, new| ice::work(s, second, new));
            }
            Scene::Wolves(way) => {
                return self.each(second, |second, new| wolves::work(s, way, second, new));
            }
            Scene::Debts => {
                return self.each(second, |second, new| debts::work(s, second, new));
            }
            Scene::Mine => {
                return self.each(second, |second, new| mine::work(s, second, new));
            }
            Scene::Cape => {
                let shore = self.shore;
                return self.each(second, |second, new| cape::work(s, shore, second, new));
            }
            Scene::Wildfire => {
                return self.each(second, |second, new| wildfire::work(s, second, new));
            }
            Scene::Errands => {
                return self.each(second, |second, new| errands::work(s, second, new));
            }
            Scene::Sun(way) => {
                return self.each(second, |second, new| sun::work(s, way, second, new));
            }
            Scene::Flood(held) => {
                return self.each(second, |second, new| flood::work(s, held, second, new));
            }
            Scene::Stone => {
                return self.each(second, |second, new| stone::work(s, second, new));
            }
            Scene::Wagon => {
                return self.each(second, |second, new| lastrail::build(s, second, new));
            }
            Scene::Craft(cruise) => return self.cruise(s, now, cruise),
            Scene::Train(trip) => return self.travel_by_train(s, now, trip),
            Scene::Journey => return self.go_far(s, second),
            Scene::Passenger => return self.go_aboard(s, second),
            Scene::Collapse => {}
        }
        let [x0, y0, z0] = self.tower;
        if self.stage == 0 && second >= 8 {
            self.stage = 1;
            let mut gone = alloc::vec::Vec::new();
            for x in 0..=W {
                for z in 0..=W {
                    if x == 0 || z == 0 || x == W || z == W {
                        for y in 1..=2 {
                            let cell = [x0 + x, y0 + y, z0 + z];
                            s.sim.world.set_block(cell[0], cell[1], cell[2], block::AIR);
                            gone.push(cell);
                        }
                    }
                }
            }
            s.sim.bodies.collapse(&mut s.sim.world, &mut s.sim.flow, &gone, [0.0, 0.0, -1.0]);
        }
        if self.stage == 1 && second >= 14 {
            self.stage = 2;
            // The nearest tree in view.
            let (px, _, pz) = s.player.position();
            let (px, pz) = (px as i32, pz as i32);
            let trunk = (3..24i32).flat_map(|d| (-d..=d).map(move |x| (px + x, pz - d))).find_map(|(x, z)| {
                (66..110).find(|&y| {
                    s.sim.world.get_block(x, y, z) == block::WOOD_LOG && s.sim.world.get_block(x, y - 1, z) == block::GRASS
                }).map(|y| [x, y, z])
            });
            if let Some(cell) = trunk {
                s.sim.world.set_block(cell[0], cell[1], cell[2], block::AIR);
                s.sim.bodies.collapse(&mut s.sim.world, &mut s.sim.flow, &[cell], [1.0, 0.0, 0.2]);
            }
        }
    }
}

/// One of every kind of creature side by side in front of the player.
pub fn zoo(s: &mut GameState) {
    use crate::life::{Order, Species};
    let (x, _, z) = s.player.position();
    let kinds = [Species::Woolly, Species::Hopper, Species::Hen, Species::Shaggy, Species::Husk, Species::Helper];
    for (i, species) in kinds.into_iter().enumerate() {
        let (cx, cz) = (x as i32 + 2 + i as i32 * 2, z as i32 - 3 - i as i32 % 2);
        let Some(y) = crate::life::ground(&s.sim.world, cx, cz) else { continue };
        let c = s.sim.life.add(species, [cx as f32 + 0.5, y as f32, cz as f32 + 0.5]);
        c.ahead = [0.0, 0.0, 1.0];
        c.order = Order::Stay;
        c.master = crate::net::server::HOST;
    }
}

/// A server and another guest on this machine, to play with both.
pub fn company(alone: bool) {
    crate::net::keys::keep("server.conf", "title = Runas Welt\nworld = Test\nsurvival = no\npassword = Eikdal1903\ninternet = yes\ngreeting = Willkommen in Eikdal!\nwait = 5\ntries = 2\n");
    anyos_std::process::spawn_here(FORGER, "Forger --server");
    anyos_std::process::sleep(2500);
    if alone {
        for order in ["--after=22 --tell=who", "--after=24 --tell=say Gleich ist Schluss", "--after=34 --tell=stop"] {
            anyos_std::process::spawn_here(FORGER, &alloc::format!("Forger {}", order));
        }
        return;
    }
    // Somebody who does not know the password stays outside.
    anyos_std::process::spawn_here(FORGER, "Forger --join=127.0.0.1 --password=falsch");
    anyos_std::process::sleep(9000);
    anyos_std::process::spawn_here(FORGER, "Forger --join=127.0.0.1 --password=Eikdal1903");
    anyos_std::process::sleep(5000);
}

/// A server that falls over and comes back, for guests to live through.
pub fn outage() {
    let server = anyos_std::process::spawn_here(FORGER, "Forger --server --world=Outage --creative");
    anyos_std::process::sleep(26_000);
    anyos_std::println!("forger: server killed, {}", anyos_std::process::kill(server));
    anyos_std::process::sleep(5000);
    anyos_std::process::spawn_here(FORGER, "Forger --server --world=Outage --creative");
    // It would end together with this process.
    anyos_std::process::sleep(600_000);
}

/// A guest of the game in this process.
pub fn visitor() {
    anyos_std::process::spawn_here(FORGER, "Forger --join=127.0.0.1 --aboard --fps-log");
}

/// The village next to where players begin: around it, or at the first
/// railway station.
fn nearest_village(s: &GameState) -> Option<crate::land::Site> {
    let world = &s.sim.world;
    let (x0, z0) = world.start;
    let around = (0..49).filter_map(|i| world.village(x0 + (i % 7 - 3) * 192, z0 + (i / 7 - 3) * 192));
    let near = around.min_by_key(|p| (p.pos[0] - x0).abs() + (p.pos[2] - z0).abs());
    near.or_else(|| {
        let [x, _, z] = world.lines.home()?;
        (0..5).find_map(|i| world.village(x, z - i * 15))
    })
}

/// The well of the nearest village, and a house with a hole in it.
pub fn village(s: &mut GameState) -> Demo {
    let (x0, z0) = s.sim.world.start;
    let site = nearest_village(s);
    let [x, h, z] = site.map_or([x0, 70, z0], |p| p.pos);
    s.sim.world.ensure_chunks_around(x, z, 3);
    if let Some(house) = site.and_then(|p| crate::land::houses(&p).next()) {
        let [bx, by, bz] = house.bed();
        for (dx, dy, dz) in (0..9 * 5 * 3).map(|i| (i % 9 - 4, i / 9 % 5, -(i / 45) - 2)) {
            s.sim.world.set_block(bx + dx, by + dy, bz + dz, crate::block::AIR);
        }
    }
    // In reach from both places.
    for (dx, dz) in [(-1, -9), (-5, 2)] {
        s.sim.world.set_block(x + dx, h + 1, z + dz, crate::block::WORKBENCH);
    }
    let at = |dx: f32, up: f32, dz: f32| [x as f32 + dx, h as f32 + up, z as f32 + dz];
    let stops = alloc::vec![Stop { from: at(1.0, 4.5, -11.0), to: at(4.0, 1.5, 4.0) }, Stop { from: at(-7.0, 3.2, 3.5), to: at(3.0, 1.2, 0.0) }];
    Demo::of(Scene::Tour(stops))
}

/// The nearest village on a line of its own, with generators beside it.
pub fn grid(s: &mut GameState) -> Demo {
    let demo = village(s);
    if let Some([x, h, z]) = nearest_village(s).map(|p| p.pos) {
        let mut set = |dx: i32, dz: i32, id| s.sim.world.set_block(x + dx, h + 1, z + dz, id);
        set(1, -5, crate::block::STATION);
        for i in 2..=7 {
            set(i, -5, crate::block::CABLE);
            set(i, -6, if i < 7 { crate::block::fueled(crate::block::TANK) } else { crate::block::LAMP });
        }
    }
    demo
}

/// A talk with somebody in the nearest village, with goods to swap.
pub fn talk(s: &mut GameState) -> Demo {
    village(s);
    let site = nearest_village(s);
    if let Some([x, h, z]) = site.map(|p| p.pos) {
        s.player.move_to(x as f32 + 3.5, h as f32 + 1.0, z as f32 + 3.5);
    }
    for id in crate::inventory::MATERIALS {
        for _ in 0..40 {
            s.inventory.add_block(id);
        }
    }
    Demo::of(Scene::Talk)
}

/// A pond with torches at its shore beside a hut of two rooms, only one of
/// which has a torch.
pub fn pond(s: &mut GameState) -> Demo {
    use crate::block::*;
    let (px, _, pz) = s.player.position();
    let (x0, z0) = (px as i32 - 9, pz as i32 - 16);
    let y = (0..18).flat_map(|i| [s.sim.world.top(x0 + i, z0), s.sim.world.top(x0 + i, z0 + 13)]).max().unwrap_or(70);
    let w = &mut s.sim.world;
    for x in 0..19 {
        for z in 0..14 {
            for deep in (1..y).rev().take_while(|&d| d > y - 24) {
                if !w.is_solid(x0 + x, deep, z0 + z) {
                    w.set_block(x0 + x, deep, z0 + z, STONE);
                }
            }
            let (dx, dz) = (x as f32 - 4.6, z as f32 - 6.2);
            let round = dx * dx / 20.0 + dz * dz / 30.0;
            let floor = if x > 10 { WOOD_PLANKS } else if round < 1.5 { SAND } else { GRASS };
            w.set_block(x0 + x, y - 1, z0 + z, if floor == GRASS { DIRT } else { floor });
            w.set_block(x0 + x, y, z0 + z, if round < 1.0 { WATER } else { floor });
            for above in 1..20 {
                if w.get_block(x0 + x, y + above, z0 + z) != AIR {
                    w.set_block(x0 + x, y + above, z0 + z, AIR);
                }
            }
        }
    }
    let mut put = |x: i32, up: i32, z: i32, id| w.set_block(x0 + x, y + up, z0 + z, id);
    for (x, z) in [(1, 0), (8, 0), (10, 9)] {
        put(x, 1, z, WOOD_LOG);
        put(x, 2, z, TORCH);
    }
    for x in 11..19 {
        for z in 1..8 {
            for up in 1..4 {
                if z == 1 || matches!(x, 11 | 15 | 18) {
                    put(x, up, z, BRICK);
                }
            }
            put(x, 4, z, WOOD_PLANKS);
        }
    }
    put(13, 1, 3, TORCH);
    let at = |x: f32, up: f32, z: f32| [x0 as f32 + x, y as f32 + up, z0 as f32 + z];
    let stops = alloc::vec![Stop { from: at(10.5, 6.0, 17.5), to: at(9.0, 1.0, 4.0) }, Stop { from: at(6.5, 3.2, 13.5), to: at(4.5, 0.5, 5.0) }];
    Demo::of(Scene::Tour(stops))
}

/// Glass, gates, lamps and explosives on a paved place before the player.
pub fn workshop(s: &mut GameState) {
    use crate::block::*;
    let (px, _, pz) = s.player.position();
    let (x0, z0) = (px as i32 - 7, pz as i32 - 15);
    let y = (0..15).flat_map(|i| [s.sim.world.top(x0 + i, z0), s.sim.world.top(x0 + i, z0 + 11)]).max().unwrap_or(70);
    let w = &mut s.sim.world;
    for x in 0..15 {
        for z in 0..12 {
            let mut deep = y;
            while deep > 1 && !w.is_solid(x0 + x, deep, z0 + z) {
                w.set_block(x0 + x, deep, z0 + z, STONE);
                deep -= 1;
            }
            w.set_block(x0 + x, y, z0 + z, STONE);
            for above in 1..14 {
                if w.get_block(x0 + x, y + above, z0 + z) != AIR {
                    w.set_block(x0 + x, y + above, z0 + z, AIR);
                }
            }
        }
    }
    let mut put = |x: i32, up: i32, z: i32, id| w.set_block(x0 + x, y + up, z0 + z, id);
    // A glass house with a lamp in it.
    for x in 0..=4 {
        for z in 0..=4 {
            for up in 1..=4 {
                let edge = x == 0 || z == 0 || x == 4 || z == 4;
                let corner = (x == 0 || x == 4) && (z == 0 || z == 4);
                if up == 4 || edge {
                    put(x, up, z, if corner { WOOD_LOG } else { GLASS });
                }
            }
        }
    }
    put(2, 1, 2, BRICK);
    put(2, 2, 2, TORCH);
    // Two switches, an XOR gate, and lamps. Towards the player is south.
    for (x, id) in [(7, SWITCH_ON), (11, SWITCH)] {
        put(x, 1, 10, BATTERY);
        put(x, 1, 9, id);
        put(x, 1, 8, CABLE);
        put(x, 1, 7, CABLE);
    }
    for x in [8, 10] {
        put(x, 1, 7, CABLE);
    }
    put(9, 1, 7, gate_cell(GATE_XOR, 0, false));
    for z in 4..=6 {
        put(9, 1, z, CABLE);
    }
    for x in 7..=11 {
        put(x, 1, 3, if x % 2 == 1 { LAMP } else { CABLE });
        put(x, 1, 4, CABLE);
    }
    // All gates to look at, and a wall with charges.
    for (i, gate) in [GATE_AND, GATE_OR, GATE_NOT].into_iter().enumerate() {
        put(13, 1, 10 - i as i32 * 2, gate_cell(gate, 0, false));
    }
    for x in 6..=13 {
        for up in 1..=3 {
            put(x, up, 0, BRICK);
        }
    }
    put(10, 1, 1, CHARGE);
    put(12, 1, 1, CHARGE);
    s.player.move_to(x0 as f32 + 4.2, y as f32 + 2.6, z0 as f32 + 8.6);
    s.sim.circuit.light(&mut s.sim.world, [x0 + 10, y + 1, z0 + 1], 14.0);
}
