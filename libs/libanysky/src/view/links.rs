//! Ways above and below the ground: brick viaducts, inclined lifts with their
//! rope wheels, and the vaults and portals of tunnels.

use super::ground::{fields, TILE};
use super::shape::*;
use super::skin::*;
use crate::math::*;
use crate::rules::island::{index, Ground};
use crate::rules::land::high;
use crate::rules::links::{Link, Span};
use crate::rules::World;

/// Half the width of a deck.
const WIDE: f32 = 0.50;

/// Whether this place belongs to a lift, where all stands on level platforms.
pub(super) fn on_lift(world: &World, at: V3) -> bool {
    !world.links.is_empty() && lift_at(world, at).is_some()
}
fn lift_at(world: &World, at: V3) -> Option<&Link> {
    let [x, y] = [floor(at[0]) as i32, floor(at[2]) as i32];
    crate::rules::island::inside(x, y).then(|| world.link_over(index(x, y)))?.filter(|l| l.span == Span::Lift)
}
/// Whether rock hides whatever is at this place.
pub(super) fn buried(world: &World, at: V3) -> bool {
    !world.links.is_empty() && world.height_at(at[0], at[2]) > at[1] + 0.3
}

/// A sloping plank from one edge of a field to the other, along x.
fn plank(s: &mut Shape, [h0, h1]: [f32; 2], z: f32, wide: f32, thick: f32) {
    let (n, f) = (z - wide / 2.0, z + wide / 2.0);
    let p = |x: f32, z: f32, down: f32| [x, if x < 0.0 { h0 } else { h1 } - down, z];
    let (l, r) = (-0.5, 0.5);
    s.quad([p(l, f, 0.0), p(r, f, 0.0), p(r, n, 0.0), p(l, n, 0.0)]);
    s.quad([p(l, f, thick), p(r, f, thick), p(r, f, 0.0), p(l, f, 0.0)]);
    s.quad([p(r, n, thick), p(l, n, thick), p(l, n, 0.0), p(r, n, 0.0)]);
    s.quad([p(l, n, thick), p(r, n, thick), p(r, f, thick), p(l, f, thick)]);
}

/// The links of one tile.
pub(super) fn draw(s: &mut Shape, world: &World, tile: [i32; 2]) {
    if world.links.is_empty() {
        return;
    }
    let mine: alloc::vec::Vec<[i32; 2]> = fields(tile).collect();
    debug_assert!(mine.len() as i32 == TILE * TILE);
    for link in &world.links {
        let [a, b] = link.ends();
        let inner = link.inner();
        let step = [(b[0] - a[0]).signum(), (b[1] - a[1]).signum()];
        let turn = turned(1, atan2(-step[1] as f32, step[0] as f32));
        for (k, [x, y]) in inner.iter().copied().enumerate().filter(|(_, p)| mine.contains(p)) {
            let (cx, cz) = (x as f32 + 0.5, y as f32 + 0.5);
            let at = |far: f32| world.link_height(link, cx + step[0] as f32 * far, cz + step[1] as f32 * far);
            // A little inside, so that a height belongs to this field.
            let h = [at(-0.499), at(0.499)];
            let ends = [k == 0, k + 1 == inner.len()];
            s.within(mul(&moved([cx, 0.0, cz]), &turn), |s| match link.span {
                Span::Viaduct => {
                    let ground = |far: f32| {
                        let field = world.field(x + step[0] * far as i32, y + step[1] * far as i32);
                        (field.ground != Ground::Sky).then(|| world.height_at(cx + step[0] as f32 * far * 0.45, cz + step[1] as f32 * far * 0.45))
                    };
                    viaduct(s, h, k, ends, [ground(-1.0), ground(0.0), ground(1.0)]);
                }
                Span::Lift => lift(s, h, k, ends, world.height_at(cx, cz)),
                Span::Tunnel => tunnel(s, h, ends, world.deep(link, [x, y]), super::ground::turf_paint(world, x, y)),
            });
        }
    }
}

