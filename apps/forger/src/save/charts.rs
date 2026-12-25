//! Places somebody has heard of.

use alloc::vec::Vec;
use anyos_std::json::Value;

use super::lore::{list, numbers};
use crate::land::hoard::{kind, Chart, MOST};

pub fn write(charts: &[Chart]) -> Value {
    list(charts.iter().flat_map(|c| [c.at[0] as f64, c.at[1] as f64, c.at[2] as f64, c.kind as u8 as f64, c.seen as u8 as f64]))
}

pub fn read(v: &Value) -> Vec<Chart> {
    let of = |n: &[f64]| Some(Chart { at: [n[0] as i32, n[1] as i32, n[2] as i32], kind: kind(n[3] as u8)?, seen: n[4] != 0.0 });
    numbers(v).chunks_exact(5).filter_map(of).take(MOST).collect()
}
