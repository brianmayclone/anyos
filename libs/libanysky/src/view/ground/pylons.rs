//! Brass collars hold a tapered iron lattice together. A red beacon above the
//! insulators and luminous warning balls along long spans stand out at night.

use crate::math::*;
use crate::rules::World;
use crate::view::shape::*;

pub const MAST_HEIGHT: f32 = 4.5;
const WIRE: f32 = 4.0;
const RED: Paint = [1.0, 0.055, 0.018, 1.98];

pub(super) fn field(s: &mut Shape, world: &World, x: i32, y: i32) {
    let at = [x as f32 + 0.5, 0.0, y as f32 + 0.5];
    s.within(moved(at), |s| {
        tower(s);
        for [a, b] in world.spans(x, y) {
            // Only one end owns the mesh, even across tile boundaries.
            if [a, b] > [x, y] {
                wires(s, [(a - x) as f32, 0.0, (b - y) as f32]);
            }
        }
    });
}

pub(crate) fn tower(s: &mut Shape) {
    s.paint(STONE).taper([0.0; 3], [0.88, 0.16, 0.88], 0.9);
    s.paint(COPPER).post([0.0, 0.16, 0.0], 3.38, 0.07, 6);
    for (h, r) in [(0.16, 0.36), (1.26, 0.27), (2.36, 0.18)] {
        s.paint(BRASS)
            .block([0.0, h, 0.0], [2.0 * r + 0.08, 0.06, 2.0 * r + 0.08]);
        for a in [-1.0, 1.0] {
            for b in [-1.0, 1.0] {
                let foot = [a * r, h, b * r];
                let head = [a * (r - 0.09), h + 1.1, b * (r - 0.09)];
                s.paint(IRON).tube(foot, head, 0.047, 0.035, 4);
                if !s.far() {
                    s.paint(VERDIGRIS)
                        .tube(foot, [-head[0], head[1], head[2]], 0.021, 0.021, 4);
                    s.tube(foot, [head[0], head[1], -head[2]], 0.021, 0.021, 4);
                }
            }
        }
    }
    s.paint(BRASS).block([0.0, 3.46, 0.0], [0.36, 0.08, 0.36]);
    s.paint(COPPER).post([0.0, 3.5, 0.0], 0.72, 0.067, 8);
    for h in [WIRE - 0.35, WIRE] {
        s.paint(PLASTER).post([0.0, h - 0.08, 0.0], 0.15, 0.1, 6);
        s.paint(BRASS).post([0.0, h, 0.0], 0.045, 0.18, 8);
    }
    s.paint(VERDIGRIS).post([0.0, 4.15, 0.0], 0.08, 0.15, 8);
    s.paint(RED).ball([0.0, 4.33, 0.0], [0.115, 0.14, 0.115], 6);
    s.paint(BRASS).dome([0.0, 4.43, 0.0], [0.13, 0.06, 0.13], 8);
}

fn wires(s: &mut Shape, to: V3) {
    let distance = length(to);
    let steps = if s.far() { 4 } else { 8 };
    let point = |t: f32, height| {
        let mut p = scale(to, t);
        p[1] = height - 0.18 * distance * t * (1.0 - t);
        p
    };
    for h in [WIRE, WIRE - 0.35] {
        let mut prev = point(0.0, h);
        for i in 1..=steps {
            let next = point(i as f32 / steps as f32, h);
            s.paint(COAL).tube(prev, next, 0.024, 0.024, 4);
            prev = next;
        }
    }
    if distance >= 8.0 {
        let count = if distance >= 12.0 { 3 } else { 1 };
        for i in 1..=count {
            let t = i as f32 / (count + 1) as f32;
            let mut axis = to;
            axis[1] = 0.18 * distance * (2.0 * t - 1.0);
            lantern(s, point(t, WIRE), normalize(axis), if i == 2 { LAMP } else { FIRE });
        }
    }
}

/// A glass globe clamped to the local slope of the wire. The curved stays
/// run between the two gland nuts, clear of the luminous glass.
fn lantern(s: &mut Shape, center: V3, axis: V3, light: Paint) {
    let along = |d| add(center, scale(axis, d));
    s.paint(light).ball(center, [0.17; 3], 10);
    for end in [-1.0, 1.0] {
        s.paint(COPPER).tube(along(end * 0.135), along(end * 0.20), 0.134, 0.085, 10);
        s.paint(BRASS).tube(along(end * 0.20), along(end * 0.255), 0.082, 0.082, 6);
        s.paint(VERDIGRIS).tube(along(end * 0.255), along(end * 0.29), 0.052, 0.04, 8);
    }
    if s.far() { return; }
    let side = normalize([-axis[2], 0.0, axis[0]]);
    let up = cross(side, axis);
    for rib in 0..6 {
        let angle = TAU * rib as f32 / 6.0;
        let radial = add(scale(up, cos(angle)), scale(side, sin(angle)));
        let waist = add(center, scale(radial, 0.19));
        for end in [-1.0, 1.0] {
            let shoulder = add(along(end * 0.087), scale(radial, 0.17));
            let rim = add(along(end * 0.14), scale(radial, 0.124));
            s.paint(BRASS).tube(waist, shoulder, 0.014, 0.014, 4)
                .tube(shoulder, rim, 0.014, 0.018, 4);
        }
        let next = angle + TAU / 6.0;
        let arc = |a| add(center, add(scale(up, 0.19 * cos(a)), scale(side, 0.19 * sin(a))));
        let mid = arc((angle + next) * 0.5);
        s.paint(COPPER).tube(waist, mid, 0.019, 0.019, 5)
            .tube(mid, arc(next), 0.019, 0.019, 5);
        s.paint(BRASS).ball(waist, [0.026; 3], 5);
    }
}
