//! What acid of the laboratory does outside: it eats stone and metal.
//! Fertilizer works in `plants.rs`.

use alloc::vec::Vec;

use crate::block::{self, MaterialKind};
use crate::physics::Cell;
use crate::world::World;

/// Seconds until acid is through.
pub const EATS: f32 = 3.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Sign {
    /// Nothing is left, except what acid leaves alone.
    Eaten(Cell, Option<block::Id>),
}

#[derive(Default)]
pub struct Uses {
    /// Cells under acid and for how long.
    pub acid: Vec<(Cell, f32)>,
}

/// Glass, wood and earth hold acid.
pub fn dissolves(id: block::Id) -> bool {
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

    pub fn step(&mut self, world: &World, dt: f32) -> Vec<Sign> {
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
        signs
    }
}
