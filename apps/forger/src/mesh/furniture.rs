//! Shapes of furniture, ladders, generators and the masts of a line.

use super::devices::beam;
use super::{push_vertex, textures, Vec, World};
use crate::block::{self, *};
use crate::circuit::lines;
use crate::math::*;
use crate::physics::{step, Cell, SIDES};

/// A thing in one cell, drawn as if somebody looks north and turned after.
pub(super) struct Piece<'a> {
    pub(super) out: &'a mut Vec<f32>,
    pub(super) cell: Cell,
    turn: u8,
    /// How far a door is open, 0 to 1.
    open: f32,
    /// Depth of the hinges in the cell.
    hinge: f32,
    /// How far a lid is up, 0 to 1, around its hinges behind and at half the
    /// height.
    lid: f32,
}

impl<'a> Piece<'a> {
    pub(super) fn new(out: &'a mut Vec<f32>, cell: Cell, turn: u8) -> Self {
        Piece { out, cell, turn, open: 0.0, hinge: 0.5, lid: 0.0 }
    }

    fn place(&self, p: V3) -> V3 {
        let (mut x, mut z) = (p[0] - 0.5, p[2] - 0.5);
        if self.open > 0.0 {
            // Around the hinges, which stay inside of the cell.
            let (s, c) = sin_cos(self.open * core::f32::consts::FRAC_PI_2);
            let far = p[2] - self.hinge;
            x = p[0] * c + far * s - 0.5;
            z = (self.hinge - 0.5) * (1.0 + 0.39 * self.open) - p[0] * s + far * c;
        }
        let mut y = p[1];
        if self.lid > 0.0 {
            let (s, c) = sin_cos(self.lid * 1.9);
            let (up, far) = (p[1] - LID[0], p[2] - LID[1]);
            y = LID[0] + up * c + far * s;
            z = LID[1] - 0.5 + far * c - up * s;
        }
        for _ in 0..self.turn {
            (x, z) = (-z, x);
        }
        [self.cell[0] as f32 + 0.5 + x, self.cell[1] as f32 + y, self.cell[2] as f32 + 0.5 + z]
    }

    pub(super) fn part(&mut self, low: V3, high: V3, tile: block::Id) {
        self.shape(low, high, tile, if matches!(tile, textures::METAL | textures::COPPER_LIVE) { -0.6 } else { 0.0 }, 0.95);
    }

    /// A box. Its material goes on from box to box, like boards of one tree.
    pub(super) fn shape(&mut self, low: V3, high: V3, tile: block::Id, polish: f32, light: f32) {
        self.sides(0..3, low, high, tile, polish, light);
    }

