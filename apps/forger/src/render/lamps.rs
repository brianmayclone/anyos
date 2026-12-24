//! Torches near the camera as point lights of the terrain shader.
//! They shine through walls, the shader knows only position and distance.

use alloc::vec::Vec;
use libgl_client as gl;

/// Lights of the terrain shader, one uniform each.
pub const COUNT: usize = 8;
const NAMES: [&str; COUNT] =
    ["uLamp0", "uLamp1", "uLamp2", "uLamp3", "uLamp4", "uLamp5", "uLamp6", "uLamp7"];
/// Distance to the camera beyond which a torch lights nothing.
const REACH: f32 = 56.0;

pub struct Lamps {
    at: [i32; COUNT],
}

impl Lamps {
    pub fn new(program: u32) -> Self {
        Self { at: NAMES.map(|name| gl::get_uniform_location(program, name)) }
    }

    /// Hand the nearest torches to the shader. `turn` is a phase from 0 to
    /// 2 pi that lets the flames flicker.
    pub fn set<'a>(&self, torches: impl Iterator<Item = &'a [f32; 3]>, eye: [f32; 3], turn: f32) {
        let mut near: Vec<(f32, [f32; 3])> = torches
            .map(|&p| {
                let d = [p[0] - eye[0], p[1] - eye[1], p[2] - eye[2]];
                (d[0] * d[0] + d[1] * d[1] + d[2] * d[2], p)
            })
            .filter(|(far, _)| *far < REACH * REACH)
            .collect();
        near.sort_unstable_by(|a, b| a.0.total_cmp(&b.0));
        for (i, &at) in self.at.iter().enumerate() {
            let Some(&(far, [x, y, z])) = near.get(i) else {
                gl::uniform4f(at, 0.0, 0.0, 0.0, 0.0);
                continue;
            };
            let own = x * 1.7 + z * 2.3;
            let flicker = 0.91 + 0.06 * gl::sin(turn * 47.0 + own) + 0.03 * gl::sin(turn * 111.0 + own * 3.0);
            // Fade in from afar instead of switching on.
            let fade = ((REACH - gl::sqrt(far)) * 0.1).clamp(0.0, 1.0);
            gl::uniform4f(at, x, y, z, flicker * fade);
        }
    }
}
