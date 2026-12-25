//! Shapes of furniture, ladders, generators and the masts of a line.

use super::devices::beam;
use super::{push_vertex, textures, Vec, World};
use crate::block::{self, *};
use crate::circuit::lines;
use crate::math::*;
use crate::physics::{step, Cell};

/// A thing in one cell, drawn as if somebody looks north and turned after.
struct Piece<'a> {
    out: &'a mut Vec<f32>,
    cell: Cell,
    turn: u8,
    /// How far a door is open, 0 to 1.
    open: f32,
}

impl Piece<'_> {
    fn place(&self, p: V3) -> V3 {
        let (mut x, mut z) = (p[0] - 0.5, p[2] - 0.5);
        if self.open > 0.0 {
            // Around the hinges, which stay inside of the cell.
            let (s, c) = sin_cos(self.open * core::f32::consts::FRAC_PI_2);
            let far = p[2] - 0.86;
            x = p[0] * c + far * s - 0.5;
            z = 0.36 + 0.14 * self.open - p[0] * s + far * c;
        }
        for _ in 0..self.turn {
            (x, z) = (-z, x);
        }
        [self.cell[0] as f32 + 0.5 + x, self.cell[1] as f32 + p[1], self.cell[2] as f32 + 0.5 + z]
    }

    fn part(&mut self, low: V3, high: V3, tile: u8) {
        self.shape(low, high, tile, if matches!(tile, textures::METAL | textures::COPPER_LIVE) { -0.6 } else { 0.0 }, 0.95);
    }

    /// A box. Its material goes on from box to box, like boards of one tree.
    fn shape(&mut self, low: V3, high: V3, tile: u8, polish: f32, light: f32) {
        let (u0, v0, u1, v1) = textures::block_uv(tile);
        for k in 0..3 {
            // The axes of the picture: along the ground, and up if there is one.
            let (a, b) = [(2, 1), (0, 2), (0, 1)][k];
            for end in [false, true] {
                if k == 1 && !end && low[1] <= 0.0 {
                    continue;
                }
                let corner = |x: bool, y: bool| {
                    let mut p = [0.0; 3];
                    p[k] = if end { high[k] } else { low[k] };
                    p[a] = if x { high[a] } else { low[a] };
                    p[b] = if y { high[b] } else { low[b] };
                    p
                };
                let mut n = [0.0; 3];
                n[k] = if end { 1.0 } else { -1.0 };
                let p = [corner(false, false), corner(true, false), corner(true, true), corner(false, true)];
                let faces = dot(cross(sub(p[1], p[0]), sub(p[2], p[0])), n) > 0.0;
                let origin = self.place([0.0; 3]);
                let normal = sub(self.place(n), origin);
                for i in if faces { [0, 1, 2, 0, 2, 3] } else { [0, 2, 1, 0, 3, 2] } {
                    let along = |axis: usize| p[i][axis].clamp(0.0, 1.0);
                    let uv = (-(u0 + (u1 - u0) * along(a)), v1 + (v0 - v1) * along(b));
                    push_vertex(self.out, self.place(p[i]), uv, light, normal, polish);
                }
            }
        }
    }
}

pub(super) fn piece(out: &mut Vec<f32>, world: &World, cell: Cell, id: u8) {
    // The movers draw a door while it swings.
    if world.swinging.iter().any(|s| s.0 == cell && s.2 < World::SWING) {
        return;
    }
    let open = block::set(id).is_some_and(|s| s.open) as u8 as f32;
    draw(out, world, cell, id, open);
}

/// A door on its way. `part` goes from 0 to 1.
pub fn swinging(out: &mut Vec<f32>, world: &World, cell: Cell, id: u8, part: f32) {
    let t = part.clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    let opens = block::set(id).is_some_and(|s| s.open);
    draw(out, world, cell, id, if opens { smooth } else { 1.0 - smooth });
}

fn draw(out: &mut Vec<f32>, world: &World, cell: Cell, id: u8, open: f32) {
    let set = block::set(id);
    let turn = set.map_or(0, |s| s.direction);
    let mut p = Piece { out, cell, turn, open };
    match block::item(id) {
        LADDER => ladder(&mut p),
        DOOR => door(&mut p, set.is_some_and(|s| s.second)),
        BED => bed(&mut p, set.is_some_and(|s| s.second)),
        TABLE => {
            let same = [[-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]].map(|s| {
                let [x, y, z] = step(cell, s);
                world.get_block(x, y, z) == TABLE
            });
            table(&mut p, same);
        }
        CHAIR => chair(&mut p),
        SHELF => shelf(&mut p),
        GENERATOR => generator(&mut p, block::fuel(id).unwrap_or(0) > 0),
        _ => mast(&mut p, world, id),
    }
}