    /// Only the sides that look along some of the axes.
    fn sides(&mut self, axes: core::ops::Range<usize>, low: V3, high: V3, tile: block::Id, polish: f32, light: f32) {
        let (u0, v0, u1, v1) = textures::block_uv(tile);
        for k in axes {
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

pub(super) fn piece(out: &mut Vec<f32>, world: &World, cell: Cell, id: block::Id) {
    // The movers draw a door while it swings.
    if world.swinging.iter().any(|s| s.0 == cell && s.2 < World::SWING) {
        return;
    }
    let open = block::set(id).is_some_and(|s| s.open) as u8 as f32;
    draw(out, world, cell, id, open);
}

/// A door on its way. `part` goes from 0 to 1.
pub fn swinging(out: &mut Vec<f32>, world: &World, cell: Cell, id: block::Id, part: f32) {
    let t = part.clamp(0.0, 1.0);
    let smooth = t * t * (3.0 - 2.0 * t);
    let opens = block::set(id).is_some_and(|s| s.open);
    draw(out, world, cell, id, if opens { smooth } else { 1.0 - smooth });
}

fn draw(out: &mut Vec<f32>, world: &World, cell: Cell, id: block::Id, open: f32) {
    if super::reactor::draw(&mut Piece::new(out, cell, 0), id) || super::apiary::draw(&mut Piece::new(out, cell, 0), id) || super::ring::draw(out, world, cell, id) {
        return;
    }
    let set = block::set(id);
    let turn = set.map_or(0, |s| s.direction);
    let mut p = Piece { out, cell, turn, open, hinge: if block::item(id) == PADDOCK { 0.5 } else { 0.86 }, lid: 0.0 };
    match block::item(id) {
        CHEST => {
            p.open = 0.0;
            chest(&mut p, open);
        }
        BELT => super::machines::belt(&mut p),
        LIFT => super::machines::base(&mut p),
        RAM => super::machines::ram(&mut p),
        PIPE => super::machines::pipe(&mut p, SIDES.map(|s| crate::machines::pipes::joins(world, step(cell, s)))),
        TAP => super::machines::fountain(&mut p),
        // The movers draw it, it turns.
        WATER_WHEEL => {}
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
        CAMPFIRE => campfire(&mut p, block::logs(id).unwrap_or(Logs::Fresh)),
        LAB => laboratory(&mut p),
        GANTRY => super::gantry::mast(&mut p, world, id),
        SUBSTATION => super::gantry::substation(&mut p, world, id == block::SUBSTATION_ON),
        BOILER => super::boiler::draw(&mut p, id == block::BOILER_ON),
        GENERATOR => generator(&mut p, block::fuel(id).unwrap_or(0) > 0),
        FENCE => {
            let joined = [[-1, 0, 0], [1, 0, 0], [0, 0, -1], [0, 0, 1]].map(|s| {
                let [x, y, z] = step(cell, s);
                let next = world.get_block(x, y, z);
                matches!(block::item(next), FENCE | PADDOCK) || block::is_solid(next) && !block::is_shaped(next) && !block::is_leaves(next)
            });
            fence(&mut p, joined);
        }
        PADDOCK => paddock(&mut p),
        STAKE => stake(&mut p),
        SHED..=SHED_HUGE => super::shed::skin(p.out, [cell[0] as f32 + 0.5, cell[1] as f32, cell[2] as f32 + 0.5], 1.0 + block::shed(id).unwrap_or(0) as f32 * 0.35),
        JOURNAL => journal(&mut p),
        HAY => hay(&mut p, block::portions(id).unwrap_or(4)),
        _ => mast(&mut p, world, id),
    }
}

/// A pole in red and white, as high as a person, with a flag at its top.
fn stake(p: &mut Piece) {
    const BANDS: usize = 6;
    const HIGH: f32 = 1.72;
    const R: f32 = 0.026;
    let step = HIGH / BANDS as f32;
    for i in 0..BANDS {
        let y = i as f32 * step;
        p.part([0.5 - R, y, 0.5 - R], [0.5 + R, y + step, 0.5 + R], if i % 2 == 0 { textures::WOOL } else { textures::RED });
    }
    // The flag hangs a little further down with every piece.
    for i in 0..4 {
        let (x, y) = (0.5 + R + i as f32 * 0.085, HIGH - 0.03 - i as f32 * 0.012);
        p.part([x, y - 0.24 + i as f32 * 0.03, 0.494], [x + 0.085, y, 0.506], textures::RED);
    }
    // Trodden earth around its foot.
    p.part([0.41, 0.0, 0.41], [0.59, 0.035, 0.59], block::DIRT);
}

/// An open book with a pen, on a crate somebody pulled up as a desk.
fn journal(p: &mut Piece) {
    p.part([0.12, 0.05, 0.16], [0.88, 0.6, 0.84], WOOD_PLANKS);
    for (x, z) in [(0.08, 0.12), (0.84, 0.12), (0.08, 0.8), (0.84, 0.8)] {
        p.part([x, 0.0, z], [x + 0.08, 0.64, z + 0.08], WOOD_LOG);
    }
    p.part([0.08, 0.6, 0.12], [0.92, 0.65, 0.88], WOOD_PLANKS);
    // The cover, and pages that rise towards the fold.
    p.part([0.2, 0.65, 0.29], [0.8, 0.665, 0.71], textures::RED);
    for i in 0..5 {
        let (x, high) = (i as f32 * 0.054, 0.68 + i as f32 * 0.007);
        p.part([0.225 + x, 0.665, 0.31], [0.279 + x, high, 0.69], textures::WOOL);
        p.part([0.721 - x, 0.665, 0.31], [0.775 - x, high, 0.69], textures::WOOL);
    }
    for i in 0..6 {
        let z = 0.36 + i as f32 * 0.048;
        p.part([0.26, 0.69, z], [0.45, 0.706, z + 0.008], textures::DARK);
        if i < 4 {
            p.part([0.55, 0.69, z], [0.72, 0.706, z + 0.008], textures::DARK);
        }
    }
    p.part([0.56, 0.7, 0.56], [0.74, 0.716, 0.575], textures::METAL);
}

/// Height and depth of the hinges of a chest.
const LID: [f32; 2] = [0.46, 0.18];

/// Old boards held by iron, with a round lid.
fn chest(p: &mut Piece, open: f32) {
    const WOOD: block::Id = WOOD_LOG;
    let (low, high) = ([0.08, 0.05, 0.18], [0.92, LID[0], 0.82]);
    p.part(low, [high[0], 0.12, high[2]], WOOD);
    p.part([low[0], 0.12, low[2]], [high[0], high[1], low[2] + 0.06], WOOD);
    p.part([low[0], 0.12, high[2] - 0.06], high, WOOD);
    for x in [low[0], high[0] - 0.06] {
        p.part([x, 0.12, low[2] + 0.06], [x + 0.06, high[1], high[2] - 0.06], WOOD);
    }
    // Feet, and bands around the body.
    for (x, z) in [(0.07, 0.17), (0.83, 0.17), (0.07, 0.73), (0.83, 0.73)] {
        p.part([x, 0.0, z], [x + 0.1, 0.09, z + 0.1], textures::METAL);
    }
    for x in [0.2, 0.72] {
        p.part([x, 0.05, 0.165], [x + 0.08, high[1], 0.18], textures::METAL);
        p.part([x, 0.05, 0.82], [x + 0.08, high[1], 0.838], textures::METAL);
    }
    if open > 0.0 {
        // Cloth on the ground, whoever opened it took the rest.
        p.part([0.14, 0.12, 0.24], [0.86, 0.15, 0.76], textures::RED);
    }
    p.lid = open;
    // Staves of the lid, higher towards the middle.
    const STAVES: i32 = 7;
    for i in 0..STAVES {
        let at = |i: i32| sin_cos(core::f32::consts::PI * i as f32 / STAVES as f32);
        let ((s0, c0), (s1, c1)) = (at(i), at(i + 1));
        let (z0, z1) = (0.5 - c0 * 0.33, 0.5 - c1 * 0.33);
        let top = LID[0] + 0.05 + s0.max(s1) * 0.2;
        p.part([0.07, LID[0] + 0.004, z0], [0.93, top, z1], WOOD);
        for x in [0.2, 0.72] {
            p.part([x, LID[0] + 0.03, z0 - 0.008], [x + 0.08, top + 0.014, z1 + 0.008], textures::METAL);
        }
    }
    p.part([0.44, LID[0] + 0.004, 0.8], [0.56, LID[0] + 0.07, 0.858], textures::METAL);
    p.lid = 0.0;
    p.part([0.43, LID[0] - 0.12, 0.82], [0.57, LID[0], 0.862], textures::METAL);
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
    let mut leaf = |x: (f32, f32), y: (f32, f32), depth: (f32, f32), tile: block::Id| {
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

/// A post and split rails to every side that goes on, none quite level.
fn fence(p: &mut Piece, joined: [bool; 4]) {
    let seed = (p.cell[0] * 31 + p.cell[2] * 17 + p.cell[1] * 7).unsigned_abs();
    let odd = |n: u32| ((seed.wrapping_mul(2654435761) >> (n * 5)) & 15) as f32 / 15.0 - 0.5;
    let top = 0.98 + odd(1) * 0.1;
    p.part([0.42, 0.0, 0.42], [0.58, top, 0.58], WOOD_LOG);
    p.part([0.44, top, 0.44], [0.56, top + 0.05, 0.56], WOOD_LOG);
    let base = [p.cell[0] as f32, p.cell[1] as f32, p.cell[2] as f32];
    for (side, along) in [(0, [-0.5, 0.0]), (1, [0.5, 0.0]), (2, [0.0, -0.5]), (3, [0.0, 0.5])] {
        if !joined[side] {
            continue;
        }
        for (n, high) in [(2, 0.32), (3, 0.7)] {
            // Both halves meet at the border of the cells.
            let own = add(base, [0.5, high + odd(n) * 0.09, 0.5]);
            let meet = add(base, [0.5 + along[0], high, 0.5 + along[1]]);
            beam(p.out, own, meet, 0.032, 0.11, WOOD_PLANKS);
        }
    }
}

fn paddock(p: &mut Piece) {
    let open = core::mem::replace(&mut p.open, 0.0);
    for x in [0.0, 0.88] {
        p.part([x, 0.0, 0.43], [x + 0.12, 1.06, 0.57], WOOD_LOG);
    }
    p.open = open;
    for y in [0.16, 0.46, 0.78] {
        p.part([0.13, y, 0.465], [0.87, y + 0.12, 0.505], WOOD_PLANKS);
    }
    for x in [0.14, 0.77] {
        p.part([x, 0.12, 0.505], [x + 0.09, 0.94, 0.535], WOOD_PLANKS);
    }
    // The brace, and the latch.
    let (low, high) = (p.place([0.24, 0.2, 0.52]), p.place([0.77, 0.8, 0.52]));
    beam(p.out, low, high, 0.016, 0.1, WOOD_PLANKS);
    p.part([0.74, 0.6, 0.535], [0.93, 0.645, 0.555], textures::METAL);
    for y in [0.2, 0.82] {
        p.part([0.08, y, 0.44], [0.32, y + 0.045, 0.465], textures::METAL);
    }
}

/// A bale held by two cords. Every meal takes a quarter from its end.
fn hay(p: &mut Piece, portions: u8) {
    let right = 0.03 + 0.94 * portions as f32 / 4.0;
    p.part([0.03, 0.0, 0.08], [right, 0.74, 0.92], textures::STRAW);
    p.part([0.06, 0.74, 0.12], [right - 0.03, 0.78, 0.88], textures::STRAW);
    for x in [0.24, 0.72] {
        if x + 0.05 < right {
            p.part([x, 0.0, 0.066], [x + 0.025, 0.795, 0.934], textures::HAIR);
        }
    }
    // Stalks that stick out, and what fell down where they ate.
    let mut seed = (p.cell[0] * 73 + p.cell[2] * 37 + p.cell[1]).unsigned_abs().wrapping_mul(2654435761);
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (seed >> 16 & 1023) as f32 / 1023.0
    };
    let base = [p.cell[0] as f32, p.cell[1] as f32, p.cell[2] as f32];
    for i in 0..18 {
        let (x, y) = (0.06 + next() * (right - 0.1), 0.05 + next() * 0.66);
        let (dx, dy) = (next() * 0.2 - 0.1, next() * 0.16 - 0.1);
        let (from, to) = match i % 3 {
            0 => ([x, y, 0.1], [x + dx, y + dy, 0.015]),
            1 => ([x, y, 0.9], [x + dx, y + dy, 0.985]),
            _ => ([x, 0.76, 0.2 + y * 0.8], [x + dx, 0.82, 0.2 + y * 0.8 + dy]),
        };
        beam(p.out, add(base, from), add(base, to), 0.007, 0.012, textures::STRAW);
    }
    for _ in 0..(4 - portions.min(4)) * 7 {
        let (x, z, a) = (right + next() * (0.97 - right), 0.1 + next() * 0.8, next() * 0.24 - 0.12);
        beam(p.out, add(base, [x, 0.012, z]), add(base, [x + a, 0.012, z + 0.13]), 0.01, 0.012, textures::STRAW);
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
    const COVERS: [block::Id; 6] = [textures::RED, textures::SHIRT, textures::TROUSERS, textures::SHIRT + 2, textures::HAIR, textures::SHIRT + 3];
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

/// Stones around logs that lean on each other, and two forks for a spit.
fn campfire(p: &mut Piece, logs: Logs) {
    let base = [p.cell[0] as f32, p.cell[1] as f32, p.cell[2] as f32];
    for i in 0..10 {
        let (s, c) = sin_cos(i as f32 * 0.6283);
        let odd = (i * 7 % 5) as f32 * 0.012;
        let (x, z, r) = (0.5 + s * 0.38, 0.5 + c * 0.38, 0.075 + odd * 0.5);
        p.part([x - r, 0.0, z - r * 0.8], [x + r, 0.1 + odd, z + r * 0.8], COBBLESTONE);
        p.part([x - r * 0.7, 0.1 + odd, z - r * 0.55], [x + r * 0.7, 0.135 + odd, z + r * 0.55], COBBLESTONE);
    }
    p.part([0.2, 0.0, 0.2], [0.8, 0.025, 0.8], textures::DARK);
    let (count, glows) = match logs {
        Logs::Fresh => (6, false),
        Logs::Burning(n) => (2 + n as i32, true),
        Logs::Ashes => (2, false),
    };
    if glows {
        // Embers between the logs.
        for i in 0..7 {
            let (s, c) = sin_cos(i as f32 * 2.4);
            let far = 0.05 + i as f32 * 0.022;
            let (x, z) = (0.5 + s * far, 0.5 + c * far);
            p.shape([x - 0.045, 0.02, z - 0.04], [x + 0.045, 0.06, z + 0.04], textures::FLAME, 0.0, 2.18);
        }
    }
    for i in 0..count {
        let (s, c) = sin_cos(i as f32 * core::f32::consts::TAU / count as f32 + 0.4);
        let (low, high) = if logs == Logs::Ashes { ([0.5 + s * 0.24, 0.03, 0.5 + c * 0.24], [0.5 - c * 0.14, 0.05, 0.5 + s * 0.2]) } else { ([0.5 + s * 0.27, 0.03, 0.5 + c * 0.27], [0.5 - s * 0.05, 0.4, 0.5 - c * 0.05]) };
        let tile = if logs == Logs::Fresh { WOOD_LOG } else { textures::DARK };
        beam(p.out, add(base, low), add(base, high), 0.042, 0.085, tile);
    }
    for x in [0.04, 0.96] {
        beam(p.out, add(base, [x, 0.0, 0.5]), add(base, [x + 0.001, 0.74, 0.5]), 0.02, 0.04, WOOD_LOG);
        for z in [0.44, 0.56] {
            beam(p.out, add(base, [x, 0.7, 0.5]), add(base, [x, 0.8, z]), 0.014, 0.028, WOOD_LOG);
        }
    }
    p.part([0.0, 0.72, 0.488], [1.0, 0.745, 0.512], textures::METAL);
}

/// A table with a burner under a tripod, tubes in a rack and bottles. The
/// flask itself is drawn new for every picture.
fn laboratory(p: &mut Piece) {
    p.part([0.02, 0.86, 0.06], [0.98, 0.94, 0.94], WOOD_PLANKS);
    for (x, z) in [(0.05, 0.1), (0.85, 0.1), (0.05, 0.8), (0.85, 0.8)] {
        p.part([x, 0.0, z], [x + 0.1, 0.86, z + 0.1], WOOD_LOG);
    }
    p.part([0.08, 0.3, 0.14], [0.92, 0.35, 0.86], WOOD_PLANKS);
    // A drawer and its knob.
    p.part([0.2, 0.7, 0.88], [0.8, 0.86, 0.92], WOOD_PLANKS);
    p.part([0.47, 0.76, 0.92], [0.53, 0.8, 0.945], textures::METAL);
    // The burner and a tripod with a grid.
    p.part([0.33, 0.94, 0.43], [0.47, 0.96, 0.57], textures::DARK);
    p.part([0.38, 0.96, 0.48], [0.42, 1.03, 0.52], textures::METAL);
    let base = p.cell.map(|k| k as f32);
    for k in 0..3 {
        let (s, c) = sin_cos(k as f32 * 2.094 + 0.4);
        beam(p.out, add(base, [0.4 + s * 0.19, 0.94, 0.5 + c * 0.19]), add(base, [0.4 + s * 0.12, 1.165, 0.5 + c * 0.12]), 0.009, 0.018, textures::METAL);
    }
    for i in 0..5 {
        let at = 0.28 + i as f32 * 0.055;
        p.part([at, 1.16, 0.38], [at + 0.01, 1.168, 0.62], textures::METAL);
        p.part([0.28, 1.16, at + 0.1], [0.52, 1.168, at + 0.11], textures::METAL);
    }
    // Tubes in a rack, some with a rest in them.
    for y in [0.95, 1.06] {
        p.part([0.62, y, 0.2], [0.92, y + 0.02, 0.3], WOOD_PLANKS);
    }
    for x in [0.62, 0.9] {
        p.part([x, 0.94, 0.22], [x + 0.02, 1.08, 0.28], WOOD_PLANKS);
    }
    for (i, tile) in [textures::RED, textures::SHIRT + 4, textures::TROUSERS, textures::SHIRT + 1, textures::SHIRT + 2].into_iter().enumerate() {
        let x = 0.655 + i as f32 * 0.05;
        p.part([x, 0.965, 0.236], [x + 0.026, 1.04, 0.262], tile);
        p.part([x + 0.022, 1.04, 0.236], [x + 0.026, 1.15, 0.24], SNOW);
        p.part([x, 1.04, 0.258], [x + 0.004, 1.15, 0.262], SNOW);
    }
    // Two bottles with corks, and an open book.
    for (x, z, tall, tile) in [(0.7, 0.42, 0.2, textures::SHIRT + 1), (0.84, 0.46, 0.15, textures::HAIR)] {
        p.part([x, 0.94, z], [x + 0.09, 0.94 + tall, z + 0.09], tile);
        p.part([x + 0.03, 0.94 + tall, z + 0.03], [x + 0.06, 0.99 + tall, z + 0.06], tile);
        p.part([x + 0.034, 0.99 + tall, z + 0.034], [x + 0.056, 1.02 + tall, z + 0.056], WOOD_PLANKS);
        p.part([x - 0.002, 0.98, z + 0.015], [x + 0.092, 1.04, z + 0.075], textures::WOOL);
    }
    p.part([0.6, 0.94, 0.66], [0.94, 0.95, 0.88], textures::HAIR);
    p.part([0.61, 0.95, 0.67], [0.765, 0.968, 0.87], textures::WOOL);
    p.part([0.775, 0.95, 0.67], [0.93, 0.968, 0.87], textures::WOOL);
}

/// A suit as it is carried: folded cloth with its hood on top.
fn folded_suit(out: &mut Vec<f32>) {
    let cloth = textures::SHIRT + 2;
    beam(out, [0.14, 0.14, 0.5], [0.86, 0.14, 0.5], 0.24, 0.56, cloth);
    beam(out, [0.18, 0.37, 0.5], [0.82, 0.37, 0.5], 0.2, 0.5, cloth);
    beam(out, [0.5, 0.02, 0.5], [0.5, 0.49, 0.5], 0.09, 0.6, textures::DARK);
    beam(out, [0.32, 0.64, 0.5], [0.68, 0.64, 0.5], 0.34, 0.38, cloth);
    beam(out, [0.36, 0.67, 0.72], [0.64, 0.67, 0.72], 0.18, 0.08, textures::DARK);
    beam(out, [0.39, 0.67, 0.765], [0.61, 0.67, 0.765], 0.13, 0.03, textures::TROUSERS);
    beam(out, [0.5, 0.51, 0.7], [0.5, 0.51, 0.82], 0.11, 0.11, textures::METAL);
}

/// Chitin plates on straps, with the cap beside them.
fn breastplate(out: &mut Vec<f32>) {
    for i in 0..4 {
        let (y, wide) = (0.04 + i as f32 * 0.17, 0.24 + i as f32 * 0.025);
        beam(out, [0.42 - wide, y, 0.4], [0.42 + wide, y, 0.4], 0.17 - i as f32 * 0.008, 0.15, COACH);
    }
    for x in [0.14, 0.7] {
        beam(out, [x - 0.1, 0.7, 0.4], [x + 0.1, 0.7, 0.4], 0.16, 0.12, COACH);
    }
    beam(out, [0.2, 0.01, 0.575], [0.64, 0.01, 0.575], 0.01, 0.05, textures::STRAW);
    beam(out, [0.62, 0.0, 0.78], [0.96, 0.0, 0.78], 0.17, 0.12, COACH);
    beam(out, [0.68, 0.12, 0.78], [0.9, 0.12, 0.78], 0.11, 0.08, COACH);
}

/// A bottle with straps and a mask in front of it.
fn diving_gear(out: &mut Vec<f32>) {
    let mut p = Piece { out, cell: [0, 0, 0], turn: 0, open: 0.0, hinge: 0.5, lid: 0.0 };
    let yellow = textures::SHIRT + 2;
    for (half, low, high, tile) in [(0.13, 0.0, 0.06, yellow), (0.2, 0.06, 0.68, yellow), (0.12, 0.68, 0.78, yellow), (0.05, 0.78, 0.92, textures::METAL)] {
        let thin = half * 0.7;
        p.part([0.62 - half, low, 0.4 - thin], [0.62 + half, high, 0.4 + thin], tile);
        p.part([0.62 - thin, low, 0.4 - half], [0.62 + thin, high, 0.4 + half], tile);
    }
    p.part([0.5, 0.84, 0.36], [0.74, 0.9, 0.44], textures::DARK);
    for y in [0.18, 0.5] {
        p.part([0.41, y, 0.24], [0.83, y + 0.05, 0.56], textures::DARK);
        p.part([0.46, y, 0.19], [0.78, y + 0.05, 0.61], textures::DARK);
    }
    p.part([0.06, 0.06, 0.7], [0.62, 0.36, 0.82], textures::DARK);
    p.part([0.1, 0.1, 0.8], [0.58, 0.32, 0.835], textures::SHIRT);
    p.part([0.15, 0.25, 0.835], [0.26, 0.28, 0.838], textures::WOOL);
}

/// Bottles, bars and little heaps of what a laboratory makes.
fn ware(out: &mut Vec<f32>, id: block::Id) {
    let mut p = Piece { out, cell: [0, 0, 0], turn: 0, open: 0.0, hinge: 0.5, lid: 0.0 };
    match id {
        ACID | LYE => {
            let tile = if id == ACID { textures::RED } else { textures::SHIRT + 2 };
            for (half, low, high, tile) in [(0.27, 0.0, 0.5, tile), (0.2, 0.5, 0.58, tile), (0.09, 0.58, 0.76, textures::WOOL), (0.12, 0.76, 0.8, textures::WOOL), (0.075, 0.8, 0.9, WOOD_PLANKS)] {
                let thin = half * 0.7;
                p.part([0.5 - half, low, 0.5 - thin], [0.5 + half, high, 0.5 + thin], tile);
                p.part([0.5 - thin, low, 0.5 - half], [0.5 + thin, high, 0.5 + half], tile);
            }
            p.part([0.31, 0.14, 0.76], [0.69, 0.36, 0.785], textures::WOOL);
        }
        IRON | GOLD => {
            let tile = if id == GOLD { textures::SHIRT + 2 } else { textures::METAL };
            for (x, y, z) in [(0.06, 0.0, 0.2), (0.06, 0.0, 0.54), (0.06, 0.2, 0.37)] {
                p.shape([x, y, z], [x + 0.88, y + 0.1, z + 0.3], tile, -0.6, 0.95);
                p.shape([x + 0.05, y + 0.1, z + 0.04], [x + 0.83, y + 0.19, z + 0.26], tile, -0.6, 0.95);
            }
        }
        GEL => {
            // A jar with a lid.
            for (half, low, high, tile) in [(0.28, 0.0, 0.42, textures::SHIRT + 1), (0.24, 0.42, 0.48, textures::WOOL), (0.29, 0.48, 0.6, WOOD_PLANKS)] {
                let thin = half * 0.7;
                p.part([0.5 - half, low, 0.5 - thin], [0.5 + half, high, 0.5 + thin], tile);
                p.part([0.5 - thin, low, 0.5 - half], [0.5 + thin, high, 0.5 + half], tile);
            }
        }
        CEMENT => {
            // A sack of paper, sewn at both ends, with a stripe around it.
            for (grow, low, high, tile) in [(0.0, 0.0, 0.05, textures::STRAW), (0.05, 0.05, 0.3, textures::WOOL), (0.06, 0.3, 0.46, CEMENT), (0.05, 0.46, 0.74, textures::WOOL), (0.01, 0.74, 0.82, textures::WOOL), (-0.03, 0.82, 0.87, textures::STRAW)] {
                p.part([0.22 - grow, low, 0.32 - grow], [0.78 + grow, high, 0.68 + grow], tile);
            }
        }
        SOAP => {
            p.part([0.12, 0.0, 0.26], [0.88, 0.28, 0.74], textures::WOOL);
            p.part([0.17, 0.28, 0.31], [0.83, 0.33, 0.69], textures::WOOL);
            p.part([0.3, 0.33, 0.42], [0.7, 0.34, 0.58], textures::SKIN);
        }
        _ => {
            // A heap in a wooden bowl.
            let tile = match id {
                SULFUR => textures::SHIRT + 2,
                ASH => STONE,
                FERTILIZER => DIRT,
                _ => SNOW,
            };
            for (half, low, high, tile) in [(0.24, 0.0, 0.08, WOOD_PLANKS), (0.36, 0.08, 0.16, WOOD_PLANKS), (0.43, 0.16, 0.24, WOOD_PLANKS), (0.37, 0.24, 0.32, tile), (0.27, 0.32, 0.41, tile), (0.15, 0.41, 0.49, tile)] {
                let thin = half * 0.72;
                p.part([0.5 - half, low, 0.5 - thin], [0.5 + half, high, 0.5 + thin], tile);
                p.part([0.5 - thin, low, 0.5 - half], [0.5 + thin, high, 0.5 + half], tile);
            }
        }
    }
}

/// Coal and embers creep over a block that burns, patch by patch.
pub fn charring(out: &mut Vec<f32>, cell: Cell, part: f32, far: f32) {
    // Depth gets coarse far away.
    let over = 0.004 + far * 0.0015;
    let mut p = Piece { out, cell, turn: 0, open: 0.0, hinge: 0.5, lid: 0.0 };
    let seed = (cell[0] * 31 + cell[1] * 17 + cell[2] * 13).unsigned_abs();
    for k in 0..3usize {
        for n in 0..9u32 {
            let begins = ((seed + k as u32 * 41 + n * 59) * 37 % 97) as f32 / 97.0 * 0.5;
            if part < 0.04 + begins {
                continue;
            }
            let (mut low, mut high) = ([-over; 3], [1.0 + over; 3]);
            for (axis, at) in [((k + 1) % 3, n % 3), ((k + 2) % 3, n / 3)] {
                if at > 0 {
                    low[axis] = at as f32 / 3.0;
                }
                if at < 2 {
                    high[axis] = (at + 1) as f32 / 3.0;
                }
            }

            p.sides(k..k + 1, low, high, textures::HUSK, 0.0, 0.95);
        }
    }
}

/// Food on a spit: it turns around the bar and gets brown.
pub fn roasting(out: &mut Vec<f32>, cell: Cell, id: block::Id, turn: f32) {
    let (s, c) = sin_cos(turn);
    let around = |y: f32, z: f32| (y * c - z * s, y * s + z * c);
    for v in shown(id).chunks_exact(super::FLOATS_PER_VERTEX) {
        let mut v: [f32; super::FLOATS_PER_VERTEX] = core::array::from_fn(|i| v[i]);
        let (y, z) = around((v[1] - 0.42) * 0.8, (v[2] - 0.5) * 0.8);
        v[0] = cell[0] as f32 + 0.5 + (v[0] - 0.5) * 0.8;
        (v[1], v[2]) = (cell[1] as f32 + 0.733 + y, cell[2] as f32 + 0.5 + z);
        (v[7], v[8]) = around(v[7], v[8]);
        out.extend(v);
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

fn mast(p: &mut Piece, world: &World, id: block::Id) {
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
pub fn single(id: block::Id) -> Vec<f32> {
    let mut out = Vec::new();
    piece(&mut out, &World::new(0), [0, 0, 0], id);
    out
}

/// Goods of a farm that are only carried, and a ball of wool.
fn goods(out: &mut Vec<f32>, id: block::Id) {
    if id == ROPE {
        // Three turns and a loose end.
        const TURN: [(f32, f32); 9] = [(1.0, 0.0), (0.7, 0.7), (0.0, 1.0), (-0.7, 0.7), (-1.0, 0.0), (-0.7, -0.7), (0.0, -1.0), (0.7, -0.7), (1.0, 0.0)];
        for ring in 0..3 {
            let (r, y) = (0.36 - (ring % 2) as f32 * 0.03, ring as f32 * 0.085);
            for w in TURN.windows(2) {
                beam(out, [0.5 + w[0].0 * r, y, 0.5 + w[0].1 * r], [0.5 + w[1].0 * r, y, 0.5 + w[1].1 * r], 0.048, 0.09, textures::STRAW);
            }
        }
        beam(out, [0.84, 0.17, 0.5], [1.08, 0.02, 0.74], 0.045, 0.08, textures::STRAW);
        return;
    }
    let mut p = Piece { out, cell: [0, 0, 0], turn: 0, open: 0.0, hinge: 0.5, lid: 0.0 };
    let mut layers = |list: &[(f32, f32, f32, block::Id)]| {
        for &(half, low, high, tile) in list {
            // Two boxes across each other look round.
            let thin = half * 0.7;
            p.part([0.5 - half, low, 0.5 - thin], [0.5 + half, high, 0.5 + thin], tile);
            p.part([0.5 - thin, low, 0.5 - half], [0.5 + thin, high, 0.5 + half], tile);
        }
    };
    match id {
        WOOL => layers(&[(0.36, 0.0, 0.16, textures::WOOL), (0.46, 0.14, 0.52, textures::WOOL), (0.36, 0.5, 0.68, textures::WOOL), (0.2, 0.66, 0.76, textures::WOOL)]),
        EGG => layers(&[(0.2, 0.0, 0.08, textures::WOOL), (0.29, 0.06, 0.2, textures::WOOL), (0.33, 0.18, 0.44, textures::WOOL), (0.27, 0.42, 0.62, textures::WOOL), (0.19, 0.6, 0.76, textures::WOOL), (0.1, 0.74, 0.82, textures::WOOL)]),
        // A can with a lid.
        _ => layers(&[(0.33, 0.0, 0.62, textures::METAL), (0.35, 0.05, 0.1, textures::METAL), (0.35, 0.5, 0.55, textures::METAL), (0.26, 0.62, 0.72, textures::METAL), (0.19, 0.72, 0.84, textures::METAL), (0.25, 0.84, 0.9, textures::METAL), (0.08, 0.9, 0.96, textures::DARK)]),
    }
}

/// A fish from the side, in slices that follow its outline.
fn fish(out: &mut Vec<f32>, id: block::Id) {
    let (back, side) = if id == FISH { (textures::DARK, textures::METAL) } else { (textures::DARK, textures::HAIR) };
    let mut p = Piece { out, cell: [0, 0, 0], turn: 0, open: 0.0, hinge: 0.5, lid: 0.0 };
    const HALF: [f32; 14] = [0.05, 0.09, 0.125, 0.15, 0.165, 0.17, 0.168, 0.16, 0.145, 0.125, 0.1, 0.075, 0.055, 0.045];
    for (i, h) in HALF.into_iter().enumerate() {
        let x = 0.04 + i as f32 * 0.055;
        p.part([x, 0.4 - h, 0.5 - h * 0.42], [x + 0.056, 0.4 + h * 0.55, 0.5 + h * 0.42], side);
        p.part([x, 0.4 + h * 0.5, 0.5 - h * 0.28], [x + 0.056, 0.4 + h, 0.5 + h * 0.28], back);
    }
    for i in 0..4 {
        let (x, h) = (0.8 + i as f32 * 0.045, 0.06 + i as f32 * 0.035);
        p.part([x, 0.4 - h, 0.485], [x + 0.046, 0.4 + h, 0.515], back);
    }
    p.part([0.36, 0.55, 0.49], [0.56, 0.64, 0.51], back);
    p.part([0.095, 0.42, 0.435], [0.125, 0.45, 0.565], textures::WOOL);
}

/// Triangles of a thing as it is shown in the supplies.
pub fn shown(id: block::Id) -> Vec<f32> {
    let world = World::new(0);
    let mut out = Vec::new();
    let half = |second| block::set_cell(Set { item: id, direction: 0, second, open: false });
    if super::apiary::goods(&mut Piece::new(&mut out, [0, 0, 0], 0), id) {
        return out;
    }
    match id {
        PICKAXE => {
            beam(&mut out, [0.12, 0.02, 0.5], [0.72, 0.78, 0.5], 0.045, 0.09, WOOD_PLANKS);
            let arc = [[0.3, 0.98, 0.5], [0.56, 0.93, 0.5], [0.8, 0.76, 0.5], [0.96, 0.5, 0.5], [1.0, 0.26, 0.5]];
            for (i, w) in arc.windows(2).enumerate() {
                beam(&mut out, w[0], w[1], if i % 3 == 0 { 0.035 } else { 0.055 }, 0.1, textures::METAL);
            }
        }
        WOOL | EGG | MILK | ROPE => goods(&mut out, id),
        GLOWCAP => super::caves::glowcaps(&mut out, [0, 0, 0]),
        WATER_WHEEL => out = super::machines::wheel(),
        LIFT => {
            piece(&mut out, &world, [0, 0, 0], id);
            super::machines::platform(&mut out, [0, 0, 0], 0.5, [true; 4]);
        }
        ROD => {
            for i in 0..6 {
                let at = |i: i32| [0.05 + i as f32 * 0.16, 0.02 + i as f32 * 0.17 - (i * i) as f32 * 0.006, 0.5];
                beam(&mut out, at(i), at(i + 1), 0.034 - i as f32 * 0.004, 0.066 - i as f32 * 0.008, if i == 0 { textures::DARK } else { WOOD_PLANKS });
            }
            beam(&mut out, [0.2, 0.08, 0.42], [0.3, 0.08, 0.42], 0.06, 0.12, textures::METAL);
            beam(&mut out, [1.0, 0.81, 0.5], [1.03, 0.36, 0.5], 0.01, 0.02, textures::WOOL);
            beam(&mut out, [0.99, 0.28, 0.5], [1.07, 0.28, 0.5], 0.04, 0.09, textures::RED);
        }
        BOW => {
            let limb = |i: i32| { let t = i as f32 / 5.0 - 1.0; [0.16 + (1.0 - t * t) * 0.34, 0.5 + t * 0.62, 0.5] };
            for i in 0..10 {
                let thick = 0.04 - (i as f32 - 4.5).abs() * 0.004;
                beam(&mut out, limb(i), limb(i + 1), thick, thick * 2.0, if (4..6).contains(&i) { textures::DARK } else { WOOD_PLANKS });
            }
            beam(&mut out, limb(0), add(limb(10), [0.002, 0.0, 0.0]), 0.008, 0.016, textures::WOOL);
        }
        ARROW => {
            beam(&mut out, [0.08, 0.1, 0.5], [0.82, 0.84, 0.5], 0.018, 0.036, WOOD_PLANKS);
            beam(&mut out, [0.8, 0.82, 0.5], [0.95, 0.97, 0.5], 0.045, 0.06, textures::METAL);
            for (dx, dy) in [(0.05, -0.05), (-0.05, 0.05)] {
                beam(&mut out, [0.1 + dx * 0.6, 0.12 + dy * 0.6, 0.5], [0.26 + dx * 0.6, 0.28 + dy * 0.6, 0.5], 0.032, 0.03, textures::WOOL);
            }
        }
        MEAT | ROAST => {
            // A leg with its bone.
            let side = if id == MEAT { textures::RED } else { textures::HAIR };
            let mut p = Piece { out: &mut out, cell: [0, 0, 0], turn: 0, open: 0.0, hinge: 0.5, lid: 0.0 };
            for (i, h) in [0.1f32, 0.19, 0.24, 0.26, 0.24, 0.19, 0.12, 0.07].into_iter().enumerate() {
                let x = 0.08 + i as f32 * 0.075;
                p.part([x, 0.45 - h, 0.5 - h * 0.7], [x + 0.076, 0.45 + h, 0.5 + h * 0.7], side);
                p.part([x, 0.45 - h * 0.7, 0.5 - h], [x + 0.076, 0.45 + h * 0.7, 0.5 + h], side);
            }
            p.part([0.68, 0.41, 0.46], [0.92, 0.49, 0.54], textures::WOOL);
            p.part([0.9, 0.38, 0.43], [0.98, 0.52, 0.57], textures::WOOL);
        }
        HIDE => {
            let mut p = Piece { out: &mut out, cell: [0, 0, 0], turn: 0, open: 0.0, hinge: 0.5, lid: 0.0 };
            p.part([0.2, 0.0, 0.14], [0.8, 0.05, 0.86], textures::FUR);
            for (x, z) in [(0.06, 0.1), (0.7, 0.1), (0.06, 0.74), (0.7, 0.74)] {
                p.part([x, 0.0, z], [x + 0.24, 0.045, z + 0.16], textures::FUR);
            }
            p.part([0.42, 0.0, 0.02], [0.58, 0.045, 0.16], textures::FUR);
            p.part([0.44, 0.045, 0.16], [0.56, 0.065, 0.84], textures::HAIR);
        }
        FEATHER => {
            beam(&mut out, [0.1, 0.05, 0.5], [0.85, 0.95, 0.5], 0.012, 0.024, textures::DARK);
            for i in 0..6 {
                let (x, y, w) = (0.24 + i as f32 * 0.1, 0.22 + i as f32 * 0.12, 0.1 - (i as f32 - 2.0).abs() * 0.018);
                beam(&mut out, [x - w, y + w * 0.6, 0.5], [x + w, y - w * 0.2, 0.5], 0.05, 0.02, textures::WOOL);
            }
        }
        BUCKET | BUCKET_FULL => {
            // Staves that lean outwards, two hoops and a handle of rope.
            for i in 0..12 {
                let (s, c) = sin_cos(i as f32 * core::f32::consts::TAU / 12.0);
                let ring = |r: f32, y: f32| [0.5 + s * r, y, 0.5 + c * r];
                beam(&mut out, ring(0.25, 0.0), ring(0.35, 0.62), 0.085, 0.085, WOOD_PLANKS);
                let (s2, c2) = sin_cos((i + 1) as f32 * core::f32::consts::TAU / 12.0);
                let next = |r: f32, y: f32| [0.5 + s2 * r, y, 0.5 + c2 * r];
                beam(&mut out, ring(0.315, 0.14), next(0.315, 0.14), 0.025, 0.05, textures::METAL);
                beam(&mut out, ring(0.375, 0.5), next(0.375, 0.5), 0.025, 0.05, textures::METAL);
            }
            let bow = [[0.14, 0.58, 0.5], [0.2, 0.86, 0.5], [0.38, 1.0, 0.5], [0.62, 1.0, 0.5], [0.8, 0.86, 0.5], [0.86, 0.58, 0.5]];
            bow.windows(2).for_each(|w| beam(&mut out, w[0], w[1], 0.025, 0.025, textures::STRAW));
            let mut p = Piece { out: &mut out, cell: [0, 0, 0], turn: 0, open: 0.0, hinge: 0.5, lid: 0.0 };
            let (y, side) = if id == BUCKET { (0.05, WOOD_PLANKS) } else { (0.53, textures::SHIRT) };
            p.part([0.24, y, 0.32], [0.76, y + 0.02, 0.68], side);
            p.part([0.32, y, 0.24], [0.68, y + 0.02, 0.76], side);
        }
        LIGHTER => {
            // A curved steel and a flint beside it.
            let arc = [[0.12, 0.5, 0.5], [0.16, 0.72, 0.5], [0.38, 0.84, 0.5], [0.66, 0.84, 0.5], [0.88, 0.72, 0.5], [0.92, 0.5, 0.5]];
            arc.windows(2).for_each(|w| beam(&mut out, w[0], w[1], 0.04, 0.09, textures::METAL));
            beam(&mut out, [0.3, 0.2, 0.5], [0.74, 0.3, 0.5], 0.12, 0.2, COBBLESTONE);
        }
        FISH | GRILLED => fish(&mut out, id),
        GEAR => diving_gear(&mut out),
        SUIT => folded_suit(&mut out),
        ARMOUR => breastplate(&mut out),
        CHITIN => {
            // Three plates over each other.
            for i in 0..3 {
                let (y, z) = (0.08 + i as f32 * 0.14, 0.24 + i as f32 * 0.2);
                beam(&mut out, [0.16, y, z], [0.84, y, z], 0.17, 0.06, COACH);
                beam(&mut out, [0.26, y + 0.06, z], [0.74, y + 0.06, z], 0.11, 0.04, COACH);
            }
        }
        BANDAGE => {
            // A roll, with its end hanging out.
            for (half, tall) in [(0.3f32, 0.17f32), (0.25, 0.25), (0.17, 0.3)] {
                beam(&mut out, [0.5 - half, 0.32 - tall, 0.5], [0.5 + half, 0.32 - tall, 0.5], 0.2, tall * 2.0, textures::WOOL);
            }
            beam(&mut out, [0.74, 0.03, 0.5], [0.98, 0.0, 0.5], 0.2, 0.03, textures::WOOL);
            beam(&mut out, [0.44, 0.31, 0.705], [0.56, 0.31, 0.705], 0.006, 0.04, textures::RED);
            beam(&mut out, [0.48, 0.27, 0.705], [0.52, 0.27, 0.705], 0.006, 0.12, textures::RED);
        }
        WHEAT => super::crops::sheaf(&mut out),
        id if is_flower(id) => super::crops::plant(&mut out, [0, 0, 0], id),
        SAPLING | PINE_SAPLING | SEEDS => super::crops::plant(&mut out, [0, 0, 0], id),
        BREAD => super::crops::loaf(&mut out),
        ASH..=SOAP | CEMENT | GEL => ware(&mut out, id),
        FENCE => {
            let mut p = Piece { out: &mut out, cell: [0, 0, 0], turn: 0, open: 0.0, hinge: 0.5, lid: 0.0 };
            fence(&mut p, [true, false, false, false]);
            p.cell = [-1, 0, 0];
            fence(&mut p, [false, true, false, false]);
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
        GANTRY => (0..2).for_each(|y| piece(&mut out, &world, [0, y, 0], if y == 0 { GANTRY } else { block::GANTRY_HEAD + 1 })),
        GENERATOR => piece(&mut out, &world, [0, 0, 0], block::fueled(1)),
        id => piece(&mut out, &world, [0, 0, 0], half(false).max(id)),
    }
    out
}
