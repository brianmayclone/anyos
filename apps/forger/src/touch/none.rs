//! Systems with keys and a mouse: nothing here ever speaks of fingers.

use crate::settings::GameSettings;

pub const fn on() -> bool {
    false
}

pub const fn say(text: &'static str) -> &'static str {
    text
}

pub fn row(_number: usize, _place: [i32; 4]) {}

pub const fn first(_rows: i32, _room: i32) -> i32 {
    0
}

pub fn spared(chosen: &GameSettings) -> GameSettings {
    chosen.clone()
}

pub fn sight(set: &GameSettings) -> Option<f32> {
    set.sight.blocks()
}

pub const fn shrunk(size: u32) -> u32 {
    size
}

pub fn enlarged(_src: &[u32], _small: [usize; 2], _out: &mut [u32], _large: [usize; 2]) -> bool {
    false
}
