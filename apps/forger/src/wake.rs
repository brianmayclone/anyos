//! Whoever moves leaves something behind. In the water players, animals, ships
//! and what falls in make waves, see `render/waves.rs`, and in a meadow the
//! grass bends, see `render/tread.rs`.

use alloc::collections::BTreeMap;

use crate::block;
use crate::math::*;
use crate::render::tread::Foot;
use crate::render::veil::Night;
use crate::render::waves::Body;
use crate::session::Shown;
use crate::state::GameState;

/// Nothing farther away stirs the water.
const NEAR: f32 = 12.0;
/// Rings of rain around the eye in a second.
const RINGS: f32 = 70.0;

/// Where everything was in the last picture, and whether it was in the water.
#[derive(Default)]
pub struct Wakes {
    seen: BTreeMap<(u8, u32), (V3, bool)>,
    then: u32,
}

pub fn show(s: &mut GameState, others: &[Shown], now: u32) {
    let dt = (now.wrapping_sub(core::mem::replace(&mut s.wakes.then, now)) as f32 * 0.001).min(0.1);
    let eye = s.renderer.movers.eye;
    let world = &s.sim.world;
    if dt <= 0.0 {
        return;
    }
    // Who it is, the feet, the width and the height of everybody.
    let mut all: alloc::vec::Vec<((u8, u32), V3, f32, f32)> = alloc::vec::Vec::new();
    let (x, y, z) = s.player.position();
    if s.player.seat.is_none() {
        all.push(((0, 0), [x, y, z], 0.6, 1.8));
    }
    all.extend(others.iter().filter(|o| length(sub(o.pos, [x, y, z])) > 0.1).map(|o| ((1, o.id), o.pos, 0.6, 1.8)));
    all.extend(s.sim.life.creatures.iter().map(|c| {
        let (half, tall) = c.species.size();
        ((2, c.id), c.pos, half * 2.0, tall)
    }));
    all.extend(s.sim.bodies.cubes.iter().map(|c| ((3, c.key), sub(c.pos, [0.0, c.half, 0.0]), c.half * 2.0, c.half * 2.0)));
    for b in s.sim.bodies.bodies.iter().filter(|b| b.tips.is_none() && !b.parts.is_empty()) {
        let (mut low, mut sum) = (f32::MAX, [0.0; 3]);
        for (c, _) in &b.parts {
            let p = b.place(*c);
            low = low.min(p[1] - 0.5);
            sum = add(sum, p);
        }
        let n = b.parts.len() as f32;
        all.push(((4, b.id), [sum[0] / n, low, sum[2] / n], sqrt(n).min(5.0) * 0.8, 2.0));
    }
    let night = Night {
        seed: world.seed,
        season: s.sim.weather.season,
        hour: crate::clock::hour(now),
        cold: s.sim.weather.cold(),
        cloud: s.sim.weather.cloud.max(s.sim.weather.fall),
        lake: crate::render::veil::away(world.lines.cove().map(|c| c.pos), eye),
    };
    crate::render::veil::step(&mut s.renderer.veil, &night, dt);
    // On land they tread the grass down. Things that lie there do not.
    let feet: alloc::vec::Vec<Foot> = all.iter().filter(|a| a.0 .0 < 3).map(|a| (u64::from(a.0 .0) << 32 | u64::from(a.0 .1), a.1, a.2 * 0.5)).collect();
    s.renderer.treads.step(&feet, eye, dt);
    s.renderer.trodden = s.renderer.treads.near(&feet, eye);
    if !s.renderer.stir(world, eye) {
        // Whoever walks away still sees the last rings run out.
        s.renderer.waves.step(dt);
        s.wakes.seen.clear();
        return;
    }
    let mut seen = BTreeMap::new();
    let (waves, mut splashes) = (&mut s.renderer.waves, alloc::vec::Vec::new());
    // A hunting pike disturbs only the water just above it. Use the
    // transmitted velocity rather than differencing guest positions.
    for fish in &s.sim.angling.shoal.fish {
        let below = waves.level - fish.pos[1];
        if !(0.0..1.0).contains(&below) || !fish.sprinting() || length(sub(fish.pos, eye)) > NEAR {
            continue;
        }
        let [x, _, z] = fish.pos;
        let key = (5, fish.id);
        let force = 1.0 - below;
        if !s.wakes.seen.contains_key(&key) {
            waves.drop(x, z, 0.32, 2.8 * force);
        }
        waves.push(&Body { at: fish.pos, vel: fish.vel, wide: 0.44, deep: 0.18 * force }, dt);
        seen.insert(key, (fish.pos, true));
    }
    for (who, foot, wide, tall) in all {
        if length(sub(foot, eye)) > NEAR {
            continue;
        }
        let deep = (waves.level - foot[1]).min(tall);
        // One who dives does not reach the surface.
        let wet = deep > 0.02 && foot[1] + tall > waves.level - 0.15 && {
            let [x, y, z] = cell([foot[0], waves.level - 0.5, foot[2]]);
            world.get_block(x, y, z) == block::WATER
        };
        if let Some((before, was)) = s.wakes.seen.get(&who) {
            let vel = scale(sub(foot, *before), 1.0 / dt);
            // Whoever comes from elsewhere at once has not swum there.
            if length(vel) < 40.0 {
                if wet && *was {
                    waves.push(&Body { at: foot, vel, wide, deep }, dt);
                }
                let hard = vel[1].abs();
                if wet != *was && hard > 1.0 {
                    waves.drop(foot[0], foot[2], wide.max(0.4), hard.min(12.0) * 1.3);
                    if vel[1] < -2.0 {
                        splashes.push(([foot[0], waves.level + 0.05, foot[2]], (hard * wide * 4.0) as usize, hard.min(9.0) * 0.38));
                    }
                }
            }
        }
        seen.insert(who, (foot, wet));
    }
    s.wakes.seen = seen;
    // Rain makes small rings all over.
    let falls = s.settings.weather && matches!(s.sim.weather.kind, crate::weather::Kind::Rain | crate::weather::Kind::Storm) && s.sim.weather.snow < 0.3;
    if falls {
        let random = &mut s.wake_luck;
        // As many a second however fast the pictures come.
        let many = RINGS * dt;
        for _ in 0..floor(many) + (random.unit() < many - floor(many) as f32) as i32 {
            let at = [0, 2].map(|k| eye[k] + random.around(7.0));
            waves.drop(at[0], at[1], 0.17, 0.25 + random.unit() * 0.3);
        }
    }
    waves.step(dt);
    for (at, amount, force) in splashes {
        s.renderer.spray.burst(at, amount.min(18), force, &mut s.renderer.smoke);
    }
}
