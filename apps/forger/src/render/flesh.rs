//! Round shapes for everything that lives: tubes through rings, with smooth
//! light around them.

pub(super) use super::skin::{Ring, Stand};
use super::movers::Movers;
use crate::math::*;
use crate::mesh::FLOATS_PER_VERTEX;
use crate::textures;

/// Move backwards relative to the hips at ground speed until the foot
/// lifts. The cubic return matches that speed at both ends of the swing.
pub(super) fn contact(cycle: f32, walking: f32, period: f32) -> (f32, f32) {
    let t = cycle - floor(cycle) as f32;
    let u = ((t - 0.58) / 0.42).max(0.0);
    let sweep = u * u * (3.0 - 2.0 * u);
    let arch = 4.0 * u * (1.0 - u);
    (walking * period * (t - 0.29 - sweep), walking * arch * arch)
}

impl Movers {
    /// Place the sole independently of hip sway. A vertical last ring
    /// keeps the entire sole on the supporting plane during contact.
    pub(super) fn planted(&mut self, on: &Stand, hip: V3, thick: V3,
        (sweep, lift): (f32, f32), bob: f32, ids: [crate::block::Id; 2]) {
        let foot = [hip[0], hip[1] * 0.15 * lift - bob, hip[2] + sweep];
        let knee = add(scale(add(hip, foot), 0.5), [0., 0., -hip[1] * 0.22 * lift]);
        let shin = |k| add(knee, scale(sub(foot, knee), k));
        self.tube(on, &[
            (add(hip, [0., thick[0] * 0.9, 0.]), thick[0] * 0.8, thick[0]),
            (hip, thick[0], thick[0] * 1.25), (knee, thick[1], thick[1] * 1.1),
            (shin(0.45), thick[2], thick[2]), (shin(0.82), thick[2] * 1.1, thick[2] * 1.1)
        ], ids[0], 0.);
        self.tube(on, &[
            (shin(0.76), thick[2] * 1.05, thick[2] * 1.05),
            (add(foot, [0., hip[1] * 0.045, 0.]), thick[2] * 1.4, thick[2] * 1.55),
            (foot, thick[2] * 1.45, thick[2] * 1.6)
        ], ids[1], 0.);
    }

    /// A skin over rings. `rough` makes wool of it. Both ends are closed.
    pub(super) fn tube(&mut self, on: &Stand, rings: &[Ring], id: crate::block::Id, rough: f32) {
        let (u0, v0, u1, v1) = textures::block_uv(if on.hurt { textures::RED } else { id });
        let from = self.vertices.len() / FLOATS_PER_VERTEX;
        self.skin.tube(&mut self.vertices, on, rings, [u0, v0, u1, v1], rough);
        if let Some(coat) = self.grains.coat {
            let tone = if on.hurt { [0.82, 0.24, 0.20] } else { coat.tone };
            let thick = rings.iter().map(|r| r.1.min(r.2)).fold(0.0, f32::max) * on.size;
            let kind = coat.kind(thick);
            self.skin.grain(on.size, rings, kind, tone, &mut self.grains.list);
            let to = self.vertices.len() / FLOATS_PER_VERTEX;
            self.grains.close(from, to);
            if kind > floor(kind) as f32 + 0.005 {
                self.grains.grow(on.pos, from, to);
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
