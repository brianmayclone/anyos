//! Light of the hour and of the weather.

use crate::math::*;
use crate::rules::{weather, World};

pub const SUN: V3 = [0.56, 0.60, 0.42];

pub struct Light {
    pub sun: V3,
    pub sky: V3,
    pub fog: V3,
    pub top: V3,
    pub night: f32,
    /// 0 dry to 1 pouring.
    pub rain: f32,
}

/// Rain comes with every storm and now and then without one.
fn rain(world: &World) -> f32 {
    let t = (world.now % 86_400_000) as f32 / 1000.0;
    let shower = smooth(0.60, 0.72, noise(t / 55.0, 3.5, world.seed ^ 77)) * 0.7;
    shower.max(f32::from(world.storm.min(3)) / 3.0).min(1.0)
}

impl Light {
    /// `simple` counts light as the plain shaders do, else it is as strong as
    /// in nature and the shaders press it into the range of the screen.
    pub fn now(world: &World, simple: bool) -> Light {
        let p = (world.now % weather::DAY) as f32 / 1000.0;
        let half = weather::DAY as f32 / 2000.0;
        let day = smooth(-12.0, 25.0, p) * (1.0 - smooth(half - 25.0, half + 8.0, p)) + smooth(2.0 * half - 12.0, 2.0 * half + 25.0, p);
        let dusk = 4.0 * day * (1.0 - day);
        let night = 1.0 - day;
        let storm = f32::from(world.storm);
        let bolt = if world.storm > 0 && hash((world.now / 90) as u32) % 29 < u32::from(world.storm) { 0.9 } else { 0.0 };
        let rain = rain(world);
        if simple {
            let grim = 1.0 - 0.14 * storm;
            return Light {
                sun: scale(add(mix3([0.20, 0.25, 0.42], [1.05, 0.93, 0.74], day), scale([0.40, 0.08, -0.10], dusk)), grim),
                sky: add(scale(add(mix3([0.27, 0.30, 0.43], [0.44, 0.50, 0.60], day), scale([0.10, 0.02, 0.0], dusk)), grim), [bolt * 0.5, bolt * 0.55, bolt * 0.7]),
                fog: scale(add(mix3([0.09, 0.11, 0.20], [0.42, 0.46, 0.46], day), scale([0.22, 0.06, -0.06], dusk)), grim),
                top: scale(mix3([0.02, 0.03, 0.09], [0.16, 0.26, 0.32], day), grim),
                night, rain,
            };
        }
        let grim = 1.0 - 0.45 * rain;
        let grey = 1.0 - 0.10 * storm - 0.12 * rain;
        Light {
            sun: scale(add(mix3([0.16, 0.30, 0.36], [2.35, 1.95, 1.42], day), scale([1.5, 0.35, -0.25], dusk)), grim),
            sky: add(scale(add(mix3([0.075, 0.120, 0.135], [0.27, 0.36, 0.38], day), scale([0.10, 0.02, 0.0], dusk)), grey), [bolt * 0.7, bolt * 0.95, bolt]),
            fog: add(scale(add(mix3([0.022, 0.042, 0.046], [0.125, 0.172, 0.172], day), scale([0.060, 0.022, 0.0], dusk)), grey), [bolt * 0.10, bolt * 0.15, bolt * 0.15]),
            top: scale(mix3([0.006, 0.014, 0.020], [0.030, 0.058, 0.066], day), grey),
            night, rain,
        }
    }
    /// The colour of a puff of steam in this light, as the screen shows it.
    pub fn steam(&self, simple: bool) -> V3 {
        if simple {
            return add(self.sky, scale(self.sun, 0.55));
        }
        let c = add(scale(self.sky, 0.75), scale(self.sun, 0.12));
        c.map(|v| sqrt(v / (v + 0.35)))
    }
}
