//! Round arches of railway bridges, with a ring of cut stones.

use alloc::vec::Vec;

use super::cells::Cells;
use super::masonry::{sheet, Mason};
use crate::block;
use crate::land::line::arch::{self, Arch, HALF, WIDE};
use crate::math::*;
use crate::world::World;

/// How high the ring is and how far it stands out of the wall.
const RING: f32 = 0.55;
const PROUD: f32 = 0.07;

/// Arches of a chunk. The cells that made steps are left to `build`.
pub fn find(world: &World, cx: i32, cz: i32, cells: &mut Cells) -> Vec<([i32; 2], Arch)> {
    if world.lines.leg(cx * 16, cz * 16).is_none() && world.lines.leg(cx * 16 + 15, cz * 16 + 15).is_none() {
        return Vec::new();
    }
    let mut found = Vec::new();
    for (x, z) in (0..256).map(|i| (cx * 16 + i % 16, cz * 16 + i / 16)) {
        let Some(arch) = world.lines.arch(x, z).filter(|a| arch::whole(world, [x, z], a)) else { continue };
        for y in arch.steps().filter(|&y| world.get_block(x, y, z) == block::COBBLESTONE) {
            cells.hide(x, y, z);
        }
        found.push(([x, z], arch));
    }
    found
}

/// Pieces of an arch over one block: closer where it gets steep.
fn cuts(along: i32, far: bool) -> Vec<f32> {
    let n = match (along.abs(), far) {
        (4, false) => 8,
        (3, false) => 4,
        (_, false) => 2,
        (4, true) => 3,
        _ => 1,
    };
    let from = along as f32 - 0.5;
    (0..=n)
        .map(|i| {
            let t = i as f32 / n as f32;
            // Towards the pillar.
            let t = if along == 4 { 1.0 - (1.0 - t) * (1.0 - t) } else if along == -4 { t * t } else { t };
            from + t
        })
        .collect()
}

pub fn build(arches: &[([i32; 2], Arch)], far: bool, out: &mut Vec<f32>) {
    for ([x, z], arch) in arches {
        let way = [[0.0, -1.0], [1.0, 0.0], [0.0, 1.0], [-1.0, 0.0]][arch.ahead];
        let foot = [*x as f32 + 0.5, 0.0, *z as f32 + 0.5];
        let along = |s: f32| s - arch.along as f32;
        // Out of the arch, across the middle of a piece or at a place.
        let lean = |s: f32| {
            let t = (s / HALF).clamp(-0.995, 0.995);
            normalize([-s / (HALF * HALF), -sqrt(1.0 - t * t) / arch::RISE, 0.0])
        };
        let cuts = cuts(arch.along, far);
        let deck = arch.y as f32 - 1.0;
        for pair in cuts.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            let (ha, hb) = (arch.height(a), arch.height(b));
            // From below.
            let long = sqrt((b - a) * (b - a) + (hb - ha) * (hb - ha));
            let start = if (b - a).abs() > (hb - ha).abs() { a + 32.0 } else { ha };
            let place = |[u, v]: [f32; 2]| {
                let t = (v - start) / long;
                let (s, n) = (a + (b - a) * t, lean(a + (b - a) * t));
                let side = u - 0.5;
                let at = [foot[0] + way[0] * along(s) - way[1] * side, ha + (hb - ha) * t, foot[2] + way[1] * along(s) + way[0] * side];
                (at, [way[0] * n[0], n[1], way[1] * n[0]])
            };
            sheet(out, &[[0.0, start], [1.0, start], [1.0, start + long], [0.0, start + long]], block::COBBLESTONE, place, |_| true);
            if arch.beside.abs() != WIDE {
                continue;
            }
            // The wall above it on the outside.
            let to = arch.beside.signum() as f32;
            let face = [-way[1] * to, way[0] * to];
            // A mason counts to the other side of where it looks.
            let turn = if (face[0] * way[1] - face[1] * way[0]) > 0.0 { 1.0 } else { -1.0 };
            let mut mason = Mason { to: out, at: [foot[0] + face[0] * 0.5, 0.0, foot[2] + face[1] * 0.5], out: face, deep: false };
            let [sa, sb] = [a, b].map(|s| along(s) * turn);
            mason.front(0.0, true, &[[sa, ha], [sb, hb], [sb, deck.max(hb)], [sa, deck.max(ha)]], block::COBBLESTONE, |_| true);
            if far {
                continue;
            }
            // The ring runs into the pillar where the wall ends.
            let over = |s: f32, h: f32| {
                let n = lean(s);
                let s = (s - n[0] * RING).clamp(-HALF, HALF);
                [along(s) * turn, h - n[1] * RING]
            };
            let (oa, ob) = (over(a, ha), over(b, hb));
            mason.front(PROUD, true, &[[sa, ha], [sb, hb], ob, oa], block::STONE, |_| true);
            for (p, q, up) in [([sa, ha], [sb, hb], -1.0f32), (oa, ob, 1.0)] {
                edge(&mut mason, p, q, up);
            }
        }
    }
}

