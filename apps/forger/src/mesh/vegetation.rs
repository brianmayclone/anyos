//! Static details are generated only on a dirty chunk. The voxel data still
//! drives mining, collision, saves and the coarser reflected silhouettes.
use super::{block, push_vertex, textures, visible_face_cell, MaskCell, Vec, World, FACE_NORMALS};

pub(super) const RING: [[f32; 2]; 8] = [
    [1.0, 0.0],
    [0.707, 0.707],
    [0.0, 1.0],
    [-0.707, 0.707],
    [-1.0, 0.0],
    [-0.707, -0.707],
    [0.0, -1.0],
    [0.707, -0.707],
];

pub(super) fn hash(x: i32, y: i32, z: i32) -> u32 {
    let a = (x as u32).wrapping_mul(0x9e3779b9)
        ^ (z as u32).wrapping_mul(0x21f0aaad)
        ^ (y as u32).wrapping_mul(0x735a2d97);
    let b = (a ^ (a >> 16)).wrapping_mul(0x846ca68b);
    b ^ (b >> 16)
}

pub(super) fn unit(seed: u32, shift: u32) -> f32 {
    ((seed >> shift) & 255) as f32 / 255.0
}

pub(super) struct Plants<'a> {
    ground: &'a super::ground::Ground,
    /// Highest block that keeps the rain off, per column with a margin of one.
    roofs: Vec<i32>,
    corner: [i32; 2],
    /// Without what is too small to be seen from afar.
    far: bool,
    pub trees: Vec<f32>,
    pub detail: Vec<f32>,
}

impl<'a> Plants<'a> {
    pub fn new(world: &World, cx: i32, cz: i32, ground: &'a super::ground::Ground, far: bool) -> Self {
        let corner = [cx * 16 - 1, cz * 16 - 1];
        let shuts = |id| block::is_solid(id) && !block::is_furniture(id) && !block::is_leaves(id) && !block::is_glass(id);
        let roofs = (0..18 * 18)
            .map(|i| {
                let (x, z) = (corner[0] + i % 18, corner[1] + i / 18);
                (0..=world.top(x, z)).rev().find(|&y| shuts(world.get_block(x, y, z))).unwrap_or(0)
            })
            .collect();
        Self { ground, roofs, corner, far, trees: Vec::new(), detail: Vec::new() }
    }

    pub fn scan(&mut self, world: &World, x: i32, y: i32, z: i32, face: usize) -> Option<MaskCell> {
        let mut cell = visible_face_cell(world, x, y, z, face)?;
        let [nx, ny, nz] = FACE_NORMALS[face].map(|n| n as i32);
        let column = (z + nz - self.corner[1]) * 18 + x + nx - self.corner[0];
        cell.roofed = self.roofs.get(column as usize).is_some_and(|&top| y + ny < top);
        match cell.block_id {
            id if block::is_shaped(id) && id != block::TORCH => {
                // Nobody looks into a room from so far away.
                if face == 0 && !(self.far && cell.roofed) {
                    super::devices::device(&mut self.trees, world, [x, y, z], id);
                }
                return None;
            }
            block::LEAVES | block::NEEDLES => {
                crown(&mut self.trees, world, [x, y, z], cell);
                return None;
            }
            block::WOOD_LOG => {
                if let Some((base, top)) = tree_column(world, x, y, z) {
                    if face == 2 && y == base {
                        let ground = world.get_block(x, base - 1, z);
                        trunk(&mut self.trees, x, base, z, top, (!self.ground.slopes([x, base - 1, z])).then_some(ground), self.far);
                    }
                    return None;
                }
            }
            block::CACTUS => {
                if let Some((base, tall)) = super::cactus::column(world, super::cactus::top(world, [x, y, z])) {
                    if face == 0 && y + 1 == base + tall {
                        super::cactus::cactus(&mut self.trees, world, [x, base, z], tall);
                    }
                    return None;
                }
            }
            block::GRASS if face == 0 && !self.far && world.get_block(x, y + 1, z) == block::AIR => {
                let seed = hash(x, y, z);
                if seed % 100 < 52 {
                    meadow(&mut self.detail, self.ground, [x, y, z], seed);
                }
            }
            _ => {}
        }
        Some(cell)
    }
}

