//! A clear night in winter, with a slow look around at the sky.

use super::{Demo, Scene};
use crate::state::GameState;
use crate::weather::Kind;

pub fn veil(s: &mut GameState) -> Demo {
    let seed = s.sim.world.seed;
    let season = (0..24).map(|i| 3.0 + (i as f32 + 0.5) / 24.0).find(|t| *t > 3.1 && crate::render::veil::chosen(seed, *t)).unwrap_or(3.3);
    Demo::of(Scene::always(move |_, s, beat| {
        s.sim.weather.set(season, Kind::Clear, 0.0, 0.8);
        s.sim.weather.cloud = 0.1;
        crate::clock::set_day(6000, 0.0);
        let t = beat.second as f32 + (beat.ms % 1000) as f32 * 0.001;
        (s.player.yaw, s.player.pitch) = (t * 0.12, -0.42);
    }))
}
