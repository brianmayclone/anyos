//! Explosions. The pressure falls with the distance and with everything
//! that stands in its way, so a wall protects what is behind it.

use alloc::vec::Vec;

use super::bodies::Bodies;
use super::{step, Cell};
use crate::block;
use crate::math::*;
use crate::world::World;

const REACH: i32 = 6;
const FORCE: f32 = 7.5;
/// Creatures and players feel it up to this distance.
pub const FELT: f32 = 9.0;

fn tough(id: block::Id) -> f32 {
    match block::item(id) {
        block::AIR | block::TORCH | block::CABLE => 0.0,
        block::WATER | block::LAVA => 1.4,
        block::BEDROCK | block::OBSIDIAN => 1000.0,
        block::GLASS | block::RED_GLASS..=block::AMBER_GLASS | block::LEAVES | block::NEEDLES | block::CACTUS | block::SNOW => 0.15,
        block::CONCRETE => 3.2,
        block::STONE | block::LIMESTONE | block::FLOWSTONE | block::COBBLESTONE | block::BRICK | block::BASALT => 1.5,
        block::IRON_ORE | block::GOLD_ORE | block::DIAMOND_ORE | block::COAL_ORE => 1.9,
        block::WOOD_LOG | block::WOOD_PLANKS | block::WORKBENCH | block::HELM | block::WHEEL => 0.9,
        _ => 0.6,
    }
}

fn middle([x, y, z]: Cell) -> V3 {
    [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5]
}

/// Blow a hole around `at`. Returns the cells that are empty now, and other
/// charges the fire reached.
pub fn explode(world: &mut World, bodies: &mut Bodies, at: Cell) -> (Vec<Cell>, Vec<Cell>) {
    let [x, y, z] = at;
    world.set_block(x, y, z, block::AIR);
    let from = middle(at);
    let (mut gone, mut lit) = (alloc::vec![at], Vec::new());
    for dy in -REACH..=REACH {
        for dz in -REACH..=REACH {
            for dx in -REACH..=REACH {
                let cell = step(at, [dx, dy, dz]);
                let [x, y, z] = cell;
                let id = world.get_block(x, y, z);
                if matches!(id, block::AIR | block::WATER | block::LAVA) || cell == at {
                    continue;
                }
                let way = sub(middle(cell), from);
                let far = length(way);
                let mut left = FORCE * (1.0 - far / (REACH as f32 + 0.5)) - tough(id);
                // Half a block at a time through what stands between.
                let steps = (far * 2.0) as i32;
                let mut last = at;
                for i in 1..steps {
                    let on = crate::math::cell(add(from, scale(way, i as f32 / steps as f32)));
                    if on != last && on != cell {
                        last = on;
                        left -= tough(world.get_block(on[0], on[1], on[2])) * 0.7;
                    }
                }
                if left <= 0.0 {
                    continue;
                }
                if block::item(id) == block::CHARGE { lit.push(cell) } else { gone.push(cell) }
            }
        }
    }
    // The fire first, the number of clouds told to guests is limited.
    bodies.chips(block::TORCH, from, 70, 11.0);
    bodies.chips(block::COAL_ORE, from, 50, 6.0);
    let blocks: Vec<block::Id> = gone.iter().map(|&[x, y, z]| world.get_block(x, y, z)).collect();
    for &[x, y, z] in &gone[1..] {
        world.set_block(x, y, z, block::AIR);
    }
    for (&cell, id) in gone.iter().zip(blocks).skip(1) {
        let way = sub(middle(cell), from);
        let push = scale(normalize(way), 15.0 / (1.0 + length(way) * 0.5));
        match bodies.random.next() % 4 {
            0 if block::is_solid(id) && tough(id) > 0.3 => bodies.throw(id, middle(cell), add(push, [0.0, 5.0, 0.0])),
            1 => bodies.drop_item(id, middle(cell)),
            _ => bodies.chips(block::item(id), middle(cell), 2, 5.0),
        }
    }
    (gone, lit)
}
