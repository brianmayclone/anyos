//! Draws the small insects of `plants/swarm.rs`: wings and bodies among
//! everything else that moves, and the light of fireflies as soft discs.

use alloc::vec::Vec;

use super::movers::Movers;
use super::smoke::Disc;
use super::Renderer;
use crate::block;
use crate::math::*;
use crate::plants::swarm::{self, Insect, Kind, Mood, Swarm};
use crate::textures;
use crate::world::World;

/// How far swarms are looked for, and how often.
const FAR: f32 = 34.0;
const AGAIN: u32 = 500;
/// More are never drawn at the same time.
const MOST: usize = 130;
/// Marks the light of a firefly for `FS_SMOKE`.
const GREEN: f32 = 12.0;

#[derive(Default)]
pub struct Insects {
    pub swarms: Vec<Swarm>,
    /// None are drawn, to measure what they cost.
    pub off: bool,
    looked: Option<u32>,
    /// What shines in this picture.
    lights: Vec<(V3, f32)>,
}

impl Insects {
    pub(super) fn discs(&self) -> Vec<Disc> {
        self.lights.iter().flat_map(|&(pos, glow)| [(0.16, 0.22), (0.035, 0.95)].map(|(wide, dense)| Disc { pos, wide, high: wide, light: GREEN, dense: dense * glow })).collect()
    }

    /// How loud bees hum at a place, and where they are.
    pub fn hum(&self, ear: V3) -> Option<(V3, f32)> {
        let homes = self.swarms.iter().filter(|s| s.kind == Kind::Bees && s.pos == s.to);
        let near = homes.map(|s| (s.pos, length(sub(s.pos, ear)))).min_by(|a, b| a.1.total_cmp(&b.1))?;
        (near.1 < 11.0).then_some(near)
    }
}

/// How far a kind can be seen.
fn reach(kind: Kind) -> f32 {
    match kind {
        Kind::Butterflies => 28.0,
        Kind::Dragonflies => 24.0,
        Kind::Fireflies => 36.0,
        Kind::Moths => 18.0,
        Kind::Midges | Kind::Bees => 13.0,
    }
}

impl Renderer {
    /// Look for the swarms around the eye now and then. `angry` are homes
    /// whose bees hunt somebody.
    pub fn swarm(&mut self, world: &World, mood: &Mood, eye: V3, angry: &[V3], now: u32) {
        let mut insects = core::mem::take(&mut self.movers.insects);
        if insects.looked.is_none_or(|then| now.wrapping_sub(then) > AGAIN) {
            insects.looked = Some(now);
            insects.swarms = swarm::around(world, eye, FAR, mood);
            let lights = self.chunk_vbos.values().flat_map(|c| &c.torches);
            insects.swarms.extend(swarm::moths(lights, eye, reach(Kind::Moths), mood));
        }
        insects.swarms.retain(|s| s.count < 100);
        if insects.off {
            insects.swarms.clear();
        }
        let hunted = angry.iter().any(|h| length(sub(*h, eye)) < 8.0);
        if hunted {
            // The number tells them from others until the next picture.
            insects.swarms.push(Swarm { kind: Kind::Bees, pos: add(eye, [0.0, -0.15, 0.0]), to: add(eye, [0.0, -0.15, 0.0]), count: 100, seed: 5 });
        }
        self.movers.insects = insects;
    }
}

impl Movers {
    /// Everything that flies in this picture.
    pub(super) fn fly(&mut self, now: u32) {
        let mut insects = core::mem::take(&mut self.insects);
        insects.lights.clear();
        // Small numbers keep the way of an insect smooth.
        let seconds = (now % 3_600_000) as f32 * 0.001;
        let mut left = MOST;
        let eye = self.eye;
        for s in &insects.swarms {
            let gap = length(sub(s.pos, eye));
            if gap > reach(s.kind) + 5.0 || self.gaze.misses(s.pos) && gap > 6.0 {
                continue;
            }
            let hunts = s.count == 100;
            for i in 0..if hunts { 14 } else { s.count } {
                let mut one = s.insect(i, seconds, eye);
                if hunts {
                    // Around the head, not into the eye.
                    let way = sub(one.pos, s.pos);
                    one.pos = add(s.pos, scale(normalize(add(way, [0.001, 0.0, 0.0])), 0.55 + length(way) * 1.4));
                }
                let far = length(sub(one.pos, eye));
                if left == 0 || far > reach(s.kind) || far < 0.3 {
                    continue;
                }
                left -= 1;
                if s.kind == Kind::Fireflies {
                    if one.glow > 0.02 {
                        insects.lights.push((one.pos, one.glow));
                    }
                    if far > 6.0 {
                        continue;
                    }
                }
                self.insect(s, i, &one);
            }
        }
        self.insects = insects;
    }

