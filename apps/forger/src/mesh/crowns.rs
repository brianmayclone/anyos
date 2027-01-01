//! Crowns as they grow, for the land around the eye where a card draws cutout
//! twigs: boughs leave the stem, fork, and twigs with small leaves sit at their
//! ends, with sky in between. Light versions are in `oak.rs` and `spruce.rs`.

use super::bole::{bough, on, Bole};
use super::vegetation::{hash, unit};
use super::{block, foliage, Vec, World};
use crate::math::*;
use core::f32::consts::TAU;

/// A twig of one of two pictures, lit as part of a round crown.
struct Twig {
    from: V3,
    along: V3,
    /// Half its width, to one side.
    side: V3,
    normal: V3,
    light: f32,
    seed: u32,
}

fn twig(out: &mut Vec<f32>, t: &Twig, tone: f32) {
    // It hangs down at its end, so it is bent in the middle.
    let hang = length(t.along) * 0.10;
    let mid = add(add(t.from, scale(t.along, 0.5)), scale(t.normal, hang));
    foliage::bent(out, [t.from, mid, add(t.from, t.along)], t.side, t.normal, t.seed, tone, t.light);
}

/// Cover for shadows, reflections and rays. Seen from the eye it is hidden.
fn shade(out: &mut Vec<f32>, root: V3, along: V3, side: V3, id: block::Id, light: f32) {
    foliage::shade(out, root, along, side, id, light);
}

pub struct Oak<'a> {
    pub world: &'a World,
    /// The lowest leaves above the stem.
    pub at: [i32; 3],
    pub bole: Bole,
    /// How far its leaves reach to a side, up, and how crooked it is.
    pub habit: V3,
    pub hue: f32,
    pub tone: f32,
    pub bloom: bool,
}