fn ladder(p: &mut Piece) {
    for x in [0.17, 0.75] {
        p.part([x, 0.0, 0.02], [x + 0.08, 1.0, 0.11], WOOD_PLANKS);
    }
    for i in 0..4 {
        let y = 0.1 + i as f32 * 0.25;
        p.part([0.25, y, 0.035], [0.75, y + 0.055, 0.09], WOOD_LOG);
    }
}

fn door(p: &mut Piece, upper: bool) {
    let mut leaf = |x: (f32, f32), y: (f32, f32), depth: (f32, f32), tile: u8| {
        p.part([x.0, y.0, 1.0 - depth.1], [x.1, y.1, 1.0 - depth.0], tile);
    };
    let (thin, thick) = ((0.045, 0.095), (0.02, 0.12));
    for x in [(0.0, 0.15), (0.85, 1.0)] {
        leaf(x, (0.0, 1.0), thick, WOOD_PLANKS);
    }
    if upper {
        leaf((0.15, 0.85), (0.86, 1.0), thick, WOOD_PLANKS);
        leaf((0.15, 0.85), (0.0, 0.12), thick, WOOD_PLANKS);
        leaf((0.15, 0.85), (0.12, 0.34), thin, WOOD_PLANKS);
        leaf((0.15, 0.85), (0.34, 0.42), thick, WOOD_PLANKS);
        // Bars of the window.
        leaf((0.475, 0.525), (0.42, 0.86), (0.045, 0.095), WOOD_LOG);
        leaf((0.15, 0.85), (0.615, 0.665), (0.045, 0.095), WOOD_LOG);
    } else {
        leaf((0.15, 0.85), (0.0, 0.16), thick, WOOD_PLANKS);
        leaf((0.15, 0.85), (0.16, 0.86), thin, WOOD_PLANKS);
        leaf((0.44, 0.56), (0.16, 0.86), thick, WOOD_PLANKS);
        leaf((0.15, 0.85), (0.86, 1.0), thick, WOOD_PLANKS);
        for depth in [(0.0, 0.02), (0.12, 0.14)] {
            leaf((0.87, 0.97), (0.84, 0.99), depth, textures::METAL);
        }
        leaf((0.895, 0.945), (0.91, 0.96), (-0.05, 0.19), textures::METAL);
    }
}

fn bed(p: &mut Piece, head: bool) {
    let far = if head { 0.08 } else { 0.0 };
    let near = if head { 1.0 } else { 0.94 };
    for x in [0.04, 0.88] {
        p.part([x, 0.14, far], [x + 0.08, 0.36, near], WOOD_PLANKS);
        let z = if head { 0.0 } else { 0.92 };
        p.part([x, 0.0, z], [x + 0.08, if head { 0.92 } else { 0.56 }, z + 0.08], WOOD_LOG);
    }
    p.part([0.12, 0.2, far], [0.88, 0.46, near], SNOW);
    if head {
        p.part([0.12, 0.3, 0.015], [0.88, 0.84, 0.065], WOOD_PLANKS);
        p.part([0.2, 0.46, 0.12], [0.8, 0.57, 0.44], SNOW);
        p.part([0.09, 0.3, 0.56], [0.91, 0.52, 1.0], textures::RED);
        p.part([0.085, 0.33, 0.48], [0.915, 0.535, 0.6], textures::WOOL);
    } else {
        p.part([0.12, 0.2, 0.935], [0.88, 0.5, 0.985], WOOD_PLANKS);
        p.part([0.09, 0.3, 0.0], [0.91, 0.52, 0.93], textures::RED);
    }
}

/// `same` tells of tables to the west, east, north and south.
fn table(p: &mut Piece, same: [bool; 4]) {
    let edge = |side: usize, own: f32, on: f32| if same[side] { on } else { own };
    let (x0, x1, z0, z1) = (edge(0, 0.02, 0.0), edge(1, 0.98, 1.0), edge(2, 0.02, 0.0), edge(3, 0.98, 1.0));
    p.part([x0, 0.82, z0], [x1, 0.9, z1], WOOD_PLANKS);
    for (side, low, high) in [
        (0, [0.09, 0.7, z0], [0.13, 0.82, z1]),
        (1, [0.87, 0.7, z0], [0.91, 0.82, z1]),
        (2, [x0, 0.7, 0.09], [x1, 0.82, 0.13]),
        (3, [x0, 0.7, 0.87], [x1, 0.82, 0.91]),
    ] {
        if !same[side] {
            p.part(low.map(|v: f32| v.max(0.0)), high, WOOD_PLANKS);
        }
    }
    for (x, sx) in [(0.07, 0), (0.83, 1)] {
        for (z, sz) in [(0.07, 2), (0.83, 3)] {
            if !same[sx] && !same[sz] {
                p.part([x, 0.0, z], [x + 0.1, 0.82, z + 0.1], WOOD_LOG);
            }
        }
    }
}