    fn insect(&mut self, s: &Swarm, i: u32, one: &Insect) {
        let turn = Turn::facing(one.ahead);
        let n = crate::land::dice(s.seed, i as i32, 9, 73);
        let mut body = |half: V3, back: f32, id: block::Id| {
            let at = add(one.pos, scale(one.ahead, -back));
            self.cuboid(at, &turn, half, id, 0.2, 0x3F);
        };
        match s.kind {
            Kind::Butterflies => {
                body([0.005, 0.005, 0.035], 0.0, textures::DARK);
                let tone = [block::WHITE, block::YELLOW, block::ORANGE, block::BLUE, block::RED, block::WHITE][n as usize % 6];
                let size = 0.8 + (n >> 8 & 63) as f32 / 160.0;
                self.wings(one, [0.02, 0.075 * size, 0.055 * size], 1.25, block::WOOLS + tone, block::WOOLS + tone);
                self.wings(one, [-0.028, 0.055 * size, 0.045 * size], 1.15, block::WOOLS + tone, textures::DARK);
            }
            Kind::Dragonflies => {
                let tone = block::WOOLS + if n & 1 == 0 { block::BLUE } else { block::GREEN };
                body([0.007, 0.007, 0.055], 0.055, tone);
                body([0.012, 0.012, 0.018], -0.01, tone);
                self.wings(one, [0.012, 0.085, 0.013], 0.35, textures::WOOL, textures::WOOL);
                self.wings(one, [-0.02, 0.08, 0.014], 0.35, textures::WOOL, textures::WOOL);
            }
            Kind::Moths => {
                body([0.006, 0.006, 0.02], 0.0, textures::FUR);
                self.wings(one, [0.0, 0.035, 0.03], 1.0, textures::FUR, textures::STRAW);
            }
            Kind::Bees => {
                body([0.009, 0.009, 0.009], -0.012, textures::DARK);
                body([0.011, 0.011, 0.008], 0.004, textures::SHIRT + 2);
                body([0.009, 0.009, 0.007], 0.018, textures::DARK);
                self.wings(one, [0.0, 0.022, 0.009], 0.7, textures::WOOL, textures::WOOL);
            }
            Kind::Fireflies => body([0.007, 0.006, 0.014], -0.01, textures::DARK),
            Kind::Midges => body([0.005, 0.005, 0.007], 0.0, textures::DARK),
        }
    }

    /// A pair of wings that beat: place along the body, length and half the
    /// depth, how far they go up and down, and the tiles at foot and tip.
    fn wings(&mut self, one: &Insect, [along, long, half]: [f32; 3], swing: f32, foot: block::Id, tip: block::Id) {
        let right = [-one.ahead[2], 0.0, one.ahead[0]];
        let (s, c) = sin_cos(one.wings * swing * 0.75 + 0.3);
        let root = add(one.pos, scale(one.ahead, along));
        for side in [-1.0f32, 1.0] {
            let out = add(scale(right, side * c), [0.0, s, 0.0]);
            let n = normalize(cross(out, one.ahead));
            let n = if n[1] < 0.0 { scale(n, -1.0) } else { n };
            let at = |a: f32, b: f32| add(root, add(scale(out, long * a), scale(one.ahead, half * b)));
            // Broad in the middle and narrow at the body.
            let edge = [[at(0.0, 0.25), at(0.0, -0.25), at(0.75, -1.0), at(0.75, 1.0)], [at(0.75, 1.0), at(0.75, -1.0), at(1.0, -0.45), at(1.0, 0.6)]];
            for (p, id) in edge.into_iter().zip([foot, tip]) {
                let (u0, v0, u1, v1) = textures::block_uv(id);
                let uv = [[-u0, v0], [-u0, v1], [-u1, v1], [-u1, v0]];
                for k in [0, 1, 2, 0, 2, 3, 2, 1, 0, 3, 2, 0] {
                    self.vertex(p[k], uv[k], 1.0, n, 0.0);
                }
            }
        }
    }
}