impl Oak<'_> {
    /// `reach` cuts a way where leaves have been taken away.
    pub fn build(&self, out: &mut Vec<f32>, sprays: &mut foliage::Sprays, reach: impl Fn(&World, [i32; 3], V3) -> V3) {
        let [x, y, z] = self.at;
        let seed = hash(x, y, z);
        let [spread, height, lean] = self.habit;
        let heart = [x as f32 + 0.5, y as f32 + 0.5, z as f32 + 0.5];
        // Open grown, upright, low, spreading, wind swept and narrow.
        // Keep the trunk's own centre and taper, even on short saplings.
        let (limbs, width, lift, bias) = [
            (12, 1.00, 0.00, 0.12), (11, 0.87, 0.28, 0.08),
            (13, 1.04, -0.23, 0.11), (14, 1.14, 0.08, 0.07),
            (11, 1.00, 0.12, 0.32), (10, 0.78, 0.35, 0.13),
        ][(seed % 6) as usize];
        let count = limbs + 5 + (seed >> 7 & 1) as i32;
        let (gale_z, gale_x) = sin_cos(unit(seed, 20) * TAU);
        let downhill = |dx, dz| {
            (self.world.natural(x - dx, z - dz) - self.world.natural(x + dx, z + dz)).clamp(-3, 3) as f32 * 0.04
        };
        let open_x = bias * gale_x + downhill(1, 0);
        let open_z = bias * gale_z + downhill(0, 1);
        // A central leader stays inside the harvestable column. The other
        // arms spread into separate lobes instead of radiating from a pole.
        let fork = self.bole.fork();
        let base = self.bole.middle(fork - 0.12);
        let rise = heart[1] - base[1];
        let axis = |t| self.bole.middle(base[1] + t * rise);
        let leader = [base, axis(0.33), axis(0.66), axis(1.0)];
        let radius = self.bole.radius(fork);
        super::limbs::arm(out, leader, radius * 0.68);
        let arms = 3 + (seed >> 13 & 1) as i32;
        for arm in 0..=arms {
            let main = arm == arms;
            let key = hash(seed as i32, arm, 301);
            let angle = unit(seed, 8) * TAU + (arm as f32 + 0.28 * unit(key, 0)) * TAU / arms as f32;
            let (az, ax) = sin_cos(angle);
            let size = (0.90 + 0.27 * unit(key, 8)) * (1.0 + ax * open_x + az * open_z);
            let range = (2.6 * width * spread * size).clamp(1.7, 3.2);
            let level = -0.62 + 0.96 * unit(key, 16) + lift;
            let path = if main {
                leader
            } else {
                let room = reach(self.world, self.at, [ax * range, level, az * range]);
                if length(room) < 0.86 { continue; }
                let end = add(heart, scale(room, 0.73));
                let span = sub(end, base);
                let bend = scale([-az, 0.0, ax], 0.65 * (unit(key, 24) - 0.5));
                let elbow = |r: f32, u: f32, twist: f32| add(base, add(
                    [span[0] * r, span[1] * u, span[2] * r], scale(bend, twist)));
                let path = [base, elbow(0.46, 0.29, 0.5), elbow(0.65, 0.66, 1.0), end];
                let girth = radius * (0.53 + 0.16 * unit(key, 4));
                if !super::limbs::clear(self.world, path, girth) {
                    continue;
                }
                super::limbs::arm(out, path, girth);
                path
            };
            self.understory(out, sprays, path, heart, angle, key, main, &reach);
            let fans = if main { 6 } else { (count + arm) / arms };
            for fan in 0..fans {
                let i = arm * 8 + fan;
                let own = hash(seed as i32, i, 745);
                let tier = (fan as f32 + unit(own, 4)) / fans as f32;
                let turn = if main { tier * TAU } else { (tier - 0.5) * 1.85 };
                let (dz, dx) = sin_cos(angle + turn);
                let r = if main { 0.89 + 0.90 * unit(own, 0) } else { range * (0.92 + 0.25 * unit(own, 0)) };
                let rise = if main { 0.49 + 0.65 * unit(own, 12) * height } else { level + (unit(own, 12) - 0.45) * 1.62 };
                let delta = reach(self.world, self.at, [dx * r + lean * rise, rise, dz * r]);
                let extent = length(delta);
                if extent < 0.87 { continue; }
                let end = add(heart, scale(delta, if main { 0.80 } else { 0.83 }));
                let start = if fan % 2 == 0 { path[2] } else { path[3] };
                if length(sub(end, start)) < 0.15 { continue; }
                let knee = bough(out, start, end, -0.15 + 0.36 * unit(own, 24), 0.052, 0.024);
                let way = [start, knee, end];
                let outward = normalize(add(delta, [0.0, 0.5, 0.0]));
                for j in 0..5 {
                    let fork = hash(own as i32, j, 147);
                    let t = [1.0, 0.86, 0.72, 0.58, 0.46][j as usize];
                    let sign = if j % 2 == 0 { 1.0 } else { -1.0 };
                    let root = on(way, t);
                    let side = scale([-dz, 0.0, dx], if j == 0 { 0.1 } else { sign * (0.50 + 0.4 * unit(fork, 0)) });
                    // Give each fork its own elevation. A fan in a single plane
                    // leaves a horizontal shelf when seen from the side.
                    let pitch = [0.08, 0.48, -0.18, 0.02, 0.57][j as usize];
                    let up = pitch + 0.42 * (unit(fork, 8) - 0.5) + 0.08 * tier;
                    let long = (0.62 + 0.34 * unit(fork, 16)) * (extent * 0.72).min(1.0);
                    let dir = normalize(add(add(scale(outward, 0.62), side), [0.0, up, 0.0]));
                    let goal = sub(add(root, scale(dir, long)), heart);
                    let tip = add(heart, reach(self.world, self.at, goal));
                    // A pruned fork must not double back through its parent.
                    if dot(sub(tip, root), dir) < 0.10 {
                        continue;
                    }
                    // A broken spur on a shaded lower bough.
                    if j == 4 && tier < 0.4 && fork & 3 == 0 {
                        foliage::wood(out, root, add(root, scale(sub(tip, root), 0.48)), 0.030, 0.014);
                        continue;
                    }
                    foliage::wood(out, root, tip, 0.024, 0.0);
                    self.leaves(out, sprays, heart, root, tip, fork, j);
                }
                if self.bloom && i % 2 == 0 {
                    foliage::bloom(out, add(end, scale(outward, 0.55)), outward, own, false);
                }
            }
        }
    }

    /// Short lateral shoots fill the hollow below the sunlit outer fans.
    /// They start on the actual elbows, so a missing arm takes its leaves
    /// with it. Unlike the upper fans they can grow in air below the canopy.
    #[allow(clippy::too_many_arguments)]
    fn understory(&self, out: &mut Vec<f32>, sprays: &mut foliage::Sprays, path: [V3; 4],
                  heart: V3, angle: f32, key: u32, main: bool, reach: &impl Fn(&World, [i32; 3], V3) -> V3) {
        // The lower fringe hangs under surviving leaf cells; a cut in
        // the crown must remove the growth below it as well.
        let supported = |p: V3| {
            let ray = [p[0] - heart[0], 0.0, p[2] - heart[2]];
            reach(self.world, self.at, ray) == ray
        };
        for i in 0..4 {
            let seed = hash(key as i32, i, 156);
            let from = if i < 2 { path[1] } else { path[2] };
            let to = if i < 2 { path[2] } else { path[3] };
            let at = add(from, scale(sub(to, from), 0.18 + unit(seed, 0) * 0.60));
            let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
            let turn = if main { i as f32 * TAU / 4.0 } else { sign * (0.50 + unit(seed, 8) * 0.88) };
            let (s, c) = sin_cos(angle + turn);
            let length = if main { 0.78 } else { 0.96 } + 0.35 * unit(seed, 16);
            let rise = 0.04 + 0.58 * unit(seed, 24);
            let end = add(at, [c * length, rise, s * length]);
            let knee = add(scale(add(at, end), 0.5), [-s * sign * 0.12, -0.10, c * sign * 0.12]);
            let way = [at, knee, end];
            if !supported(end) || !super::limbs::clear(self.world, way, 0.045) { continue; }
            foliage::wood(out, at, knee, 0.048, 0.032);
            foliage::wood(out, knee, end, 0.032, 0.012);
            for j in 0..4 {
                let fork = hash(seed as i32, j, 721);
                let root = on(way, 1.0 - j as f32 * 0.19);
                let side = [0.0, -0.82, 0.95, -1.25][j as usize] * sign;
                let (dz, dx) = sin_cos(angle + turn + side);
                let run = 0.37 + 0.27 * unit(fork, 0);
                let tip = add(root, [dx * run, 0.54 * unit(fork, 8) - 0.20, dz * run]);
                if !supported(tip) || !super::limbs::clear(self.world, [root, tip], 0.02) { continue; }
                foliage::wood(out, root, tip, 0.021, 0.0);
                self.leaves(out, sprays, heart, root, tip, fork, j + 3);
            }
        }
    }

    /// Twigs all along a branch, more towards its end.
    fn leaves(&self, out: &mut Vec<f32>, sprays: &mut foliage::Sprays, heart: V3, root: V3, tip: V3, seed: u32, j: i32) {
        let way = sub(tip, root);
        let ahead = normalize(if length(way) > 0.05 { way } else { [0.0, 1.0, 0.0] });
        let flat = normalize(cross(ahead, [0.03, 1.0, 0.05]));
        for k in 0..4 {
            let key = hash(seed as i32, k, 917);
            let at = add(root, scale(way, [0.92, 0.55, 0.72, 0.30][k as usize]));
            let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
            let turn = if k == 0 { 0.35 * (unit(key, 0) - 0.5) } else { sign * (0.55 + 0.6 * unit(key, 0)) };
            let climb = [0.12, -0.55, 0.64, -0.23][k as usize] + 0.44 * (unit(key, 8) - 0.5);
            // Fan the terminal shoots sideways at the top and let the rim
            // droop. A steep parent twig need not produce four upright tips.
            let fan = add(add(ahead, scale(flat, turn)), [0.0, climb, 0.0]);
            let h = (at[1] - heart[1]).max(0.0);
            let dir = if length(fan) > 0.05 { normalize(fan) } else { flat };
            let y = dir[1].min((0.72 - 0.53 * h).max(-0.15));
            let rim = [dir[0], 0.0, dir[2]];
            let axis = if length(rim) < 0.01 { [sign, 0.0, 0.0] } else { normalize(rim) };
            let along = add(scale(axis, sqrt((1.0 - y * y).max(0.0))), [0.0, y, 0.0]);
            let long = 0.70 + 0.26 * unit(key, 16);
            let from_heart = sub(at, heart);
            let n = normalize(add(normalize(from_heart), [0.0, 0.62, 0.0]));
            // Leaves turn their faces to the sky, each twig a bit another way.
            let (s, c) = sin_cos((unit(key, 24) - 0.5) * 2.3);
            let across = normalize(cross(along, normalize(add(n, [0.0, 0.4, 0.0]))));
            let side = add(scale(across, c), scale(cross(along, across), s));
            // Inside and below the crown little light is left.
            let depth = (length([from_heart[0] * 0.95, from_heart[1] * 1.2, from_heart[2] * 0.95]) / 2.3).min(1.15);
            let light = self.hue * (0.50 + 0.55 * depth * depth + 0.07 * from_heart[1]).clamp(0.42, 1.2) * (0.90 + 0.2 * unit(key, 4));
            let t = Twig { from: sub(at, scale(along, 0.10)), along: scale(along, long), side: scale(side, long * 0.47), normal: n, light, seed: key };
            twig(if k < 3 { &mut sprays.main } else { &mut sprays.close }, &t, self.tone);
            if k == 0 || (k == 1 && j < 3) {
                shade(out, t.from, scale(along, long * 0.95), scale(side, long * 0.30), block::LEAVES, light);
            }
        }
    }
}

