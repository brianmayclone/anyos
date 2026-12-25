//! The land beyond the chunks: a coarse surface up to the horizon. It only
//! follows from the seed, so nothing of it has to be loaded or kept.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use super::gpu_shaders::{FS_FAR, FS_GROVE, VS_FAR, VS_GROVE};
use crate::block;
use crate::land::{self, Growth, Map};
use crate::math::{cross, floor, normalize, sub};
use crate::weather::Weather;
use crate::world::World;
use libgl_client as gl;

/// Blocks between two points and the side of a tile.
const STEP: i32 = 8;
const TILE: i32 = 128;
const N: i32 = TILE / STEP;
/// Tiles around the player in every direction.
const AROUND: i32 = 5;
/// The land has vanished in the haze here.
pub const HORIZON: f32 = 620.0;
/// Trees stand up to here, further away woods are raised ground.
const TREES: i32 = 3;
const TREES_END: f32 = 380.0;
/// Position, normal, tint with kind, and the ground below. The last begins
/// with -1 for buildings, followed by the way to their middle.
const FLOATS: usize = 13;
/// Position, way from the trunk, stuff and share of the height.
const TREE_FLOATS: usize = 7;

type Mesh = (u32, i32);

pub struct Far {
    program: u32,
    grove: u32,
    /// Buffers with their number of vertices.
    tiles: BTreeMap<(i32, i32), Mesh>,
    trees: BTreeMap<(i32, i32), Mesh>,
    map: Map,
    /// World the tiles belong to.
    of: (u32, u8),
}

/// Light and air of the scene, as for the blocks.
pub struct Scene<'a> {
    pub mvp: &'a [f32; 16],
    pub eye: [f32; 3],
    pub ahead: [f32; 3],
    pub sun: [f32; 3],
    /// Sunlight, light of the sky, light from below, colour of the haze, glow.
    pub light: [[f32; 3]; 5],
    pub fog: [f32; 2],
    pub hole: f32,
    pub clouds: u32,
}

impl Far {
    pub fn new() -> Self {
        Self {
            program: super::compile_program(VS_FAR, FS_FAR),
            grove: super::compile_program(VS_GROVE, FS_GROVE),
            tiles: BTreeMap::new(),
            trees: BTreeMap::new(),
            map: Map::new(0.into()),
            of: (0, 0),
        }
    }

    /// Whether there is land up to the horizon in all directions.
    pub fn ready(&self) -> bool {
        self.program != 0 && self.tiles.len() >= ((2 * AROUND + 1) * (2 * AROUND + 1)) as usize
    }

    /// One new tile per picture, the nearest first, then the trees.
    pub fn follow(&mut self, world: &World, x: f32, z: f32) {
        if self.program == 0 {
            return;
        }
        if self.of != (world.seed, world.land) {
            self.of = (world.seed, world.land);
            self.map = Map::new(world.lines.of);
            forget(&mut self.tiles, |_| false);
            forget(&mut self.trees, |_| false);
        }
        let (cx, cz) = (floor(x).div_euclid(TILE), floor(z).div_euclid(TILE));
        let far = |&(tx, tz): &(i32, i32)| (tx - cx).abs().max((tz - cz).abs());
        let missing = |around: i32, there: &BTreeMap<(i32, i32), Mesh>| {
            let all = (-around..=around).flat_map(|dz| (-around..=around).map(move |dx| (cx + dx, cz + dz)));
            all.filter(|key| !there.contains_key(key)).min_by_key(far)
        };
        for (map, around) in [(&mut self.tiles, AROUND), (&mut self.trees, TREES)] {
            if map.len() > ((2 * around + 3) * (2 * around + 3)) as usize {
                forget(map, |key| far(key) <= around);
            }
        }
        if let Some(key) = missing(AROUND, &self.tiles) {
            let vertices = tile(&self.map, world, key.0 * TILE, key.1 * TILE);
            self.tiles.insert(key, upload(&vertices, FLOATS));
        } else if let Some(key) = missing(TREES, &self.trees).filter(|_| self.has_trees()) {
            let vertices = trees(&self.map, key.0 * TILE, key.1 * TILE);
            self.trees.insert(key, upload(&vertices, TREE_FLOATS));
        }
    }

    /// The first land only has the raised ground.
    fn has_trees(&self) -> bool {
        self.of.1 > 0 && self.grove != 0
    }

    pub fn draw(&self, weather: &Weather, scene: &Scene) {
        let around = ((2 * TREES + 1) * (2 * TREES + 1)) as usize;
        let trees = if self.has_trees() && self.trees.len() >= around { TREES_END } else { 0.0 };
        self.pass(self.program, &self.tiles, FLOATS, &[("aPosition", 3), ("aNormal", 3), ("aTint", 4), ("aGround", 3)], trees, weather, scene);
        if trees > 0.0 {
            self.pass(self.grove, &self.trees, TREE_FLOATS, &[("aPosition", 3), ("aRoot", 4)], trees, weather, scene);
        }
    }