// Adjacent faces must choose identical positions. At a convex corner pull
// the surface toward occupied cells. The sum also gives a smooth normal.
// Land is only shown with its neighbours there. Pin contact with other solids to the original grid.
fn corner(world: &World, [x, y, z]: [i32; 3], face: [f32; 3]) -> ([f32; 3], [f32; 3]) {
    let p = [x as f32, y as f32, z as f32];
    let mut inward = [0.0; 3];
    let mut count = 0;
    for i in 0..8 {
        let [dx, dy, dz] = [i & 1, (i >> 1) & 1, (i >> 2) & 1];
        match world.get_block(x + dx - 1, y + dy - 1, z + dz - 1) {
            block::AIR => {}
            block::LEAVES | block::NEEDLES => {
                for (j, d) in [dx, dy, dz].into_iter().enumerate() {
                    inward[j] += d as f32 * 2.0 - 1.0;
                }
                count += 1;
            }
            _ => return (p, face),
        }
    }
    let h = hash(x, y, z);
    let strength = match count {
        1 => 0.30,
        2 => 0.11,
        3 => 0.045,
        _ => 0.0,
    };
    let point =
        [0, 1, 2].map(|j| p[j] + inward[j] * strength + (unit(h, j as u32 * 8) - 0.5) * 0.32);
    let normal = [0, 1, 2].map(|j| face[j] * 0.55 - inward[j] * 0.45);
    (point, normal)
}

// Negative U selects explicit UVs in the block shader. One tile per curved
// patch avoids sliding and stretching when a normal crosses the main axis.
fn crown(out: &mut Vec<f32>, world: &World, block_pos: [i32; 3], cell: MaskCell) {
    let n = FACE_NORMALS[cell.face];
    let (u0, v0, u1, v1) = textures::block_uv(cell.tex_id);
    let (u, v) = if n[1] != 0.0 {
        ([1.0, 0.0, 0.0], [0.0, 0.0, -n[1]])
    } else {
        ([n[2], 0.0, -n[0]], [0.0, 1.0, 0.0])
    };
    let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)].map(|(a, b)| {
        let lattice =
            [0, 1, 2].map(|i| block_pos[i] + ((1.0 + n[i] + a * u[i] + b * v[i]) * 0.5) as i32);
        let (p, normal) = corner(world, lattice, n);
        let color = 0.86 + unit(hash(lattice[0], lattice[1], lattice[2]), 9) * 0.26;
        (p, normal, color)
    });
    let uv = [(-u0, v1), (-u1, v1), (-u1, v0), (-u0, v0)];
    for i in [0, 1, 2, 0, 2, 3] {
        let (p, normal, light) = corners[i];
        push_vertex(
            out,
            p,
            uv[i],
            light,
            normal,
            block::translucency(cell.block_id),
        );
    }
}

// Only replace free-standing columns rooted in grass with a leafy crown.
// Built structures, harvested trees and horizontal logs retain their faces.
fn tree_column(world: &World, x: i32, y: i32, z: i32) -> Option<(i32, i32)> {
    let mut base = y;
    while y - base < 10 && world.get_block(x, base - 1, z) == block::WOOD_LOG {
        base -= 1;
    }
    if !matches!(world.get_block(x, base - 1, z), block::GRASS | block::SNOW) {
        return None;
    }
    let mut top = base;
    while top - base < 10 && world.get_block(x, top, z) == block::WOOD_LOG {
        for (dx, dz) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
            if !matches!(
                world.get_block(x + dx, top, z + dz),
                block::AIR | block::LEAVES | block::NEEDLES
            ) {
                return None;
            }
        }
        top += 1;
    }
    if top == base || world.get_block(x, top, z) == block::AIR || !block::is_leaves(world.get_block(x, top, z)) {
        return None;
    }
    Some((base, top))
}

pub(super) fn limb(out: &mut Vec<f32>, start: [f32; 3], end: [f32; 3], r0: f32, r1: f32) {
    limb_of(out, start, end, r0, r1, 8)
}

/// A limb with four or eight sides.
fn limb_of(out: &mut Vec<f32>, start: [f32; 3], end: [f32; 3], r0: f32, r1: f32, sides: usize) {
    let (u0, v0, u1, v1) = textures::block_uv(block::WOOD_LOG);
    let wraps = if r0 > 0.28 { 4 } else { 8 };
    let step = 8 / sides;
    for i in 0..sides {
        for (next, upper) in [
            (0, false),
            (0, true),
            (1, true),
            (0, false),
            (1, true),
            (1, false),
        ] {
            let [x, z] = RING[(i + next) * step % 8];
            let (origin, r, v) = if upper {
                (end, r1, v0)
            } else {
                (start, r0, v1)
            };
            let p = [origin[0] + x * r, origin[1], origin[2] + z * r];
            let u = u0 + (u1 - u0) * ((i % wraps + next) as f32 / wraps as f32);
            push_vertex(out, p, (-u, v), 0.98, [x, 0.0, z], 0.0);
        }
    }
}

