//! What the products of the laboratory do outside: acid eats stone and
//! metal, fertilizer lets a tree shoot up.

use alloc::vec::Vec;

use crate::block::{self, MaterialKind};
use crate::physics::Cell;
use crate::world::World;

/// Seconds until acid is through, and between two steps of a young tree.
pub const EATS: f32 = 3.0;
const SHOOTS: f32 = 0.9;
const TALL: i32 = 5;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// Nothing is left, except what acid leaves alone.
    Eaten(Cell, Option<u8>),
}

#[derive(Default)]
pub struct Uses {
    /// Cells under acid and for how long.
    pub acid: Vec<(Cell, f32)>,
    /// The ground of a young tree, its height and seconds until it grows.
    shoots: Vec<(Cell, i32, f32)>,
}

/// Glass, wood and earth hold acid.
pub fn dissolves(id: u8) -> bool {
    matches!(block::material_kind(id), MaterialKind::Stone | MaterialKind::Metal) && block::is_breakable(id) && !block::is_shaped(id) && !matches!(id, block::BATTERY | block::LAB)
}

impl Uses {
    pub fn acid(&mut self, world: &World, at: Cell) -> bool {
        let [x, y, z] = at;
        let fine = dissolves(world.get_block(x, y, z)) && !self.acid.iter().any(|a| a.0 == at);
        if fine {
            self.acid.push((at, 0.0));
        }
        fine
    }

    pub fn fertilize(&mut self, world: &World, at: Cell) -> bool {
        let [x, y, z] = at;
        let free = (1..=TALL + 2).all(|h| world.get_block(x, y + h, z) == block::AIR);
        let fine = free && matches!(world.get_block(x, y, z), block::GRASS | block::DIRT) && !self.shoots.iter().any(|s| s.0 == at);
        if fine {
            self.shoots.push((at, 0, SHOOTS));
        }
        fine
    }

    pub fn step(&mut self, world: &mut World, stands: impl Fn(Cell) -> bool, dt: f32) -> Vec<Sign> {
        let mut signs = Vec::new();
        self.acid.retain_mut(|(at, age)| {
            *age += dt;
            let id = world.get_block(at[0], at[1], at[2]);
            if !dissolves(id) {
                return false;
            }
            if *age >= EATS {
                signs.push(Sign::Eaten(*at, (id == block::GOLD_ORE).then_some(block::GOLD)));
            }
            *age < EATS
        });
        self.shoots.retain_mut(|(at, height, wait)| {
            *wait -= dt;
            if *wait > 0.0 {
                return true;
            }
            *wait = SHOOTS;
            let [x, y, z] = *at;
            let next = [x, y + *height + 1, z];
            let before = world.get_block(x, next[1], z);
            // It waits for whoever stands there.
            if stands(next) {
                return true;
            }
            if before != block::AIR && !block::is_leaves(before) || *height > 0 && world.get_block(x, y + *height, z) != block::WOOD_LOG {
                return false;
            }
            world.set_block(x, next[1], z, block::WOOD_LOG);
            *height += 1;
            // The crown goes up with it: what is too low falls off.
            let crown = |h: i32, top: i32| -> i32 {
                match top - h {
                    -1 => 1,
                    0 | 1 => if top > 3 { 2 } else { 1 },
                    2 if top > 3 => 2,
                    _ => 0,
                }
            };
            for h in 1..=*height + 1 {
                let (old, new) = (crown(h, *height - 1), crown(h, *height));
                for (dx, dz) in (-2..=2i32).flat_map(|dx| (-2..=2i32).map(move |dz| (dx, dz))) {
                    let far = dx.abs().max(dz.abs());
                    if dx == 0 && dz == 0 && h <= *height || dx.abs() + dz.abs() > 3 {
                        continue;
                    }
                    let now = world.get_block(x + dx, y + h, z + dz);
                    let within = |r: i32| r > 0 && far <= r;
                    if within(new) && now == block::AIR && !stands([x + dx, y + h, z + dz]) {
                        world.set_block(x + dx, y + h, z + dz, block::LEAVES);
                    } else if within(old) && !within(new) && now == block::LEAVES {
                        world.set_block(x + dx, y + h, z + dz, block::AIR);
                    }
                }
            }
            *height < TALL
        });
        signs
    }
}