/// The bed goes up with the rails, over its whole width.
pub fn beds(world: &World, cx: i32, cz: i32, out: &mut Vec<f32>) {
    for (x, z) in (0..256).map(|i| (cx * 16 + i % 16, cz * 16 + i / 16)) {
        let Some(y) = world.deck([x, i32::MAX - 2, z]) else { continue };
        let Some(up) = world.lines.ramp(x, z) else { continue };
        let at = |i: usize, high: bool| [(x + i as i32 % 2) as f32, (y + 1) as f32 + if high { up[i] } else { 0.0 }, (z + i as i32 / 2) as f32];
        let normal = normalize([(up[0] + up[2] - up[1] - up[3]) * 0.5, 1.0, (up[0] + up[1] - up[2] - up[3]) * 0.5]);
        let top = |[u, v]: [f32; 2]| {
            let rise = up[0] + (up[1] - up[0]) * u + (up[2] - up[0]) * v;
            (add(at(0, false), [u, rise, v]), normal)
        };
        sheet(out, &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]], block::GRAVEL, top, |_| true);
        for (a, b, [dx, dz]) in [(0, 1, [0, -1]), (2, 3, [0, 1]), (0, 2, [-1, 0]), (1, 3, [1, 0])] {
            // Where the bed ends, not towards the next step.
            if up[a] == up[b] || world.deck([x + dx, y, z + dz]).is_some() {
                continue;
            }
            let (p, q) = (at(a, false), at(b, false));
            let place = |[u, v]: [f32; 2]| ([p[0] + (q[0] - p[0]) * u, p[1] + v, p[2] + (q[2] - p[2]) * u], [dx as f32, 0.0, dz as f32]);
            sheet(out, &[[0.0, 0.0], [1.0, 0.0], [1.0, up[b]], [0.0, up[a]]], block::GRAVEL, place, |_| true);
        }
    }
}

/// The narrow side of the ring between two of its points.
fn edge(mason: &mut Mason, p: [f32; 2], q: [f32; 2], up: f32) {
    let way = [q[0] - p[0], q[1] - p[1]];
    let long = sqrt(way[0] * way[0] + way[1] * way[1]);
    if long < 0.001 {
        return;
    }
    let mut n = [-way[1] / long, way[0] / long];
    if n[1] * up < 0.0 {
        n = [-n[0], -n[1]];
    }
    let (at, [ox, oz]) = (mason.at, mason.out);
    let turn = |o: f32, side: f32, h: f32| [ox * o - oz * side, h, oz * o + ox * side];
    let place = |[u, v]: [f32; 2]| {
        let t = u / long;
        (add(at, turn(v, p[0] + way[0] * t, p[1] + way[1] * t)), turn(0.0, n[0], n[1]))
    };
    sheet(mason.to, &[[0.0, 0.0], [long, 0.0], [long, PROUD], [0.0, PROUD]], block::STONE, place, |_| true);
}
