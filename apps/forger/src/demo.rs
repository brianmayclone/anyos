//! Scenes of the showcase, for pictures and measurements.

use crate::block;
use crate::state::GameState;

/// A tower and a tree in front of the player that come down one after the
/// other, again and again.
pub struct Demo {
    tower: [i32; 3],
    begin: u32,
    stage: u32,
}

const W: i32 = 6;
const H: i32 = 11;

impl Demo {
    pub fn build(s: &mut GameState) -> Demo {
        let (x, _, z) = s.sim.world.spawn();
        let (x, z) = (x as i32 - W / 2, z as i32 - 17);
        let y = (0..=W).flat_map(|i| [s.sim.world.top(x + i, z), s.sim.world.top(x + i, z + W)]).max().unwrap_or(70);
        let demo = Demo { tower: [x, y + 1, z], begin: anyos_std::sys::uptime_ms(), stage: 0 };
        demo.raise(s);
        demo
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