    fn pass(&self, program: u32, tiles: &BTreeMap<(i32, i32), Mesh>, floats: usize, layout: &[(&str, i32)], trees: f32, weather: &Weather, scene: &Scene) {
        gl::use_program(program);
        let at = |name| gl::get_uniform_location(program, name);
        gl::uniform_matrix4fv(at("uMVP"), false, scene.mvp);
        let three = |name, v: [f32; 3]| gl::uniform3f(at(name), v[0], v[1], v[2]);
        three("uEye", scene.eye);
        three("uSunDir", scene.sun);
        for (name, v) in ["uSunLight", "uSkyLight", "uBounce", "uFogColor", "uGlow"].into_iter().zip(scene.light) {
            three(name, v);
        }
        gl::uniform2f(at("uReach"), scene.hole, trees);
        gl::uniform2f(at("uFog"), scene.fog[0], scene.fog[1]);
        for (name, t) in ["uMeadow", "uFoliage"].into_iter().zip(weather.tones()) {
            gl::uniform4f(at(name), t[0], t[1], t[2], t[3]);
        }
        gl::uniform2f(at("uGround"), weather.snow, weather.wet);
        gl::active_texture(gl::GL_TEXTURE0);
        gl::bind_texture(gl::GL_TEXTURE_2D, scene.clouds);
        gl::uniform1i(at("uVariation"), 0);
        let mut from = 0;
        let mut slots = Vec::new();
        for &(name, n) in layout {
            slots.push((gl::get_attrib_location(program, name) as u32, n, from));
            from += n * 4;
        }
        slots.iter().for_each(|s| gl::enable_vertex_attrib_array(s.0));
        for (&(tx, tz), &(vbo, count)) in tiles {
            let half = TILE as f32 * 0.5;
            let way = [(tx * TILE) as f32 + half - scene.eye[0], (tz * TILE) as f32 + half - scene.eye[2]];
            // Behind the viewer, or below the blocks altogether.
            let level = crate::math::length([scene.ahead[0], 0.0, scene.ahead[2]]);
            let front = way[0] * scene.ahead[0] + way[1] * scene.ahead[2];
            let far = crate::math::length([way[0], 0.0, way[1]]);
            let beyond = floats == TREE_FLOATS && far - half * 1.42 > trees;
            if count == 0 || beyond || level > 0.5 && front < -half * 1.5 || far + half * 1.42 < scene.hole - 12.0 {
                continue;
            }
            gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo);
            for &(slot, n, from) in &slots {
                gl::vertex_attrib_pointer(slot, n, gl::GL_FLOAT, false, (floats * 4) as i32, from as usize);
            }
            gl::draw_arrays(gl::GL_TRIANGLES, 0, count);
        }
        slots.iter().for_each(|s| gl::disable_vertex_attrib_array(s.0));
    }
}

fn forget(meshes: &mut BTreeMap<(i32, i32), Mesh>, keep: impl Fn(&(i32, i32)) -> bool) {
    meshes.retain(|key, mesh| {
        keep(key) || {
            gl::delete_buffers(&[mesh.0]);
            false
        }
    });
}

fn upload(vertices: &[f32], floats: usize) -> Mesh {
    let mut vbo = [0u32; 1];
    if !vertices.is_empty() {
        gl::gen_buffers(1, &mut vbo);
        gl::bind_buffer(gl::GL_ARRAY_BUFFER, vbo[0]);
        gl::buffer_data_f32(gl::GL_ARRAY_BUFFER, vertices, gl::GL_STATIC_DRAW);
    }
    (vbo[0], (vertices.len() / floats) as i32)
}

fn tile(map: &Map, world: &World, x0: i32, z0: i32) -> Vec<f32> {
    // One point more on every side for the slopes.
    const W: i32 = N + 3;
    let look = |x, z| if world.land == 0 { land::first_outlook(world.seed, x, z) } else { map.outlook(x, z) };
    let points: Vec<_> = (0..W * W).map(|i| look(x0 + (i % W - 1) * STEP, z0 + (i / W - 1) * STEP)).collect();
    let at = |i: i32, j: i32| &points[((j + 1) * W + i + 1) as usize];
    let mut out = Vec::with_capacity((N * N * 6) as usize * FLOATS);
    for j in 0..N {
        for i in 0..N {
            for (a, b) in [(0, 0), (0, 1), (1, 1), (0, 0), (1, 1), (1, 0)] {
                let (i, j) = (i + a, j + b);
                let p = at(i, j);
                // Slopes of the ground, not of the trees on it.
                let level = |i, j| {
                    let p = at(i, j);
                    p.height - if p.kind == 0.5 { land::CROWNS } else { 0.0 }
                };
                let slope = [level(i - 1, j) - level(i + 1, j), 2.0 * STEP as f32, level(i, j - 1) - level(i, j + 1)];
                // A little lower than the blocks, which lie on top. Steep land
                // is hollow between two points, there it has to be more.
                let grade = (slope[0].abs() + slope[2].abs()) / slope[1];
                let below = if p.kind < 0.75 { 0.6 + (grade * 4.0).min(24.0) } else { 0.6 };
                out.extend([(x0 + i * STEP) as f32, p.height - below, (z0 + j * STEP) as f32]);
                out.extend(normalize(slope));
                out.extend(p.tint);
                out.push(p.kind);
                out.extend(p.ground);
            }
        }
    }
    if world.land > 0 {
        buildings(map, x0, z0, &mut out);
    }
    out
}