fn viaduct(s: &mut Shape, h: [f32; 2], k: usize, ends: [bool; 2], ground: [Option<f32>; 3]) {
    s.paint([0.42, 0.41, 0.40, 0.0]).of(COBBLE);
    plank(s, [h[0] + 0.022, h[1] + 0.022], 0.0, 2.0 * WIDE, 0.02);
    s.paint(SOOT_BRICK);
    plank(s, h, 0.0, 2.0 * WIDE + 0.10, 0.16);
    s.paint(STONE).of(ASHLAR);
    for z in [-1.0, 1.0] {
        plank(s, [h[0] - 0.015, h[1] - 0.015], z * (WIDE + 0.045), 0.10, 0.05);
        // The rail with its posts.
        s.paint(IRON);
        plank(s, [h[0] + 0.24, h[1] + 0.24], z * (WIDE + 0.03), 0.028, 0.028);
        plank(s, [h[0] + 0.12, h[1] + 0.12], z * (WIDE + 0.03), 0.018, 0.018);
        for x in [-0.36, -0.12, 0.12, 0.36] {
            s.block([x, mix(h[0], h[1], x + 0.5), z * (WIDE + 0.03)], [0.026, 0.23, 0.026]);
        }
        if k % 3 == 1 {
            let y = mix(h[0], h[1], 0.5);
            s.paint(BRASS).post([0.0, y, z * (WIDE + 0.05)], 0.42, 0.018, 6).paint(LAMP).ball([0.0, y + 0.46, z * (WIDE + 0.05)], [0.045, 0.055, 0.045], 8);
        }
        s.paint(STONE).of(ASHLAR);
    }
    // Piers stand between every second pair of fields, arches in between.
    let near = k % 2 == 0;
    let (pier, foot) = if near { (-0.5, ground[0].or(ground[1])) } else { (0.5, ground[2].or(ground[1])) };
    let last = if near { ends[0] } else { ends[1] };
    let under = if near { h[0] } else { h[1] } - 0.16;
    let Some(foot) = foot.map(|f| f.min(ground[1].unwrap_or(f))) else {
        // Above the sky a truss of iron carries it.
        s.paint(IRON);
        for z in [-0.42, 0.42] {
            let (a, b) = (h[0] - 0.16, h[1] - 0.16);
            s.tube([-0.5, a - 0.34, z], [0.5, b - 0.34, z], 0.028, 0.028, 6).tube([-0.5, a - 0.34, z], [0.0, (a + b) / 2.0, z], 0.022, 0.022, 5).tube([0.0, (a + b) / 2.0, z], [0.5, b - 0.34, z], 0.022, 0.022, 5);
            s.paint(BRASS).ball([-0.5, a - 0.34, z], [0.04; 3], 6).paint(IRON);
        }
        return;
    };
    let deep = under - foot;
    if deep < 0.12 {
        s.paint(SOOT_BRICK).block([0.0, foot - 0.3, 0.0], [1.0, (h[0].min(h[1]) - 0.16 - foot + 0.3).max(0.1), 2.0 * WIDE]);
        return;
    }
    if !last {
        for z in [-0.40, 0.40] {
            s.paint(SOOT_BRICK).block([pier, foot - 0.4, z], [0.26, deep + 0.4, 0.22]);
            s.paint(STONE).of(ASHLAR).block([pier, foot - 0.1, z], [0.34, 0.22, 0.28]);
        }
    }
    // Half an arch from the pier to the middle, eight stones long.
    let rise = (deep * 0.8).min(0.8);
    let sign = if near { 1.0 } else { -1.0 };
    let point = |i: usize| {
        let a = PI / 2.0 * i as f32 / 8.0;
        let x = sin(a);
        // `x` runs from the pier to the far edge of this field.
        [pier + sign * (1.0 - cos(a)), mix(under, if near { h[1] } else { h[0] } - 0.16, 1.0 - cos(a)) - rise * (1.0 - x) - 0.03]
    };
    for i in 0..8 {
        let (mut p, mut q) = (point(i), point(i + 1));
        if !near {
            core::mem::swap(&mut p, &mut q);
        }
        let top = |x: f32| mix(h[0], h[1], x + 0.5) - 0.15;
        s.paint(SOOT_BRICK);
        for (z, front) in [(WIDE, true), (-WIDE, false)] {
            let face = [[p[0], p[1], z], [q[0], q[1], z], [q[0], top(q[0]), z], [p[0], top(p[0]), z]];
            s.quad(if front { face } else { [face[1], face[0], face[3], face[2]] });
        }
        s.paint(STONE).of(ASHLAR).quad([[p[0], p[1], -WIDE], [q[0], q[1], -WIDE], [q[0], q[1], WIDE], [p[0], p[1], WIDE]]);
        if i % 2 == 0 {
            let m = [(p[0] + q[0]) / 2.0, (p[1] + q[1]) / 2.0];
            for z in [-WIDE - 0.01, WIDE + 0.01] {
                s.paint(STONE).of(ASHLAR).block([m[0], m[1] - 0.02, z], [0.09, 0.09, 0.03]);
            }
        }
    }
}