fn chair(p: &mut Piece) {
    for x in [0.2, 0.72] {
        p.part([x, 0.0, 0.18], [x + 0.08, 0.42, 0.26], WOOD_LOG);
        p.part([x, 0.0, 0.74], [x + 0.08, 1.02, 0.82], WOOD_LOG);
    }
    p.part([0.17, 0.42, 0.15], [0.83, 0.49, 0.84], WOOD_PLANKS);
    p.part([0.22, 0.49, 0.2], [0.78, 0.535, 0.72], textures::RED);
    for y in [0.62, 0.84] {
        p.part([0.28, y, 0.76], [0.72, y + 0.12, 0.8], WOOD_PLANKS);
    }
}

fn shelf(p: &mut Piece) {
    const DEEP: f32 = 0.42;
    p.part([0.0, 0.0, 0.0], [1.0, 1.0, 0.04], WOOD_PLANKS);
    for x in [0.0, 0.94] {
        p.part([x, 0.0, 0.04], [x + 0.06, 1.0, DEEP], WOOD_PLANKS);
    }
    for y in [0.0, 0.47, 0.94] {
        p.part([0.06, y, 0.04], [0.94, y + 0.06, DEEP], WOOD_PLANKS);
    }
    // Books of different size, and a gap with a jar.
    const COVERS: [u8; 6] = [textures::RED, textures::SHIRT, textures::TROUSERS, textures::SHIRT + 2, textures::HAIR, textures::SHIRT + 3];
    let mut seed = (p.cell[0] * 7 + p.cell[1] * 13 + p.cell[2] * 5).unsigned_abs() as usize;
    for y in [0.06, 0.53] {
        let mut x = 0.08;
        while x < 0.84 {
            seed = seed.wrapping_mul(73).wrapping_add(41) & 0xFFFF;
            let wide = 0.05 + (seed >> 3 & 3) as f32 * 0.014;
            if seed % 9 == 0 {
                p.part([x + 0.02, y, 0.14], [x + 0.14, y + 0.17, 0.26], textures::METAL);
                x += 0.17;
                continue;
            }
            let high = 0.24 + (seed >> 5 & 3) as f32 * 0.035;
            p.part([x, y, 0.1], [x + wide, y + high, 0.32 + (seed >> 7 & 1) as f32 * 0.03], COVERS[seed % 6]);
            x += wide + 0.004;
        }
    }
}

/// Where the smoke of a generator leaves it.
pub const CHIMNEY: V3 = [0.8, 1.18, 0.2];

fn generator(p: &mut Piece, burns: bool) {
    p.part([0.03, 0.0, 0.03], [0.97, 0.1, 0.97], textures::DARK);
    // Firebox with its door, boiler and the coil.
    p.part([0.56, 0.1, 0.08], [0.94, 0.78, 0.92], HOPPER);
    p.part([0.62, 0.2, 0.92], [0.88, 0.5, 0.95], textures::DARK);
    let (tile, light) = if burns { (textures::GLOW, 2.18) } else { (textures::DARK, 0.6) };
    for i in 0..4 {
        let x = 0.65 + i as f32 * 0.055;
        p.shape([x, 0.25, 0.95], [x + 0.035, 0.45, 0.956], tile, 0.0, light);
    }
    p.part([0.7, 0.78, 0.1], [0.9, 1.18, 0.3], textures::DARK);
    p.part([0.67, 1.1, 0.07], [0.93, 1.15, 0.33], textures::METAL);
    p.part([0.6, 0.78, 0.45], [0.9, 0.84, 0.85], textures::METAL);
    p.part([0.1, 0.1, 0.22], [0.56, 0.2, 0.78], textures::DARK);
    for i in 0..5 {
        let x = 0.13 + i as f32 * 0.086;
        let grow = if i % 2 == 0 { 0.0 } else { 0.035 };
        let tile = if i % 2 == 0 { textures::DARK } else if burns { textures::COPPER_LIVE } else { CABLE };
        p.part([x, 0.2 - grow, 0.28 - grow], [x + 0.086, 0.6 + grow, 0.72 + grow], tile);
    }
    p.part([0.04, 0.36, 0.46], [0.13, 0.44, 0.54], textures::METAL);
    // Terminals on top.
    for z in [0.4, 0.56] {
        p.part([0.28, 0.6, z], [0.34, 0.74, z + 0.06], SNOW);
        p.part([0.29, 0.74, z + 0.01], [0.33, 0.79, z + 0.05], CABLE);
    }
}

