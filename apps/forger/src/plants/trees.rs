//! A tree gets taller block by block, its crown goes up with it.

use alloc::vec::Vec;

use crate::block;
use crate::math::*;
use crate::physics::Cell;
use crate::world::World;

/// Seconds for a block of the trunk, with and without fertilizer.
const FAST: f32 = 0.9;
pub const SLOW: f32 = 16.0;

/// A tree that still grows.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Shoot {
    /// The ground below it.
    pub at: Cell,
    pub height: i32,
    pub goal: i32,
    pub pine: bool,
    pub fast: bool,
    /// Seconds until the next block.
    pub wait: f32,
}

#[derive(Default)]
pub struct Trees {
    pub shoots: Vec<Shoot>,
}

impl Trees {
    /// Begin with a tree on the ground `at`. False without room above.
    pub fn shoot(&mut self, world: &World, at: Cell, pine: bool, fast: bool) -> bool {
        let [x, y, z] = at;
        let mut random = Random((x as u32).wrapping_mul(0x9E37_79B9) ^ (z as u32).wrapping_mul(0x21F0_AAAD) ^ y as u32);
        random.next();
        let goal = if pine { 6 } else { 5 } + (random.unit() * 3.0) as i32;
        let free = (1..=goal + 2).all(|h| {
            let id = world.get_block(x, y + h, z);
            id == block::AIR || block::is_leaves(id) || h == 1 && block::is_sapling(id)
        });
        let fine = free && !self.shoots.iter().any(|s| s.at == at);
        if fine {
            self.shoots.push(Shoot { at, height: 0, goal, pine, fast, wait: if fast { FAST } else { SLOW * 0.2 } });
        }
        fine
    }

    pub fn step(&mut self, world: &mut World, stands: impl Fn(Cell) -> bool, dt: f32) {
        self.shoots.retain_mut(|s| {
            s.wait -= dt;
            if s.wait > 0.0 || !world.is_loaded(s.at[0], s.at[2]) {
                return true;
            }
            s.wait = if s.fast { FAST } else { SLOW };
            grow(world, s, &stands)
        });
    }
}

/// Half of the width of the crown, `h` blocks over the ground.
fn crown(pine: bool, h: i32, top: i32) -> i32 {
    // Nothing hangs down to the ground, and more stays free with the years.
    if h <= (top / 2).min(2) || h < 2 {
        return -1;
    }
    let below = top - h;
    if pine {
        // Skirts that get wider downwards, two blocks of trunk stay free.
        return match below {
            -2 | -1 => 0,
            0 => 1,
            n if n > 0 => if n % 2 == 0 { 1 } else if n < 3 { 2 } else { 3 },
            _ => -1,
        };
    }
    match below {
        -1 => 1,
        0 | 1 => if top > 3 { 2 } else { 1 },
        2 if top > 3 => 2,
        _ => -1,
    }
}

/// One block more. False when it is grown or cannot go on.
fn grow(world: &mut World, s: &mut Shoot, stands: &impl Fn(Cell) -> bool) -> bool {
    let [x, y, z] = s.at;
    let next = [x, y + s.height + 1, z];
    // It waits for whoever stands there.
    if stands(next) {
        return true;
    }
    let before = world.get_block(x, next[1], z);
    let free = before == block::AIR || block::is_leaves(before) || s.height == 0 && block::is_sapling(before);
    if !free || s.height > 0 && world.get_block(x, y + s.height, z) != block::WOOD_LOG {
        return false;
    }
    world.set_block(x, next[1], z, block::WOOD_LOG);
    s.height += 1;
    let leaf = if s.pine { block::NEEDLES } else { block::LEAVES };
    // The crown goes up with it: what is too low falls off.
    for h in 1..=s.height + 2 {
        let (old, new) = (if s.height > 1 { crown(s.pine, h, s.height - 1) } else { -1 }, crown(s.pine, h, s.height));
        for (dx, dz) in (-3..=3i32).flat_map(|dx| (-3..=3i32).map(move |dz| (dx, dz))) {
            if dx == 0 && dz == 0 && h <= s.height {
                continue;
            }
            let within = |r: i32| {
                let (far, round) = (dx.abs().max(dz.abs()), dx.abs() + dz.abs());
                r >= 0 && if s.pine { round <= r + (r > 1) as i32 } else { far <= r && round <= 3 }
            };
            let c = [x + dx, y + h, z + dz];
            let now = world.get_block(c[0], c[1], c[2]);
            if within(new) && now == block::AIR && !stands(c) {
                world.set_block(c[0], c[1], c[2], leaf);
            } else if within(old) && !within(new) && now == leaf {
                world.set_block(c[0], c[1], c[2], block::AIR);
            }
        }
    }
    s.height < s.goal
}
