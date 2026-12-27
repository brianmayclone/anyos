//! Campfires: how long the log still burns, and what turns on the spit.

use alloc::vec::Vec;
use anyos_std::json::Value;

use super::lore::{list, numbers};
use crate::block;
use crate::hearth::{roasted, Fire, LOG};

pub fn write(fires: &[Fire]) -> Value {
    list(fires.iter().flat_map(|f| {
        let (food, done) = f.food.unwrap_or((block::AIR, 0.0));
        [f.at[0] as f64, f.at[1] as f64, f.at[2] as f64, f.left as f64, food as f64, done as f64]
    }))
}

pub fn read(v: &Value) -> Vec<Fire> {
    let fire = |n: &[f64]| Fire {
        at: [n[0] as i32, n[1] as i32, n[2] as i32],
        left: (n[3] as f32).clamp(0.0, LOG),
        food: Some((n[4] as block::Id, (n[5] as f32).clamp(0.0, 1.0))).filter(|f| roasted(f.0).is_some()),
    };
    numbers(v).chunks_exact(6).take(512).map(fire).collect()
}
