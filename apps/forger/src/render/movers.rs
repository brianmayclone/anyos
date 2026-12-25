//! Turns everything that moves into triangles of the terrain format, new
//! for every picture.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use crate::block;
use crate::session::Shown;
use crate::life::Creature;
use crate::math::*;
use crate::mesh::{self, FLOATS_PER_VERTEX};
use crate::physics::bodies::{Bodies, Body, Kind};
use crate::physics::train::Seen;
use crate::textures::{self, Face};
use crate::world::World;

/// The six sides: outward normal, direction of U, direction of V upwards.
const SIDES: [(V3, V3, V3, Face); 6] = [
    ([0.0, 1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, -1.0], Face::Top),
    ([0.0, -1.0, 0.0], [1.0, 0.0, 0.0], [0.0, 0.0, 1.0], Face::Bottom),
    ([1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0], Face::East),
    ([-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0], Face::West),
    ([0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], Face::South),
    ([0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0], Face::North),
];

#[derive(Default)]
pub struct Movers {
    pub vertices: Vec<f32>,
    /// Where the picture is taken from.
    pub eye: V3,
    /// Meshes of falling trees in their old place, by number of the body.
    trees: BTreeMap<u32, Vec<f32>>,
}

/// A tile of the atlas, or a part of it, in the order u0, v0, u1, v1.
fn tile(id: u8, part: f32) -> [f32; 4] {
    let (u0, v0, u1, v1) = textures::block_uv(id);
    [u0, v0, u0 + (u1 - u0) * part, v0 + (v1 - v0) * part]
}

impl Movers {
    pub fn vertex(&mut self, p: V3, uv: [f32; 2], light: f32, n: V3, through: f32) {
        self.vertices.extend_from_slice(&[p[0], p[1], p[2], uv[0], uv[1], light, n[0], n[1], n[2], through]);
    }

    /// A box around `middle`. `sides` has a bit per side to draw.
    pub fn cuboid(&mut self, middle: V3, turn: &Turn, half: V3, id: u8, part: f32, sides: u8) {
        let light = if id == block::TORCH || id == textures::FLAME || id == textures::GLOW { 5.0 } else { 0.95 };
        for (i, (n, u, v, face)) in SIDES.into_iter().enumerate() {
            if sides >> i & 1 == 0 {
                continue;
            }
            let [u0, v0, u1, v1] = tile(textures::face_block_id(id, face), part);
            let normal = turn.apply(n);
            let corner = |a: f32, b: f32| {
                let local = [0, 1, 2].map(|k| (n[k] + u[k] * a + v[k] * b) * half[k]);
                add(middle, turn.apply(local))
            };
            // A negative U marks finished texture coordinates.
            let low = [(-1.0, -1.0, -u0, v1), (1.0, -1.0, -u1, v1), (1.0, 1.0, -u1, v0), (-1.0, 1.0, -u0, v0)];
            for k in [0, 1, 2, 0, 2, 3] {
                let (a, b, tu, tv) = low[k];
                self.vertex(corner(a, b), [tu, tv], light, normal, 0.0);
            }
        }
    }

    pub fn build(&mut self, world: &World, bodies: &Bodies, creatures: &[Creature], people: &[Shown], cars: &[Seen], now: u32) {
        self.vertices.clear();
        for c in creatures {
            self.creature(c);
        }
        for p in people {
            self.person(p);
        }
        for car in cars {
            self.vehicle(car);
        }
        self.trees.retain(|id, _| bodies.bodies.iter().any(|b| b.id == *id));
        for body in &bodies.bodies {
            if body.tips.is_some() && !self.trees.contains_key(&body.id) {
                self.trees.insert(body.id, tree(world.seed, body));
            }
            match self.trees.get(&body.id).filter(|mesh| !mesh.is_empty()) {
                Some(mesh) => {
                    self.vertices.reserve(mesh.len());
                    for v in mesh.chunks_exact(FLOATS_PER_VERTEX) {
                        let p = body.point([v[0], v[1], v[2]]);
                        let n = body.turn.apply([v[6], v[7], v[8]]);
                        // Without the wind of a standing tree.
                        self.vertices.extend_from_slice(&[p[0], p[1], p[2], v[3], v[4], v[5], n[0], n[1], n[2], v[9].min(0.09)]);
                    }
                }
                None => self.blocks(body),
            }
        }
        for c in &bodies.cubes {
            let (pos, part) = match c.kind {
                Kind::Loose => (c.pos, 1.0),
                Kind::Chip => (c.pos, 0.25),
                // Things float a little to be seen.
                Kind::Item => {
                    let wave = libgl_client::sin((now % 6284) as f32 * 0.003 + c.pos[0]);
                    (add(c.pos, [0.0, 0.07 + wave * 0.04, 0.0]), 1.0)
                }
            };
            // Chips shrink away at the end.
            let left = if c.kind == Kind::Chip { (0.9 + c.half * 9.0 - c.age).min(0.3) / 0.3 } else { 1.0 };
            self.cuboid(pos, &c.turn, [c.half * left.max(0.0); 3], c.id, part, 0x3F);
        }
    }

    fn blocks(&mut self, body: &Body) {
        let own: alloc::collections::BTreeSet<_> = body.parts.iter().filter(|(_, id)| !block::is_transparent(*id)).map(|(c, _)| *c).collect();
        for &(c, id) in &body.parts {
            let mut sides = 0;
            for (i, (n, ..)) in SIDES.iter().enumerate() {
                let next = [c[0] + n[0] as i32, c[1] + n[1] as i32, c[2] + n[2] as i32];
                sides |= (!own.contains(&next) as u8) << i;
            }
            let (half, low) = match id {
                block::TORCH => ([0.11, 0.41, 0.11], 0.09),
                id if block::is_slim(id) => ([0.42, 0.07, 0.42], 0.43),
                _ => ([0.5; 3], 0.0),
            };
            let sides = if low > 0.0 { 0x3F } else { sides };
            self.cuboid(sub(body.place(c), [0.0, low, 0.0]), &body.turn, half, id, 1.0, sides);
        }
    }
}

/// The round shape a tree had while it stood. Empty if it had none.
fn tree(seed: u32, body: &Body) -> Vec<f32> {
    let mut alone = World::new(seed);
    let base = body.pivot[1] as i32;
    for &([x, y, z], id) in &body.parts {
        alone.bare_chunk(x, z);
        alone.set_block(x, y, z, id);
        if y == base && id == block::WOOD_LOG {
            // The shape of a trunk begins on grass.
            alone.set_block(x, y - 1, z, block::GRASS);
        }
    }
    let mut out = Vec::new();
    let keys: Vec<_> = alone.chunks.keys().copied().collect();
    for (cx, cz) in keys {
        let mesh = mesh::build_chunk_mesh(&alone, cx, cz);
        for triangle in mesh.vertices.chunks_exact(3 * FLOATS_PER_VERTEX) {
            let height = |i: usize| triangle[i * FLOATS_PER_VERTEX + 1];
            let ground = (0..3).all(|i| height(i) <= base as f32 + 0.35) && triangle[7] > 0.5
                || (0..3).all(|i| height(i) <= base as f32 + 0.001);
            if !ground {
                out.extend_from_slice(triangle);
            }
        }
    }
    let fixed = out.chunks_exact(FLOATS_PER_VERTEX).all(|v| v[3] < 0.0);
    if fixed { out } else { Vec::new() }
}
