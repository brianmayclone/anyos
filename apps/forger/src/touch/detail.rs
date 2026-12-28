//! What a phone that gets slow leaves out. web/pace.js of the version for
//! browsers finds out how much; the choice of the player is kept.

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use super::on;
use crate::settings::{DepthBlur, GameSettings, Sight};

/// What a phone gets that has to be spared, from little to everything.
struct Detail {
    /// Size of the drawn picture in hundredths.
    size: u32,
    /// Single leaves that stand out of the crowns.
    leaves: bool,
    blur: bool,
    reflections: bool,
    shadows: bool,
    /// Blocks to see.
    sight: f32,
}

const DETAILS: [Detail; 6] = [
    Detail { size: 50, leaves: false, blur: false, reflections: false, shadows: false, sight: 56.0 },
    Detail { size: 60, leaves: false, blur: false, reflections: false, shadows: false, sight: 80.0 },
    Detail { size: 70, leaves: false, blur: false, reflections: false, shadows: true, sight: 96.0 },
    Detail { size: 70, leaves: true, blur: false, reflections: true, shadows: true, sight: 112.0 },
    Detail { size: 85, leaves: true, blur: true, reflections: true, shadows: true, sight: 128.0 },
    Detail { size: 100, leaves: true, blur: true, reflections: true, shadows: true, sight: 128.0 },
];

pub static DETAIL: AtomicUsize = AtomicUsize::new(DETAILS.len() - 1);

fn detail() -> &'static Detail {
    &DETAILS[DETAIL.load(Relaxed).min(DETAILS.len() - 1)]
}

pub fn spared(chosen: &GameSettings) -> GameSettings {
    let mut set = chosen.clone();
    if on() {
        let less = detail();
        set.shadows_enabled &= less.shadows;
        set.reflections &= less.reflections;
        if !less.blur {
            set.depth = DepthBlur::Off;
        }
    }
    set
}

/// The sight does not follow the pictures per second here, which have a limit.
pub fn sight(set: &GameSettings) -> Option<f32> {
    if !on() {
        return set.sight.blocks();
    }
    let most = detail().sight;
    let full = DETAIL.load(Relaxed) + 1 >= DETAILS.len();
    Some(if set.sight == Sight::Auto { most } else { set.sight.blocks().filter(|_| full).unwrap_or(most) })
}

pub fn leaves() -> bool {
    !on() || detail().leaves
}

pub fn shrunk(size: u32) -> u32 {
    if on() { size * detail().size / 100 } else { size }
}
