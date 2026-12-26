//! How finely somebody is shown. Everything that moves is made anew for each
//! picture, so what nobody can see costs the most for nothing.

use crate::math::*;

/// Corners around an arm or a body that is so far away.
pub fn sides(far: f32) -> usize {
    match far {
        f if f < 11.0 => 12,
        f if f < 22.0 => 8,
        f if f < 40.0 => 6,
        f if f < 75.0 => 5,
        _ => 4,
    }
}

/// Which way the picture looks.
#[derive(Clone, Copy, Default)]
pub struct Gaze {
    pub eye: V3,
    pub yaw: f32,
    pub pitch: f32,
    /// Rays also meet what is behind the eye.
    pub around: bool,
}

/// Closer than this somebody behind still throws a shadow into the picture.
const NEAR: f32 = 26.0;

impl Gaze {
    /// Whether something as large as a horse is surely not in the picture.
    pub fn misses(&self, pos: V3) -> bool {
        // Who looks steeply up or down sees all around.
        if self.around || self.pitch.abs() > 0.6 {
            return false;
        }
        let way = sub(pos, self.eye);
        let far = length([way[0], 0.0, way[2]]);
        let (s, c) = sin_cos(self.yaw);
        far > NEAR && way[0] * s - way[2] * c < -2.0
    }
}