fn lift(s: &mut Shape, h: [f32; 2], k: usize, ends: [bool; 2], ground: f32) {
    let up = h[1] >= h[0];
    s.paint(DARK_WOOD);
    let sleepers = if s.far() { 3 } else { 6 };
    for i in 0..sleepers {
        let x = (i as f32 + 0.5) / sleepers as f32 - 0.5;
        s.block([x, mix(h[0], h[1], x + 0.5) - 0.02, 0.0], [0.07, 0.05, 0.98]);
    }
    for z in [-0.38, -0.12, 0.12, 0.38] {
        s.paint(STEEL);
        plank(s, [h[0] + 0.07, h[1] + 0.07], z, 0.035, 0.05);
    }
    for z in [-0.25, 0.25] {
        // The rope runs over small wheels.
        s.paint(COAL).tube([-0.5, h[0] + 0.05, z], [0.5, h[1] + 0.05, z], 0.012, 0.012, 5);
        s.paint(BRASS).tube([0.0, mix(h[0], h[1], 0.5) + 0.03, z - 0.05], [0.0, mix(h[0], h[1], 0.5) + 0.03, z + 0.05], 0.03, 0.03, 8);
    }
    // Trestles where the rails leave the ground.
    let mid = (h[0] + h[1]) / 2.0;
    if mid - ground > 0.12 || k % 2 == 0 {
        s.paint(DARK_WOOD);
        for z in [-0.44, 0.44] {
            s.tube([0.0, ground - 0.3, z * 1.12], [0.0, mid, z], 0.035, 0.03, 6);
        }
        s.block([0.0, mid - 0.09, 0.0], [0.07, 0.07, 1.0]);
    }
    for (end, x, y, top) in [(ends[0], -0.42, h[0], !up), (ends[1], 0.42, h[1], up)] {
        if !end {
            continue;
        }
        // The frame at the end, above it hangs the wheel of the rope.
        let tall = if top { 1.05 } else { 0.62 };
        for z in [-0.56, 0.56] {
            s.paint(IRON).block([x, y - 0.25, z], [0.09, tall + 0.25, 0.09]);
            s.paint(BRASS).block([x, y + tall - 0.04, z], [0.13, 0.06, 0.13]).paint(LAMP).ball([x, y + tall + 0.08, z], [0.045, 0.055, 0.045], 8);
        }
        s.paint(IRON).block([x, y + tall - 0.13, 0.0], [0.07, 0.08, 1.12]);
        if top {
            s.paint(BOILER).tube([x, y + 0.30, -0.85], [x, y + 0.30, -0.62], 0.17, 0.17, 12).paint(BRASS).ring([x, y + tall - 0.09, -0.30], 0.02, 0.02, 6);
            s.paint(IRON).block([x, y - 0.25, -0.74], [0.36, 0.40, 0.26]).paint(COPPER).post([x + 0.10, y + 0.3, -0.76], 0.55, 0.035, 8);
        }
    }
}

/// The vault where it looks out of the rock, and its black mouths.
fn tunnel(s: &mut Shape, h: [f32; 2], ends: [bool; 2], deep: bool, turf: Paint) {
    const N: usize = 9;
    let arch = |i: usize, r: f32| {
        // Upright walls first, then round.
        let a = PI * i as f32 / N as f32;
        [-cos(a) * r, 0.34 + sin(a) * r * 0.95]
    };
    if !deep {
        for i in 0..N {
            let (p, q) = (arch(i, 0.62), arch(i + 1, 0.62));
            s.paint(STONE).of(ASHLAR).quad([[-0.5, h[0] + p[1], p[0]], [0.5, h[1] + p[1], p[0]], [0.5, h[1] + q[1], q[0]], [-0.5, h[0] + q[1], q[0]]]);
        }
        for z in [-0.62, 0.62] {
            let mut wall = [[-0.5, h[0] - 0.2, z], [0.5, h[1] - 0.2, z], [0.5, h[1] + 0.34, z], [-0.5, h[0] + 0.34, z]];
            if z < 0.0 {
                wall = [wall[1], wall[0], wall[3], wall[2]];
            }
            s.quad(wall);
        }
    }
    for (end, x, y, out) in [(ends[0], -0.5, h[0], -1.0f32), (ends[1], 0.5, h[1], 1.0)] {
        if !end {
            continue;
        }
        s.within(mul(&moved([x, y, 0.0]), &turned(1, if out > 0.0 { PI / 2.0 } else { -PI / 2.0 })), |s| {
            // Here +z looks out of the hill. Behind the face earth lies on the
            // vault until the slope covers it.
            let peak = [0.0, 0.3, if deep { -1.5 } else { -0.1 }];
            for i in 0..N {
                let (p, q) = (arch(i, 0.47), arch(i + 1, 0.47));
                s.paint([0.02, 0.02, 0.025, 0.0]).of(PLAIN).tri([[0.0, 0.0, 0.03], [q[0], q[1], 0.03], [p[0], p[1], 0.03]], [[0.0, 0.0, 1.0]; 3]);
                let (a, b) = (arch(i, 0.70), arch(i + 1, 0.70));
                let tone = if i % 2 == 0 { STONE } else { [0.50, 0.49, 0.46, 0.0] };
                s.paint(tone).of(ASHLAR).quad([[q[0], q[1], 0.07], [p[0], p[1], 0.07], [a[0], a[1], 0.07], [b[0], b[1], 0.07]]);
                s.quad([[b[0], b[1], 0.07], [a[0], a[1], 0.07], [a[0], a[1], -0.1], [b[0], b[1], -0.1]]);
                let n = |c: [f32; 2]| normalize([c[0], c[1], -0.6]);
                s.paint(turf).of(GRASS).tri([[a[0], a[1] - 0.02, -0.1], [b[0], b[1] - 0.02, -0.1], peak], [n(a), n(b), [0.0, 0.8, -0.6]]);
                s.quad([[p[0], p[1], 0.07], [q[0], q[1], 0.07], [q[0], q[1], -0.02], [p[0], p[1], -0.02]]);
            }
            let (l, r) = (-0.47, 0.47);
            s.paint([0.02, 0.02, 0.025, 0.0]).of(PLAIN).quad([[l, 0.0, 0.029], [r, 0.0, 0.029], [r, 0.34, 0.029], [l, 0.34, 0.029]]);
            for x in [-0.585, 0.585] {
                s.paint(STONE).of(ASHLAR).block([x, -0.1, 0.0], [0.24, 0.44, 0.16]);
                s.paint(IRON).block([x, 0.46, 0.09], [0.03, 0.03, 0.10]).paint(LAMP).ball([x, 0.42, 0.15], [0.045, 0.06, 0.045], 8);
            }
            // The keystone with a gear of brass.
            s.paint(STONE).block([0.0, 0.76, 0.0], [0.18, 0.30, 0.18]);
            s.within(moved([0.0, 0.91, 0.10]), |s| { s.paint(BRASS).gear(0.085, 0.03, 8); });
        });
    }
}

