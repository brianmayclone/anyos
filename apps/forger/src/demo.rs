//! Scenes of the showcase, for pictures and measurements.

use crate::block;
use crate::state::GameState;

/// A tower and a tree in front of the player that come down one after the
/// other, again and again.
pub struct Demo {
    tower: [i32; 3],
    begin: u32,
    stage: u32,
    scene: Scene,
}

#[derive(PartialEq)]
enum Scene {
    Collapse,
    /// The weather of a year.
    Year,
    /// Save the world, load it from disk and compare.
    Reload,
}

const W: i32 = 6;
const H: i32 = 11;

impl Demo {
    pub fn build(s: &mut GameState) -> Demo {
        let (x, _, z) = s.sim.world.spawn();
        let (x, z) = (x as i32 - W / 2, z as i32 - 17);
        let y = (0..=W).flat_map(|i| [s.sim.world.top(x + i, z), s.sim.world.top(x + i, z + W)]).max().unwrap_or(70);
        let demo = Demo { tower: [x, y + 1, z], begin: anyos_std::sys::uptime_ms(), stage: 0, scene: Scene::Collapse };
        demo.raise(s);
        demo
    }

    pub fn year() -> Demo {
        Demo { tower: [0; 3], begin: anyos_std::sys::uptime_ms(), stage: u32::MAX, scene: Scene::Year }
    }

    pub fn reload() -> Demo {
        Demo { tower: [0; 3], begin: anyos_std::sys::uptime_ms(), stage: 0, scene: Scene::Reload }
    }

    /// What has to be the same after loading.
    fn sums(s: &GameState) -> alloc::string::String {
        let hash = s.sim.world.modifications.iter().fold(0u32, |h, (&(x, y, z), &id)| {
            [x as u32, y as u32, z as u32, id as u32].iter().fold(h, |h, v| (h ^ v).wrapping_mul(0x0100_0193))
        });
        let supplies: u32 = s.inventory.counts_snapshot().iter().map(|&n| n as u32).sum();
        let (x, y, z) = s.player.position();
        let w = &s.sim.weather;
        let helpers = s.sim.life.creatures.iter().filter(|c| c.species == crate::life::Species::Helper).count();
        alloc::format!(
            "edits={} hash={:08x} supplies={} helpers={} place={},{},{} season={} weather={:?} wet={} snow={}",
            s.sim.world.modifications.len(), hash, supplies, helpers, x as i32, y as i32, z as i32,
            (w.season * 100.0) as i32, w.kind, (w.wet * 20.0 + 0.5) as i32, (w.snow * 20.0 + 0.5) as i32
        )
    }

    fn check_reload(&mut self, s: &mut GameState, second: u32) {
        if self.stage == 0 && second >= 5 {
            self.stage = 1;
            let Some(summary) = crate::save::create_world("Reload", s.sim.world.seed, false) else {
                anyos_std::println!("[forger/reload] cannot create a world");
                return;
            };
            s.current_world_id = summary.id.clone();
            s.current_world_name = summary.name;
            crate::save_if_needed(s);
            let before = Self::sums(s);
            crate::menu::open_world(s, &summary.id);
            let after = Self::sums(s);
            anyos_std::println!("[forger/reload] same={} {} | {}", before == after, before, after);
        }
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
        match self.scene {
            Scene::Year => return self.show_year(s, second),
            Scene::Reload => return self.check_reload(s, second),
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
    let kinds = [Species::Woolly, Species::Hopper, Species::Husk, Species::Helper];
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
pub fn company() {
    const FORGER: &str = "/Applications/Forger.app/Forger";
    anyos_std::process::spawn_here(FORGER, "Forger --server --world=Test --creative");
    anyos_std::process::sleep(1500);
    anyos_std::process::spawn_here(FORGER, "Forger --join=127.0.0.1");
    anyos_std::process::sleep(5000);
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
