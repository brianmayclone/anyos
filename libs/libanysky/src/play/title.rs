//! The picture behind the start screen: a town at work, seen from a slow
//! airship, that shows its signals now and then.

use crate::math::{cos, fract, sin, smooth};
use crate::rules::{save, World};
use crate::view::camera::Camera;

/// Made with `anysky-host` from its own town, see the step `title`.
static TOWN: &[u8] = include_bytes!("title.save");

pub fn world() -> World {
    save::read(TOWN).unwrap_or_else(|| World::new(1))
}

/// Where the airship is after so many seconds.
pub fn look(cam: &mut Camera, clock: f32) {
    let turn = 0.55 + clock * 0.022;
    // Past the town at its right side, where the buttons do not cover it.
    let past = [-7.0 * cos(turn), 7.0 * sin(turn)];
    cam.goal = ([32.0 + past[0], 1.0, 32.0 + past[1]], turn, 0.46 + 0.10 * sin(clock * 0.05), 40.0 + 6.0 * sin(clock * 0.037));
    (cam.at, cam.turn, cam.tilt, cam.far) = cam.goal;
}

/// Whether the signals are to be seen instead of the works.
pub fn signals(clock: f32) -> bool {
    let k = fract(clock / 46.0);
    smooth(0.80, 0.81, k) > 0.5
}
