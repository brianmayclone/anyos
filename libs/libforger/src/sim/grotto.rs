//! What caves do by themselves: bad air puts torches out, and dripstone comes
//! down with the ceiling it hung from.

use alloc::vec::Vec;

use super::Sim;
use crate::block;
use crate::land::karst;
use crate::life::Person;
use crate::math::floor;
use crate::physics::{centre, Cell};

/// Seconds between two looks at the torches, and how far away they are found.
const PAUSE: f32 = 0.7;
const NEAR: i32 = 10;

impl Sim {
    /// Flames need air as well as people do.
    pub(super) fn smother(&mut self, people: &[Person], dt: f32) {
        if self.world.land < karst::SINCE {
            return;
        }
        self.stuffy -= dt;
        if self.stuffy > 0.0 {
            return;
        }
        self.stuffy = PAUSE;
        for p in people {
            let [x, y, z] = p.pos.map(floor);
            let near = self.world.modifications.range((x - NEAR, i32::MIN, i32::MIN)..=(x + NEAR, i32::MAX, i32::MAX));
            let out: Vec<Cell> = near
                .filter(|((_, b, c), id)| **id == block::TORCH && (b - y).abs() <= NEAR && (c - z).abs() <= NEAR)
                .map(|((a, b, c), _)| [*a, *b, *c])
                .filter(|at| self.world.lines.stale(*at))
                .collect();
            for at in out {
                self.world.set_block(at[0], at[1], at[2], block::TORCH_OUT);
                self.bodies.chips(block::COAL_ORE, centre(at), 3, 0.5);
            }
        }
    }

    /// A row of dripstone falls when nothing holds its upper end any more.
    pub(super) fn unhook(&mut self, at: Cell) {
        let [x, y, z] = at;
        let mut low = y - 1;
        while block::hangs(self.world.get_block(x, low, z)) {
            self.bodies.chips(self.world.get_block(x, low, z), centre([x, low, z]), 9, 1.6);
            self.world.set_block(x, low, z, block::AIR);
            low -= 1;
        }
    }
}
