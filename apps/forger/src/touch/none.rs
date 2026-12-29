//! Systems with keys and a mouse: nothing here ever speaks of fingers.

use crate::settings::GameSettings;

pub const fn on() -> bool {
    false
}

pub const fn say(text: &'static str) -> &'static str {
    text
}

pub const fn messages(_wide: i32) -> (i32, i32) {
    (14, 0)
}

pub const fn buttons() -> Option<(i32, i32)> {
    None
}

pub fn row(_number: usize, _place: [i32; 4]) {}

pub fn spared(chosen: &GameSettings) -> GameSettings {
    chosen.clone()
}

pub fn sight(set: &GameSettings) -> Option<f32> {
    set.sight.blocks()
}

pub const fn leaves() -> bool {
    true
}

pub const fn shrunk(size: u32) -> u32 {
    size
}

pub fn clear_fields() {}
pub fn field(_place: [i32; 4], _chosen: bool, _text: &str, _most: usize) {}
