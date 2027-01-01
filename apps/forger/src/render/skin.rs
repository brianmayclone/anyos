//! Skins over rings, the round shapes of everything that lives. Each picture
//! needs tens of thousands of corners, so whatever is the same all around a
//! ring or for all rings is reckoned once.

use alloc::vec::Vec;

use crate::math::*;

/// Numbers of one corner: place, texture, light, direction, see-through.
const CORNER: usize = 10;
const LIGHT: f32 = 0.95;

/// Where a figure stands, how large it is and what it looks like when hit.
pub struct Stand {
    pub pos: V3,
    pub turn: Turn,
    pub size: f32,
    pub hurt: bool,
    /// Corners around a tube, fewer from afar.
    pub sides: usize,
}

/// One ring: its middle, half of the width and half of the height.
pub type Ring = (V3, f32, f32);

/// One corner around a ring.
struct Round {
    sin: f32,
    cos: f32,
    /// Across the tile, on thin and on thick rings.
    across: [f32; 2],
}

/// Tables and room that are kept from one tube to the next.
#[derive(Default)]
pub struct Skin {
    round: Vec<Round>,
    corners: Vec<[f32; CORNER]>,
    /// Way of the strands at each ring, and metres to it.
    strands: Vec<[f32; 4]>,
    few: Vec<Ring>,
}

/// The way through a tile and back, so that no seam shows.
pub(super) fn there_and_back(t: f32) -> f32 {
    let t = t - 2.0 * floor(t * 0.5) as f32;
    if t > 1.0 { 2.0 - t } else { t }
}

fn corner(p: V3, uv: [f32; 2], n: V3) -> [f32; CORNER] {
    [p[0], p[1], p[2], uv[0], uv[1], LIGHT, n[0], n[1], n[2], 0.0]
}

impl Skin {
    /// Everything that only depends on the number of corners.
    fn divide(&mut self, sides: usize) {
        if self.round.len() == sides + 1 {
            return;
        }
        self.round.clear();
        self.round.extend((0..=sides).map(|k| {
            let (sin, cos) = sin_cos((k % sides) as f32 / sides as f32 * core::f32::consts::TAU);
            let part = k as f32 / sides as f32;
            Round { sin, cos, across: [2.0, 4.0].map(|times| there_and_back(part * times)) }
        }));
    }

    /// A skin over rings with a tile of the atlas `[u0, v0, u1, v1]`. `rough`
    /// makes wool of it. Both ends are closed.
    pub fn tube(&mut self, out: &mut Vec<f32>, on: &Stand, rings: &[Ring], [u0, v0, u1, v1]: [f32; 4], rough: f32) {
        let mut few = core::mem::take(&mut self.few);
        // From far away the ends and the middle make the shape.
        let rings = if on.sides < 5 && rings.len() > 4 {
            few.clear();
            few.extend(rings.iter().enumerate().filter(|(i, _)| i % 2 == 0 || i + 1 == rings.len()).map(|(_, r)| *r));
            &few[..]
        } else {
            rings
        };
        let (count, sides) = (rings.len(), on.sides);
        self.divide(sides);
        self.corners.clear();
        self.strands.clear();
        let mut way = 0.0;
        for (i, &(at, wide, high)) in rings.iter().enumerate() {
            let (before, after) = (rings[i.saturating_sub(1)], rings[(i + 1).min(count - 1)]);
            let along = normalize(sub(after.0, before.0));
            // Tubes that go sideways need another direction.
            let up = if along[0].abs() > 0.8 { normalize(cross(along, [0.0, 0.0, 1.0])) } else { normalize(cross([1.0, 0.0, 0.0], along)) };
            let right = cross(along, up);
            let long = length(sub(after.0, before.0)).max(0.001);
            let slope = (before.1 + before.2 - after.1 - after.2) * 0.5 / long;
            let lean = scale(along, slope.clamp(-3.0, 3.0));
            way += length(sub(at, before.0));
            let strand = on.turn.apply(along);
            self.strands.push([strand[0], strand[1], strand[2], way * on.size]);
            // Hair hangs down, so it goes around a body and not along.
            let u = -(u0 + (u1 - u0) * there_and_back(way * 1.6));
            let (thin, flat) = (wide.max(0.004), high.max(0.004));
            for (k, r) in self.round.iter().enumerate() {
                let bump = if rough > 0.0 { 1.0 + rough * sin_cos((k % sides) as f32 * 2.7 + i as f32 * 4.1).0 } else { 1.0 };
                let p = add(at, add(scale(right, r.cos * wide * bump), scale(up, r.sin * high * bump)));
                let n = add(scale(right, r.cos / thin), scale(up, r.sin / flat));
                let n = normalize(add(normalize(n), lean));
                let v = v0 + (v1 - v0) * r.across[(wide > 0.15) as usize];
                self.corners.push(corner(add(on.pos, on.turn.apply(scale(p, on.size))), [u, v], on.turn.apply(n)));
            }
        }
        out.reserve(((count - 1) * sides * 6 + sides * 6) * CORNER);
        let row = sides + 1;
        for i in 0..count - 1 {
            let (this, next) = (&self.corners[i * row..][..row], &self.corners[(i + 1) * row..][..row]);
            for k in 0..sides {
                // Counterclockwise from outside, the other side is not drawn.
                for c in [&this[k], &next[k + 1], &this[k + 1], &this[k], &next[k], &next[k + 1]] {
                    out.extend_from_slice(c);
                }
            }
        }
        for (end, next) in [(0, 1), (count - 1, count - 2)] {
            let normal = on.turn.apply(normalize(sub(rings[end].0, rings[next].0)));
            let middle = add(on.pos, on.turn.apply(scale(rings[end].0, on.size)));
            let edge = &self.corners[end * row..][..row];
            for k in 0..sides {
                let (a, b) = if end == 0 { (&edge[k], &edge[k + 1]) } else { (&edge[k + 1], &edge[k]) };
                for (p, c) in [(middle, a), ([a[0], a[1], a[2]], a), ([b[0], b[1], b[2]], b)] {
                    out.extend_from_slice(&corner(p, [c[3], c[4]], normal));
                }
            }
        }
        self.few = few;
    }

    /// The grain of the tube that was made last, in the order of its corners,
    /// see `living.rs`.
    pub fn grain(&self, size: f32, rings: &[Ring], matter: f32, tone: V3, out: &mut Vec<f32>) {
        let sides = self.round.len() - 1;
        // Strands run side by side, also where a body gets thinner.
        let round = rings.iter().map(|r| r.1 + r.2).fold(0.0, f32::max) * size * core::f32::consts::PI;
        let mut push = |ring: usize, k: usize| {
            let [x, y, z, way] = self.strands[ring];
            out.extend_from_slice(&[x, y, z, matter, tone[0], tone[1], tone[2], way, round * k as f32 / sides as f32]);
        };
        let count = self.strands.len();
        for i in 0..count - 1 {
            for k in 0..sides {
                for (ring, k) in [(i, k), (i + 1, k + 1), (i, k + 1), (i, k), (i + 1, k), (i + 1, k + 1)] {
                    push(ring, k);
                }
            }
        }
        for ring in [0, count - 1] {
            for k in 0..sides * 3 {
                push(ring, k / 3);
            }
        }
    }
}