/// Width, droop, recovery of the tip, spacing of smaller whorls and
/// pendant shoot length. One habit for the whole tree, even after pruning.
const SPRUCE: [[f32; 5]; 6] = [
    [0.76, 0.26, 0.14, 3.0, 0.81], // narrow spire
    [0.92, 0.41, 0.22, 2.0, 1.18], // weeping
    [1.09, 0.21, 0.09, 2.0, 0.93], // broad, level arms
    [0.87, 0.18, 0.28, 1.0, 0.78], // ascending tips
    [1.03, 0.34, 0.19, 3.0, 1.07], // open tiers
    [0.97, 0.30, 0.14, 1.0, 1.00], // dense skirt
];

pub(super) fn spruce_tip(top: i32, tree: u32) -> f32 {
    top as f32 + 0.72 + 0.19 * unit(tree, 16)
}

/// The same spine and whorls at both distances. Only a surviving leader
/// carries a tuft above the top layer. Each bough needs its own needle cells.
#[allow(clippy::too_many_arguments)]
pub fn spruce(out: &mut Vec<f32>, sprays: &mut foliage::Sprays, [x, low, z]: [i32; 3], top: i32, bole: &Bole,
              leader: bool, far: bool, extent: impl Fn(i32, [f32; 2]) -> f32) {
    let tree = hash(x, 11, z);
    let [spread, droop, lift, spacing, fringe] = SPRUCE[tree as usize % SPRUCE.len()];
    let tone = 0.39 + 0.07 * unit(tree, 24);
    let hue = 0.85 + 0.32 * unit(tree, 8);
    if leader {
        let peak = bole.middle(spruce_tip(top, tree));
        let neck = bole.middle((top as f32 - 1.2).max(low as f32 - 0.1));
        if !far {
            foliage::wood(out, neck, peak, 0.045, 0.0);
        }
        for i in 0..3u32 {
            let (s, c) = sin_cos(i as f32 * TAU / 3.0 + unit(tree, 0));
            let side = [-s * 0.21, 0.0, c * 0.21];
            if far {
                foliage::fold(out, neck, sub(peak, neck), side, block::NEEDLES, hue);
            } else {
                // Overlap the last two whorls. The thin base of an upright
                // shoot alone disappears in the mip levels, detaching its tip.
                let axis = sub(peak, neck);
                let normal = normalize([c, 0.6, s]);
                let key = tree.wrapping_add(i);
                twig(&mut sprays.main, &Twig {
                    from: add(neck, scale(axis, 0.26)), along: scale(axis, 0.74),
                    side: scale(side, 1.4), normal, light: hue, seed: key,
                }, tone);
                for (j, t) in [0.0, 0.29, 0.52].into_iter().enumerate() {
                    let root = add(neck, scale(axis, t));
                    let dir = if j == 1 { -1.0 } else { 1.0 };
                    let r = 0.46 - 0.28 * t;
                    let tip = [x as f32 + 0.5 + dir * c * r, root[1] + axis[1] * (0.50 - t * 0.24), z as f32 + 0.5 + dir * s * r];
                    let n = normalize([dir * c, 0.75, dir * s]);
                    twig(&mut sprays.main, &Twig {
                        from: root, along: sub(tip, root), side: scale(side, 1.9 - t),
                        normal: n, light: hue * (0.87 + t * 0.25), seed: key ^ j as u32,
                    }, tone);
                }
            }
        }
    }
    for layer in low..=top {
        let level = hash(tree as i32, layer, 33);
        let down = ((top - layer) as f32 + 0.5) / (top - low + 1) as f32;
        let cone = (0.30 + 2.90 * down) * spread * (1.0 - 0.22 * ((down - 0.85) * 6.0).clamp(0.0, 1.0));
        let extra = down > 0.22;
        let twist = (unit(level, 0) - 0.5) * 0.72;
        // Eight principal boughs, with four shorter ones between selected tiers.
        for k in 0..if extra { 12 } else { 8 } {
            let own = hash(level as i32, k, 19);
            let small = k >= 8;
            // Older, shaded whorls lose an occasional secondary spray.
            if down > 0.86 && small && own % 4 == 0 { continue; }
            let index = if small { (k - 8) * 2 } else { k };
            let spoke = super::vegetation::RING[index as usize];
            let angle = index as f32 * TAU / 8.0 + if small { 0.39 } else { twist } + (unit(own, 0) - 0.5) * 0.19;
            let (mut dz, mut dx) = sin_cos(angle);
            let mut room = extent(layer, [dx, dz]);
            if !small {
                // In particular a diagonal can survive with both neighbours
                // gone. Keep that spoke through the shared corner.
                let straight = extent(layer, spoke);
                if straight == 0.0 {
                    continue;
                }
                if room < straight * 0.75 {
                    [dx, dz] = spoke;
                    room = straight;
                }
            }
            if room == 0.0 {
                continue;
            }
            // Interleave the shorter whorls between the main ones.
            let stagger = if small { 0.16 } else if k % 2 == 0 { 0.80 } else { 0.52 };
            let y = layer as f32 + stagger + (unit(own, 24) - 0.5) * 0.30;
            let from = bole.middle(y);
            // Leave room for the projecting end of the frond. Measure the
            // cell boundary from the grid centre, even when the stem leans.
            let radius = (cone * (0.84 + 0.24 * unit(own, 8)) * if small { 0.94 - 0.05 * spacing } else { 1.0 }).min(room * 0.97);
            let delta = [x as f32 + 0.5 + dx * radius - from[0], 0.0, z as f32 + 0.5 + dz * radius - from[2]];
            let long = length(delta);
            if long < 0.16 {
                continue;
            }
            let rise = 0.34 * (1.0 - down) - (0.18 + droop * 0.46) * down;
            let to = add(from, [delta[0], rise * long, delta[2]]);
            // At the skirt the last half rises again, even on a weeping tree.
            let bend = -0.34 * (droop + lift) * down * long;
            let direction = [delta[0] / long, delta[2] / long];
            let light = hue * (0.90 + 0.2 * unit(own, 16));
            if far {
                let knee = add(scale(add(from, to), 0.5), [0.0, bend, 0.0]);
                let side = scale([-direction[1], 0.0, direction[0]], (long * 0.23).clamp(0.11, 0.51));
                foliage::fold(out, from, sub(knee, from), side, block::NEEDLES, light * 0.76);
                foliage::fold(out, knee, sub(to, knee), scale(side, 0.72), block::NEEDLES, light);
            } else {
                let knee = bough(out, from, to, bend, 0.016 + 0.014 * long, 0.006);
                needles(out, sprays, [from, knee, to], direction, long, own, tone, light, fringe);
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn needles(out: &mut Vec<f32>, sprays: &mut foliage::Sprays, way: [V3; 3], [dx, dz]: [f32; 2], long: f32, seed: u32, tone: f32, light: f32, fringe: f32) {
    let side = [-dz, 0.0, dx];
    let normal = normalize([dx * 0.75, 0.8, dz * 0.75]);
    let [from, knee, to] = way;
    // One frond lies along the bough, a second one tilts across it.
    for (n, roll) in [(0u32, 0.20), (1, -0.55)] {
        let (s, c) = sin_cos(roll + 0.5 * (unit(seed, 8 * n) - 0.5));
        let wide = (long * 0.42).clamp(0.25, 0.78);
        let across = scale([side[0] * c, s, side[2] * c], wide);
        let past = add(to, scale(sub(to, knee), 0.16));
        foliage::bent(if n == 0 { &mut sprays.main } else { &mut sprays.close }, [from, knee, past], across, normal, seed.wrapping_add(n), tone, light);
    }
    // A straight shadow between the two ends would float above a hanging bough.
    let width = (long * 0.17).clamp(0.09, 0.36);
    let base = on(way, 0.12);
    foliage::shade(out, base, sub(knee, base), scale(side, width), block::NEEDLES, light);
    foliage::shade(out, knee, sub(to, knee), scale(side, width * 0.72), block::NEEDLES, light);
    // Side shoots hang from the older wood like a curtain.
    // Pair the sides before splitting detail. Each visible tier keeps
    // both sides, with the tips a little lighter and shorter.
    let pairs = ((long * 1.5 + 1.1) as i32).clamp(2, 4);
    let many = pairs * 2;
    for i in 0..many {
        let own = hash(seed as i32, i, 510);
        let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
        let t = 0.24 + 0.70 * (i as f32 + unit(own, 0)) / many as f32;
        let root = on(way, t);
        let size = (0.47 + 0.42 * long * (1.0 - t)).min(1.13) * fringe * (0.85 + 0.3 * unit(own, 8));
        let fall = -0.55 - 0.45 * unit(own, 16);
        let along = scale(normalize([dx * 0.55 + side[0] * sign * 0.75, fall, dz * 0.55 + side[2] * sign * 0.75]), size);
        let across = scale(normalize(cross(along, [dx + 0.01, 0.3, dz])), size * 0.45);
        // It begins inside the needles of the bough, or a gap would open there
        // as soon as its thin stem is too small to be seen.
        let (root, along) = (sub(root, scale(along, 0.09)), scale(along, 1.09));
        let t = Twig { from: root, along, side: across, normal: normalize(add(normal, scale(side, sign * 0.5))), light: light * (0.66 + 0.30 * t), seed: own };
        twig(if i < 4 || i >= 6 { &mut sprays.main } else { &mut sprays.close }, &t, tone);
    }
}