/// Villages, towers and temples whose middle is on the tile.
fn buildings(map: &Map, x0: i32, z0: i32, out: &mut Vec<f32>) {
    let mut seen: Vec<[i32; 3]> = Vec::new();
    // How much smaller than the real one a thing is drawn. Where both are to
    // be seen, the blocks cover it.
    const INSET: [f32; 2] = [0.45, 0.6];
    let mut shapes: Vec<_> = map.railways(x0, z0, TILE).into_iter().map(|s| (s, false)).collect();
    for (x, z) in [(0, 0), (TILE - 1, 0), (0, TILE - 1), (TILE - 1, TILE - 1)] {
        let Some(site) = map.near(x0 + x, z0 + z) else { continue };
        let [x, _, z] = site.pos;
        if seen.contains(&site.pos) || !(x0..x0 + TILE).contains(&x) || !(z0..z0 + TILE).contains(&z) {
            continue;
        }
        seen.push(site.pos);
        shapes.extend(land::shapes(&site).into_iter().map(|s| (s, true)));
    }
    {
        for (shape, house) in shapes {
            let tint = match shape.stuff {
                block::WOOD_PLANKS => [0.40, 0.25, 0.09],
                block::BRICK => [0.33, 0.09, 0.05],
                block::CLAY => [0.38, 0.22, 0.17],
                block::WOOD_LOG => [0.17, 0.09, 0.04],
                block::SANDSTONE => [0.55, 0.41, 0.21],
                _ => [0.18, 0.18, 0.19],
            };
            let corner = |k: usize, up: usize| {
                let half = [shape.below, shape.above][up];
                let (sx, sz) = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)][k % 4];
                let less = |v: f32| if house { (v - INSET[0]).max(v * 0.5) } else { v };
                let lower = if house && up == 1 { INSET[1] } else { 0.0 };
                [shape.middle[0] + sx * less(half[0]), shape.height[up] - lower, shape.middle[1] + sz * less(half[1])]
            };
            let mut face = |four: [[f32; 3]; 4]| {
                let n = normalize(cross(sub(four[2], four[0]), sub(four[1], four[3])));
                for p in [four[0], four[1], four[2], four[0], four[2], four[3]] {
                    out.extend(p);
                    out.extend(n);
                    out.extend(tint);
                    out.extend([0.0, -1.0, p[0] - shape.middle[0], p[2] - shape.middle[1]]);
                }
            };
            for k in 0..4 {
                face([corner(k, 1), corner(k + 1, 1), corner(k + 1, 0), corner(k, 0)]);
            }
            face([corner(3, 1), corner(2, 1), corner(1, 1), corner(0, 1)]);
        }
    }
}

/// Few triangles a tree, in the size of the ones made of blocks.
fn trees(map: &Map, x0: i32, z0: i32) -> Vec<f32> {
    let mut out = Vec::new();
    for tree in map.trees(x0, z0, TILE) {
        let [x, y, z] = tree.root.map(|v| v as f32);
        let tall = tree.tall as f32;
        let mut put = |stuff: f32, dx: f32, up: f32, dz: f32| out.extend([x + 0.5 + dx, y + up, z + 0.5 + dz, dx, dz, stuff, up / (tall + 3.0)]);
        const RING: [(f32, f32); 5] = [(1.0, 0.0), (0.309, 0.951), (-0.809, 0.588), (-0.809, -0.588), (0.309, -0.951)];
        // Rings of five corners, closed by the next one or by a point.
        let mut skirt = |stuff: f32, low: f32, wide: f32, high: f32, narrow: f32| {
            for k in 0..5 {
                let ((ax, az), (bx, bz)) = (RING[k], RING[(k + 1) % 5]);
                put(stuff, ax * wide, low, az * wide);
                put(stuff, ax * narrow, high, az * narrow);
                put(stuff, bx * wide, low, bz * wide);
                if narrow > 0.0 {
                    put(stuff, bx * wide, low, bz * wide);
                    put(stuff, ax * narrow, high, az * narrow);
                    put(stuff, bx * narrow, high, bz * narrow);
                }
            }
        };
        match tree.kind {
            Growth::Oak => {
                skirt(0.0, tall - 2.0, 2.3, tall + 1.0, 2.5);
                skirt(0.0, tall + 1.0, 2.5, tall + 2.4, 0.0);
                skirt(2.0, 0.0, 0.7, tall, 0.0);
            }
            Growth::Pine => {
                skirt(1.0, 2.0, 3.2, tall * 0.5 + 2.2, 0.0);
                skirt(1.0, tall * 0.5 + 0.6, 2.2, tall + 2.0, 0.0);
                skirt(2.0, 0.0, 0.7, tall, 0.0);
            }
            Growth::Cactus => skirt(3.0, 0.0, 0.6, tall, 0.5),
        }
    }
    out
}
