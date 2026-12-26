//! Round shapes for everything that lives: tubes through rings, with smooth
//! light around them.

use alloc::vec::Vec;

use super::movers::Movers;
use crate::math::*;
use crate::textures;

/// Where a figure stands, how large it is and what it looks like when hit.
pub(super) struct Stand {
    pub pos: V3,
    pub turn: Turn,
    pub size: f32,
    pub hurt: bool,
    /// Corners around a tube, fewer from afar.
    pub sides: usize,
}

/// One ring: its middle, half of the width and half of the height.
pub(super) type Ring = (V3, f32, f32);

/// The way through a tile and back, so that no seam shows.
fn there_and_back(t: f32) -> f32 {
    let t = t - 2.0 * floor(t * 0.5) as f32;
    if t > 1.0 { 2.0 - t } else { t }
}

impl Movers {
    /// A skin over rings. `rough` makes wool of it. Both ends are closed.
    pub(super) fn tube(&mut self, on: &Stand, rings: &[Ring], id: crate::block::Id, rough: f32) {
        let id = if on.hurt { textures::RED } else { id };
        let (u0, v0, u1, v1) = textures::block_uv(id);
        // From far away the ends and the middle make the shape.
        let few: Vec<Ring>;
        let rings = if on.sides < 5 && rings.len() > 4 {
            few = rings.iter().enumerate().filter(|(i, _)| i % 2 == 0 || i + 1 == rings.len()).map(|(_, r)| *r).collect();
            &few
        } else {
            rings
        };
        let (count, sides) = (rings.len(), on.sides);
        let mut points: Vec<(V3, V3, [f32; 2])> = Vec::with_capacity(count * (sides + 1));
        let mut way = 0.0;
        for (i, &(at, wide, high)) in rings.iter().enumerate() {
            let (before, after) = (rings[i.saturating_sub(1)], rings[(i + 1).min(count - 1)]);
            let along = normalize(sub(after.0, before.0));
            let side = [1.0, 0.0, 0.0];
            // Tubes that go sideways need another direction.
            let up = if along[0].abs() > 0.8 { normalize(cross(along, [0.0, 0.0, 1.0])) } else { normalize(cross(side, along)) };
            let right = cross(along, up);
            let long = length(sub(after.0, before.0)).max(0.001);
            let slope = (before.1 + before.2 - after.1 - after.2) * 0.5 / long;
            way += length(sub(at, before.0));
            for k in 0..=sides {
                let (s, c) = sin_cos((k % sides) as f32 / sides as f32 * core::f32::consts::TAU);
                let bump = if rough > 0.0 { 1.0 + rough * sin_cos((k % sides) as f32 * 2.7 + i as f32 * 4.1).0 } else { 1.0 };
                let p = add(at, add(scale(right, c * wide * bump), scale(up, s * high * bump)));
                let n = add(add(scale(right, c / wide.max(0.004)), scale(up, s / high.max(0.004))), [0.0; 3]);
                let n = normalize(add(normalize(n), scale(along, slope.clamp(-3.0, 3.0))));
                // Hair hangs down, so it goes around a body and not along.
                let u = there_and_back(way * 1.6);
                let v = there_and_back(k as f32 / sides as f32 * if wide > 0.15 { 4.0 } else { 2.0 });
                points.push((add(on.pos, on.turn.apply(scale(p, on.size))), on.turn.apply(n), [-(u0 + (u1 - u0) * u), v0 + (v1 - v0) * v]));
            }
        }
        let row = sides + 1;
        for i in 0..count - 1 {
            for k in 0..sides {
                let [a, b, c, d] = [i * row + k, i * row + k + 1, (i + 1) * row + k + 1, (i + 1) * row + k];
                for n in [a, b, c, a, c, d] {
                    let (p, normal, uv) = points[n];
                    self.vertex(p, uv, 0.95, normal, 0.0);
                }
            }
        }
        for (end, first) in [(0, true), (count - 1, false)] {
            let next = if first { 1 } else { count - 2 };
            let out = normalize(sub(rings[end].0, rings[next].0));
            let normal = on.turn.apply(out);
            let middle = add(on.pos, on.turn.apply(scale(rings[end].0, on.size)));
            for k in 0..sides {
                let (a, b) = (points[end * row + k], points[end * row + k + 1]);
                let (a, b) = if first { (b, a) } else { (a, b) };
                self.vertex(middle, a.2, 0.95, normal, 0.0);
                self.vertex(a.0, a.2, 0.95, normal, 0.0);
                self.vertex(b.0, b.2, 0.95, normal, 0.0);
            }
        }
    }

    /// An egg around a place, for eyes, noses and wings.
    pub(super) fn bead(&mut self, on: &Stand, at: V3, half: V3, id: crate::block::Id) {
        let ring = |k: f32, r: f32| (add(at, [0.0, 0.0, half[2] * k]), half[0] * r, half[1] * r);
        self.tube(on, &[ring(-0.95, 0.3), ring(-0.6, 0.8), ring(0.0, 1.0), ring(0.6, 0.8), ring(0.95, 0.3)], id, 0.0);
    }

    /// A leg with a knee, and a hoof or a foot at its end. `swing` moves the
    /// hip, the knee gives way while the leg goes forward.
    pub(super) fn leg(&mut self, on: &Stand, hip: V3, long: f32, thick: [f32; 3], swing: f32, forward: f32, ids: [crate::block::Id; 2]) {
        let bend = forward.max(0.0) * 1.0;
        let part = long * 0.5;
        let (s, c) = sin_cos(swing);
        let knee = add(hip, [0.0, -part * c, -part * s]);
        let (s, c) = sin_cos(swing - bend);
        let below = |k: f32| add(knee, [0.0, -part * k * c, -part * k * s]);
        self.tube(on, &[(add(hip, [0.0, thick[0] * 0.9, 0.0]), thick[0] * 0.8, thick[0]), (hip, thick[0], thick[0] * 1.25), (knee, thick[1], thick[1] * 1.1), (below(0.45), thick[2], thick[2]), (below(0.82), thick[2] * 1.1, thick[2] * 1.1)], ids[0], 0.0);
        self.tube(on, &[(below(0.76), thick[2] * 1.05, thick[2] * 1.05), (below(1.0), thick[2] * 1.45, thick[2] * 1.6)], ids[1], 0.0);
    }

    /// The same leg folded under somebody who lies there.
    pub(super) fn folded(&mut self, on: &Stand, hip: V3, long: f32, thick: [f32; 3], ids: [crate::block::Id; 2]) {
        let out = if hip[0] < 0.0 { -1.0 } else { 1.0 };
        let knee = add(hip, [out * thick[0] * 0.7, -long * 0.1, -long * 0.36]);
        let foot = add(hip, [out * thick[0] * 1.0, -long * 0.16, long * 0.12]);
        self.tube(on, &[(hip, thick[0], thick[0] * 1.2), (knee, thick[1] * 1.15, thick[1] * 1.15), (add(knee, [0.0, -0.01, thick[1]]), thick[2], thick[2]), (foot, thick[2], thick[2])], ids[0], 0.0);
        self.bead(on, foot, [thick[2] * 1.3, thick[2] * 1.2, thick[2] * 1.7], ids[1]);
    }
}
