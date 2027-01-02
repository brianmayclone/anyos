//! What lies between a place and the sky. Rain and snow stay away below any
//! roof, and the shaders tell it by the light of the sky, see `FS_TERRAIN`.

use alloc::vec::Vec;

use super::skylight::Sky;
use crate::block;
use crate::math::{floor, normalize};
use crate::world::World;

/// Below this much light nothing gets wet or white.
const DRY: f32 = 0.6;
/// Brighter things shine by themselves.
pub const GLOWS: f32 = 1.5;
/// Where the light of a vertex is.
const LIGHT: usize = 5;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Shelter {
    Open,
    Glass,
    Roof,
}

impl Shelter {
    /// Share of the light of the sky, seen from so far away that nobody can
    /// tell how deep a room is.
    pub fn light(self) -> f32 {
        match self {
            Self::Open => 1.0,
            Self::Glass => DRY,
            Self::Roof => 0.5,
        }
    }
}

/// Whether a triangle is the slope of the land itself. Its middle may lie deep
/// inside of its column, or in a cave below a thin crust.
fn slopes(side: &[f32]) -> bool {
    let bent = |v: &[f32]| v[7] > 0.0 && (v[6] != 0.0 || v[8] != 0.0);
    super::ground::marked(side[3], side[9]) && side.chunks_exact(super::FLOATS_PER_VERTEX).any(bent)
}

/// The first cell from here on that light gets into.
fn clear(world: &World, [x, y, z]: [i32; 3], end: i32) -> Option<i32> {
    let open = |y: &i32| {
        let id = world.get_block(x, *y, z);
        !block::is_solid(id) || block::is_transparent(id)
    };
    // The trunk of a tree is no roof, neither for the ground it stands on nor
    // for its own bark further down.
    let ground = world.natural(x, z);
    let trunk = (ground + 1..).take_while(|&y| world.get_block(x, y, z) == block::WOOD_LOG).count() as i32;
    let inside = ground > 0 && trunk > 0 && (ground..=ground + trunk).contains(&y);
    let y = if inside { ground + 1 + trunk } else { y };
    (y..end.max(y + 1)).find(open)
}

/// Darken what was drawn as if all of it stood outside.
pub fn cover(world: &World, roofs: &Roofs, sky: Option<&Sky>, vertices: &mut [f32]) {
    const N: usize = super::FLOATS_PER_VERTEX;
    // Both triangles of a face share two corners, their light is reckoned once.
    let mut known = [([f32::NAN; 6], 0.0); 4];
    let mut next = 0;
    for side in vertices.chunks_exact_mut(3 * N) {
        // The length of a normal may tell something else, see mesh/ground.rs.
        let n = normalize([side[6], side[7], side[8]]);
        // The middle of a triangle tells in front of which cell it is.
        let [x, y, z] = [0, 1, 2].map(|k| floor((side[k] + side[N + k] + side[2 * N + k]) / 3.0 + n[k] * 0.05));
        // Sloping land ends inside of its blocks, a steep wall far below its top.
        let top = floor(side[1].max(side[N + 1]).max(side[2 * N + 1]));
        let y = if slopes(side) { world.natural(x, z) + 1 } else { y };
        let y = clear(world, [x, y, z], (y + 4).max(top + 2)).unwrap_or(y);
        let most = if roofs.over(x, y, z) == Shelter::Open { f32::MAX } else { DRY };
        for v in side.chunks_exact_mut(N).filter(|v| v[LIGHT] < GLOWS) {
            // Faces that share a corner of the land share its light, too.
            let n = normalize([v[6], v[7], v[8]]);
            let key = [v[0], v[1], v[2], n[0], n[1], n[2]];
            let share = match known.iter().find(|k| k.0 == key) {
                Some(k) => k.1,
                None => {
                    let share = sky.map_or(1.0, |s| s.at([v[0], v[1], v[2]], n));
                    known[next] = (key, share);
                    next = (next + 1) % known.len();
                    share
                }
            };
            v[LIGHT] = (v[LIGHT] * share).min(most);
        }
    }
}

/// The highest roof and the highest pane of each column of a chunk, with a
/// margin of one.
pub struct Roofs {
    tops: Vec<[i32; 2]>,
    corner: [i32; 2],
}

impl Roofs {
    pub fn new(world: &World, cx: i32, cz: i32) -> Self {
        let corner = [cx * 16 - 1, cz * 16 - 1];
        let solid = |id| block::is_solid(id) && !block::is_furniture(id) && !block::is_leaves(id) && !block::is_glass(id);
        let tops = (0..18 * 18)
            .map(|i| {
                let (x, z) = (corner[0] + i % 18, corner[1] + i / 18);
                let top = world.top(x, z);
                let roof = (0..=top).rev().find(|&y| solid(world.get_block(x, y, z))).unwrap_or(0);
                let pane = (roof + 1..=top).rev().find(|&y| block::is_glass(world.get_block(x, y, z))).unwrap_or(0);
                [roof, pane]
            })
            .collect();
        Self { tops, corner }
    }