/// What turns at the lifts while somebody looks.
pub(super) fn moving(s: &mut Shape, world: &World, t: f32, dot: impl Fn(V3) -> Option<f32>) {
    for link in world.links.iter().filter(|l| l.span == Span::Lift) {
        let ends = link.ends();
        let tall = ends.map(|[x, y]| high(world.corners(x, y)[0]));
        let (top, below) = if tall[1] >= tall[0] { (1, 0) } else { (0, 1) };
        let step = [0, 1].map(|k| (ends[top][k] - ends[below][k]).signum() as f32);
        let at = [ends[top][0] as f32 + 0.5 - step[0] * 0.58, tall[top], ends[top][1] as f32 + 0.5 - step[1] * 0.58];
        let Some(dot) = dot(at) else { continue };
        s.dot = dot;
        let busy = world.all().flat_map(|(_, b)| b.carts.iter().filter(|c| c.trip != crate::rules::carts::Trip::Idle).filter_map(|c| b.reach.iter().find(|r| r.0 == c.other))).any(|r| r.2.contains(&ends[top]) && r.2.contains(&ends[below]));
        let run = if busy { t * 2.4 } else { 0.0 };
        let mut turn = atan2(-step[1], step[0]);
        if link.from as usize == index(ends[top][0], ends[top][1]) {
            // The frame was built from the other end.
            turn += PI;
        }
        s.within(mul(&moved(at), &turned(1, turn)), |s| {
            for (z, k) in [(-0.25, 1.0), (0.25, -1.0)] {
                s.within(mul(&moved([0.0, 0.92, z]), &turned(2, run * k)), |s| { s.paint(IRON).wheel(0.20, 0.05, 6); });
            }
            s.within(mul(&moved([0.0, 0.30, -0.92]), &turned(2, run * 1.7)), |s| { s.paint(BRASS).gear(0.24, 0.05, 14); });
        });
    }
}

/// The level platform below a cart on a lift.
pub(super) fn platform(s: &mut Shape, world: &World, at: V3, turn: f32) {
    let Some(link) = lift_at(world, at) else { return };
    let (dx, dz) = (cos(turn), -sin(turn));
    let rise = (world.link_height(link, at[0] + dx * 0.2, at[2] + dz * 0.2) - world.link_height(link, at[0] - dx * 0.2, at[2] - dz * 0.2)) / 0.4;
    s.within(mul(&moved(at), &turned(1, turn)), |s| {
        s.paint(WOOD).block([0.0, -0.06, 0.0], [0.86, 0.04, 0.36]).paint(BRASS).block([0.0, -0.075, 0.0], [0.90, 0.025, 0.39]);
        for x in [-0.32, 0.32] {
            let deep = 0.30 * rise.abs() - x * rise;
            s.paint(IRON).block([x, -0.07 - deep, 0.0], [0.06, deep, 0.30]);
            for z in [-0.13, 0.13] {
                s.tube([x, -deep - 0.02, z - 0.02], [x, -deep - 0.02, z + 0.02], 0.055, 0.055, 8);
            }
        }
    });
}