fn trunk(out: &mut Vec<f32>, x: i32, base: i32, z: i32, top: i32, ground: Option<block::Id>, far: bool) {
    let seed = hash(x, base, z);
    let cx = x as f32 + 0.5;
    let cz = z as f32 + 0.5;
    let height = (top - base) as f32;
    let stem = |y: i32| {
        let scale = (y - base) as f32 / height;
        let center = [
            cx + (unit(seed, 0) - 0.5) * 0.33 * scale,
            y as f32,
            cz + (unit(seed, 8) - 0.5) * 0.33 * scale,
        ];
        // A young tree is slim.
        let age = (0.3 + 0.14 * height).min(1.0);
        let radius = age * if y == base { 0.49 } else { 0.39 - 0.18 * scale };
        (center, radius)
    };
    if far {
        // One piece down into the slope, its branches hide in the crown.
        let ((a, r0), (b, r1)) = (stem(base), stem(top));
        return limb_of(out, [a[0], a[1] - 2.0, a[2]], b, r0, r1, 4);
    }
    for y in base..top {
        let (a, r0) = stem(y);
        let (b, r1) = stem(y + 1);
        limb(out, a, b, r0, r1);
    }
    for i in 0..if height < 4.0 { 0 } else { 3 } {
        let [dx, dz] = RING[((seed as usize & 7) + i * 3) % 8];
        let (a, _) = stem(top - 3);
        let b = [cx + dx * 1.35, top as f32 - 1.28, cz + dz * 1.35];
        limb(out, a, b, 0.19, 0.075);
    }
    let Some(ground) = ground else {
        // Roots reach down the slope.
        let (foot, wide) = stem(base);
        limb(out, [foot[0], foot[1] - 2.0, foot[2]], foot, wide * 1.25, wide);
        return;
    };
    floor(out, [x, base, z], ground);
}

/// Close the ground that the square block of a stem had hidden.
pub(super) fn floor(out: &mut Vec<f32>, [x, y, z]: [i32; 3], ground: block::Id) {
    let (u0, v0, u1, v1) = textures::block_uv(ground);
    for (a, b) in [(0, 0), (1, 1), (1, 0), (0, 0), (0, 1), (1, 1)] {
        let p = [(x + a) as f32, y as f32, (z + b) as f32];
        let uv = (if a == 0 { u0 } else { u1 }, if b == 0 { v0 } else { v1 });
        push_vertex(out, p, uv, 0.86, [0.0, 1.0, 0.0], 0.0);
    }
}

fn meadow(out: &mut Vec<f32>, ground: &super::ground::Ground, [x, y, z]: [i32; 3], seed: u32) {
    let cx = x as f32 + 0.24 + unit(seed, 0) * 0.52;
    let cz = z as f32 + 0.24 + unit(seed, 8) * 0.52;
    let base = ground.height(cx, y, cz);
    let tall = seed % 7 == 0;
    let height = (0.13 + unit(seed, 16) * 0.16) * if tall { 1.65 } else { 1.0 };
    let tile = if tall { block::LEAVES } else { block::GRASS };
    let (u0, v0, u1, v1) = textures::block_uv(tile);
    for i in 0..6 {
        let [dx, dz] = RING[(i * 3 + (seed as usize & 7)) % 8];
        let width = if tall { 0.069 } else { 0.034 };
        let reach = 0.10 + unit(seed, i as u32 * 4) * 0.15;
        let h = height * (0.6 + unit(seed, 24 - i as u32 * 3) * 0.5);
        let root = [cx + dx * 0.07, base, cz + dz * 0.07];
        let tip = [cx + dx * reach, base + h, cz + dz * reach];
        let normal = [-dx * 0.32, 1.0, -dz * 0.32];
        // Spread the fan in all directions with the bright tips facing up.
        for (s, u) in [(1.0, -u0), (-1.0, -u1)] {
            let p = [root[0] + dz * s * width, base, root[2] - dx * s * width];
            push_vertex(out, p, (u, v1), 0.44, normal, 0.35);
        }
        push_vertex(out, tip, (-(u0 + u1) * 0.5, v0), 1.25, normal, 0.35);
    }
}
