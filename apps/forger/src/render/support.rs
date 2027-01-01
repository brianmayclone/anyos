//! The nine tiles that can lie below a walking figure. Resolve each touched
//! column at most once, including bridge decks, in this picture only.
use crate::{
    math::*,
    relief::{self, Slope},
    world::World,
};
use core::cell::OnceCell;

pub(super) struct Support<'a> {
    world: &'a World,
    pos: V3,
    tiles: [OnceCell<Option<Slope>>; 9],
    fade: f32,
}

fn tile(world: &World, at: [i32; 3]) -> Option<Slope> {
    relief::slope(world, at).or_else(|| {
        let top = relief::floor_of(world, at)?;
        Some(Slope {
            cell: top,
            corners: [(top + 1) as f32; 4],
            shared: [false; 4],
        })
    })
}

impl<'a> Support<'a> {
    pub fn new(world: &'a World, pos: V3, eye: V3) -> Option<Self> {
        let distance = length(sub(pos, eye));
        if distance >= 40.0 {
            return None;
        }
        let here = cell(pos);
        let centre = tile(world, here)?;
        let h = centre.at(pos[0] - here[0] as f32, pos[2] - here[2] as f32);
        // A remote pose has no reliable grounded bit. Never pull somebody
        // down out of a jump or up through the roof of a cave.
        let error = (pos[1] - h).abs();
        if error >= 0.14 {
            return None;
        }
        let tiles = core::array::from_fn(|_| OnceCell::new());
        tiles[4].set(Some(centre)).unwrap();
        let fade = ((40. - distance) / 10.).min(1.) * ((0.14 - error) / 0.10).min(1.);
        Some(Self {
            world,
            pos,
            tiles,
            fade,
        })
    }

    pub fn height(&self, x: f32, z: f32) -> f32 {
        let [cx, cy, cz] = cell(self.pos);
        let (a, b) = (floor(x), floor(z));
        let (i, j) = (a - cx + 1, b - cz + 1);
        let y = self.pos[1];
        if !(0..3).contains(&i) || !(0..3).contains(&j) {
            return y;
        }
        let tile = self.tiles[(i + 3 * j) as usize].get_or_init(|| tile(self.world, [a, cy, b]));
        let Some(tile) = tile else {
            return y;
        };
        let rise = tile.at(x - a as f32, z - b as f32) - y;
        let reach = sub([x, y, z], self.pos);
        let excess = (rise.abs() - 0.15).max(0.);
        if excess * excess > 1.5625 * dot(reach, reach) {
            return y;
        }
        y + rise * self.fade
    }
}

use super::{movers::Movers, stance};
use crate::life::{Creature, Species};

impl Support<'_> {
    // At a wall keep the upper body inside its collision envelope. Feet
    // still follow the slope. The same applies to externally held tools.
    fn tight(&self) -> bool {
        let [x, y, z] = cell(self.pos);
        (z - 1..=z + 1).any(|b| {
            (x - 1..=x + 1)
                .any(|a| self.world.is_solid(a, y + 1, b) && self.world.natural(a, b) < y + 1)
        })
    }

    pub fn dress(&self, mesh: &mut [f32], hip: Option<f32>, hands: bool) {
        let [x, y, z] = self.pos;
        let h = |a, b| self.height(a, b);
        let radius = if hip.is_none() { 0.6 } else { 0.85 };
        if [-radius, 0., radius].iter().all(|dx| {
            [-radius, 0., radius]
                .iter()
                .all(|dz| h(x + dx, z + dz) == y)
        }) && self.tiles.iter().all(|t| {
            t.get()
                .copied()
                .flatten()
                .is_none_or(|s| s.corners == [y; 4])
        }) {
            return;
        }
        if hands || self.tight() {
            stance::legs(mesh, self.pos, &h);
        } else {
            stance::fit(mesh, self.pos, hip, &h);
        }
    }
}

impl Movers {
    pub(crate) fn walker(&mut self, world: &World, c: &Creature, now: u32) {
        let standing = c.grounded && !c.species.is_adrift() && !c.is_down();
        let ground = if standing {
            Support::new(world, c.pos, self.eye)
        } else {
            None
        };
        if c.species == Species::Deer && !c.is_down() && !c.farm.lying {
            let height = |x, z| ground.as_ref().map_or(c.pos[1], |g| g.height(x, z));
            let turf = ground.is_some() && {
                let [x, y, z] = relief::standing(world, c.pos);
                world.get_block(x, y - 1, z) == crate::block::GRASS
            };
            self.live_stag(
                c,
                now,
                &height,
                turf,
                ground.as_ref().is_some_and(Support::tight),
            );
        } else {
            let start = self.vertices.len();
            self.creature(c, now);
            if let Some(ground) = ground {
                ground.dress(
                    &mut self.vertices[start..],
                    c.is_animal().then(|| c.size().1 * 0.55),
                    c.species == Species::Helper,
                );
            }
        }
    }
}
