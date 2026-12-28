//! The beams of lighthouses as discs of pale light. `beacon` knows where the
//! lighthouses stand.

use alloc::vec::Vec;

use super::smoke::Disc;
use crate::beacon::Beacons;
use crate::math::*;

/// Seconds for one turn, and metres of the beam.
const TURN: f32 = 12.0;
const LONG: f32 = 90.0;
/// Pale lamp light, a mark of the smoke shader.
const PALE: f32 = 10.0;

/// The beams at night: two, opposite to each other, and a flash for
/// whoever they point at.
pub fn beams(beacons: &Beacons, eye: V3, hour: f32, now: u32) -> Vec<Disc> {
    let night = (sub_hours(hour) / 1.5).clamp(0.0, 1.0);
    if night <= 0.0 {
        return Vec::new();
    }
    let angle = (now % (TURN * 1000.0) as u32) as f32 / (TURN * 1000.0) * core::f32::consts::TAU;
    let (s, c) = sin_cos(angle);
    let mut out = Vec::new();
    for lamp in &beacons.all {
        let from = lamp.map(|v| v as f32 + 0.5);
        let way = sub(eye, from);
        let far = length(way).max(0.1);
        for side in [1.0, -1.0] {
            let ahead = [c * side, -0.02, s * side];
            let mut d = 1.6;
            while d < LONG && far < 900.0 {
                let wide = 0.5 + d * 0.045;
                let pos = add(from, scale(ahead, d));
                let close = ((length(sub(eye, pos)) - wide) / 3.0).clamp(0.0, 1.0);
                out.push(Disc { pos, wide: wide * 1.7, high: wide * 1.25, light: PALE, dense: 0.062 * (1.0 - d / LONG) * night * close });
                d += wide * 0.8;
            }
            let aims = (dot(scale(way, 1.0 / far), ahead) - 0.965) / 0.035;
            if aims > 0.0 {
                // It grows with the distance, so it stays a point of light far out.
                let size = 1.2 + far * 0.02 * aims;
                out.push(Disc { pos: add(from, scale(way, (1.0 / far).min(0.5))), wide: size, high: size, light: PALE, dense: 0.9 * aims * night });
            }
        }
    }
    out
}

/// Hours since dusk or until dawn, whichever is less. Below zero by day.
fn sub_hours(hour: f32) -> f32 {
    if hour > 12.0 { hour - 18.0 } else { 6.0 - hour }
}
