//! How high the platforms of lifts stand.

use alloc::collections::BTreeMap;
use anyos_std::json::Value;

use super::lore::{list, numbers};

pub fn write(lifts: &BTreeMap<[i32; 3], f32>) -> Value {
    list(lifts.iter().filter(|l| *l.1 > 0.0).flat_map(|(c, h)| [c[0] as f64, c[1] as f64, c[2] as f64, *h as f64]))
}

pub fn read(v: &Value) -> BTreeMap<[i32; 3], f32> {
    let of = |n: &[f64]| ([n[0] as i32, n[1] as i32, n[2] as i32], (n[3] as f32).clamp(0.0, 100.0));
    numbers(v).chunks_exact(4).map(of).take(512).collect()
}