    pub fn over(&self, x: i32, y: i32, z: i32) -> Shelter {
        match self.tops.get(((z - self.corner[1]) * 18 + x - self.corner[0]) as usize) {
            Some(&[roof, _]) if y < roof => Shelter::Roof,
            Some(&[_, pane]) if y < pane => Shelter::Glass,
            _ => Shelter::Open,
        }
    }
}

/// What the normal of a pane is longer where no rain gets to it. Whole numbers
/// are its colour, see `emit_quad`, the shader with the drops reads the rest.
const SPARED: f32 = 0.2;

/// Rain reaches a pane that has open sky on one of its sides, two blocks out
/// at the most, because eaves do not stop it.
pub fn dry(world: &World, glass: &mut [f32]) {
    let solid = |id| block::is_solid(id) && !block::is_furniture(id) && !block::is_leaves(id);
    let open = |x: f32, y: f32, z: f32| {
        let (x, y, z) = (crate::math::floor(x), crate::math::floor(y), crate::math::floor(z));
        !(y..=world.top(x, z)).any(|y| solid(world.get_block(x, y, z)))
    };
    for pane in glass.chunks_exact_mut(6 * super::FLOATS_PER_VERTEX) {
        let normal = [pane[6], pane[7], pane[8]];
        let [x, y, z] = [0, 1, 2].map(|k| pane.chunks_exact(super::FLOATS_PER_VERTEX).map(|v| v[k]).sum::<f32>() / 6.0);
        let long = crate::math::length(normal);
        let [a, b, c] = normal.map(|n| n / long);
        let wet = if b.abs() > 0.5 {
            // The lower side shows what stands on the upper one.
            open(x, if b > 0.0 { y + 0.5 } else { y + 1.5 }, z)
        } else {
            // Rain blows in until there is a wall, but other panes show theirs.
            let wall = |x: f32, z: f32| {
                let id = world.get_block(crate::math::floor(x), crate::math::floor(y), crate::math::floor(z));
                solid(id) && !block::is_glass(id)
            };
            [1.0, -1.0].into_iter().any(|way| {
                let out = [0.5, 1.5, 2.5].map(|far| (x + a * far * way, z + c * far * way));
                out.into_iter().take_while(|&(x, z)| !wall(x, z)).any(|(x, z)| open(x, y, z))
            })
        };
        if !wet {
            pane.chunks_exact_mut(super::FLOATS_PER_VERTEX).for_each(|v| (6..9).for_each(|k| v[k] *= 1.0 + SPARED / long));
        }
    }
}

#[test]
fn only_panes_below_the_sky_get_wet() {
    let mut world = World::new(7);
    world.ensure_chunks_around(0, 0, 1);
    let y = 110;
    for x in 2..14 {
        for z in 2..14 {
            (y..=world.top(x, z).max(y + 8)).for_each(|y| world.set_block(x, y, z, block::AIR));
            world.set_block(x, y + 4, z, block::STONE);
        }
    }
    // The side of a pane that looks along z, and the top of one.
    let long = |world: &World, [x, y, z]: [i32; 3], flat: bool| {
        let normal = if flat { [0.0, 1.0, 0.0] } else { [0.0, 0.0, 2.0] };
        let point = if flat { [x as f32 + 0.5, y as f32 + 1.0, z as f32 + 0.5] } else { [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 1.0] };
        let mut pane = Vec::new();
        for _ in 0..6 {
            pane.extend([point[0], point[1], point[2], 0.0, 0.0, 0.5, normal[0], normal[1], normal[2], 0.5]);
        }
        dry(world, &mut pane);
        crate::math::length([pane[6], pane[7], pane[8]])
    };
    assert_eq!(super::FLOATS_PER_VERTEX, 10);
    // In the middle of the hall, below its eaves, on its roof and inside.
    assert!((long(&world, [8, y + 1, 8], false) - 2.0 - SPARED).abs() < 0.01);
    assert!((long(&world, [8, y + 1, 3], false) - 2.0).abs() < 0.01);
    // A wall in front of it keeps the rain away.
    (y..y + 4).for_each(|y| world.set_block(8, y, 2, block::STONE));
    assert!((long(&world, [8, y + 1, 3], false) - 2.0 - SPARED).abs() < 0.01);
    world.set_block(5, y + 4, 5, block::GLASS);
    assert!((long(&world, [5, y + 4, 5], true) - 1.0).abs() < 0.01);
    assert!((long(&world, [5, y, 5], true) - 1.0 - SPARED).abs() < 0.01);
}
