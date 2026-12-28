//! What holds, what falls and how it moves. The rules work on the world
//! alone, without window or renderer.

#[path = "physics/bodies.rs"]
pub mod bodies;
#[path = "physics/blast.rs"]
pub mod blast;
#[path = "physics/cave.rs"]
pub mod cave;
#[path = "physics/craft.rs"]
pub mod craft;
#[path = "physics/rig.rs"]
pub mod rig;
#[path = "physics/flow.rs"]
pub mod flow;
#[path = "physics/gale.rs"]
pub mod gale;
#[path = "physics/guard.rs"]
pub mod guard;
#[path = "physics/heap.rs"]
pub mod heap;
#[path = "physics/hull.rs"]
pub mod hull;
#[path = "physics/lava.rs"]
pub mod lava;
#[path = "physics/layer.rs"]
pub mod layer;
#[path = "physics/mooring.rs"]
pub mod mooring;
#[path = "physics/overhead.rs"]
pub mod overhead;
#[path = "physics/rail.rs"]
pub mod rail;
#[path = "physics/train.rs"]
pub mod train;
#[path = "physics/structure.rs"]
pub mod structure;

pub type Cell = [i32; 3];

/// The six neighbours of a cell. Below comes first, above second.
pub const SIDES: [Cell; 6] = [[0, -1, 0], [0, 1, 0], [1, 0, 0], [-1, 0, 0], [0, 0, 1], [0, 0, -1]];

/// The middle of a cell.
pub fn centre(c: Cell) -> crate::math::V3 {
    c.map(|v| v as f32 + 0.5)
}

pub fn step(a: Cell, b: Cell) -> Cell {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