/// Which way the arm of a mast goes: across its lines.
fn across(world: &World, head: Cell) -> V3 {
    let (mut x, mut z) = (0, 0);
    for [a, _, c] in lines(world, head) {
        x += (a - head[0]).abs();
        z += (c - head[2]).abs();
    }
    if x > z { [0.0, 0.0, 1.0] } else { [1.0, 0.0, 0.0] }
}

/// Tops of the two insulators of a mast.
fn holders(world: &World, head: Cell) -> [V3; 2] {
    let way = across(world, head);
    let middle = [head[0] as f32 + 0.5, head[1] as f32 + 0.86, head[2] as f32 + 0.5];
    [-0.62, 0.62].map(|k| add(middle, scale(way, k)))
}

fn mast(p: &mut Piece, world: &World, id: u8) {
    let head = block::is_pole(id);
    let (a, b) = (0.4, 0.6);
    p.part([a, 0.0, a], [b, if head { 0.98 } else { 1.0 }, b], WOOD_LOG);
    if !head {
        return;
    }
    let cell = p.cell;
    if across(world, cell)[2] > 0.0 {
        p.turn = 1;
    }
    p.part([-0.24, 0.58, 0.37], [1.24, 0.7, 0.47], WOOD_PLANKS);
    for x in [-0.12, 1.12] {
        p.part([x - 0.045, 0.7, 0.455], [x + 0.045, 0.75, 0.545], textures::DARK);
        p.part([x - 0.06, 0.75, 0.44], [x + 0.06, 0.8, 0.56], SNOW);
        p.part([x - 0.04, 0.8, 0.46], [x + 0.04, 0.86, 0.54], SNOW);
    }
    // Every mast draws the half of the wires that is nearer to it.
    const PIECES: i32 = 6;
    for other in lines(world, cell) {
        let (own, far) = (holders(world, cell), holders(world, other));
        let straight = length(sub(own[0], far[0])) + length(sub(own[1], far[1]));
        let crossed = length(sub(own[0], far[1])) + length(sub(own[1], far[0]));
        for k in 0..2 {
            let to = if straight <= crossed { far[k] } else { far[1 - k] };
            let long = length(sub(to, own[k]));
            let hang = |i: i32| {
                let t = i as f32 / (PIECES * 2) as f32;
                let mut q = add(own[k], scale(sub(to, own[k]), t));
                q[1] -= long * 0.035 * 4.0 * t * (1.0 - t);
                q
            };
            for i in 0..PIECES {
                beam(p.out, hang(i), hang(i + 1), 0.018, 0.036, textures::DARK);
            }
        }
    }
}

/// One cell of a thing that is on its way through the air.
pub fn single(id: u8) -> Vec<f32> {
    let mut out = Vec::new();
    piece(&mut out, &World::new(0), [0, 0, 0], id);
    out
}

/// Triangles of a thing as it is shown in the supplies.
pub fn shown(id: u8) -> Vec<f32> {
    let world = World::new(0);
    let mut out = Vec::new();
    let half = |second| block::set_cell(Set { item: id, direction: 0, second, open: false });
    match id {
        PICKAXE => {
            beam(&mut out, [0.12, 0.02, 0.5], [0.72, 0.78, 0.5], 0.045, 0.09, WOOD_PLANKS);
            let arc = [[0.3, 0.98, 0.5], [0.56, 0.93, 0.5], [0.8, 0.76, 0.5], [0.96, 0.5, 0.5], [1.0, 0.26, 0.5]];
            for (i, w) in arc.windows(2).enumerate() {
                beam(&mut out, w[0], w[1], if i % 3 == 0 { 0.035 } else { 0.055 }, 0.1, textures::METAL);
            }
        }
        DOOR => {
            piece(&mut out, &world, [0, 0, 0], half(false));
            piece(&mut out, &world, [0, 1, 0], half(true));
        }
        BED => {
            piece(&mut out, &world, [0, 0, 0], half(false));
            piece(&mut out, &world, [0, 0, -1], half(true));
        }
        POLE => {
            piece(&mut out, &world, [0, 0, 0], SHAFT);
            piece(&mut out, &world, [0, 1, 0], POLE);
        }
        GENERATOR => piece(&mut out, &world, [0, 0, 0], block::fueled(1)),
        id => piece(&mut out, &world, [0, 0, 0], half(false).max(id)),
    }
    out
}
