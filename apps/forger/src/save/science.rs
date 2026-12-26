//! What has been found out, and the cores of reactors.

use alloc::collections::BTreeMap;
use anyos_std::json::Value;

use super::lore::{list, numbers};
use crate::reactor::{Core, COLD};
use crate::research::ALL;
use crate::sim::science::Science;

pub fn write(s: &Science) -> Value {
    let mut out = Value::new_object();
    out.set("known", s.research.known.into());
    out.set("deeds", list(s.research.deeds.iter().map(|d| *d as f64)));
    out.set("made", s.made.into());
    out.set("visited", list(s.visited.iter().flatten().map(|c| *c as f64)));
    out
}

pub fn read(v: &Value) -> Science {
    let mut s = Science::default();
    s.research.known = v["known"].as_u64().unwrap_or(0) as u32 & ALL;
    for (to, from) in s.research.deeds.iter_mut().zip(numbers(&v["deeds"])) {
        *to = from as u32;
    }
    s.made = v["made"].as_u64().unwrap_or(0) as u32;
    s.visited = numbers(&v["visited"]).chunks_exact(3).map(|c| [c[0] as i32, c[1] as i32, c[2] as i32]).collect();
    s
}

pub fn write_cores(cores: &BTreeMap<[i32; 3], Core>) -> Value {
    let part = |(at, c): (&[i32; 3], &Core)| [at[0] as f64, at[1] as f64, at[2] as f64, c.heat as f64, c.flux as f64, c.after as f64, c.fuel as f64, c.rods as f64, c.damage as f64];
    list(cores.iter().flat_map(part))
}

pub fn read_cores(v: &Value) -> BTreeMap<[i32; 3], Core> {
    let numbers = numbers(v);
    let core = |c: &[f64]| {
        let part = |i: usize| (c[i] as f32).clamp(0.0, 1.0);
        ([c[0] as i32, c[1] as i32, c[2] as i32], Core { heat: (c[3] as f32).clamp(COLD, 2800.0), flux: part(4), after: part(5), fuel: part(6), rods: part(7), damage: part(8) })
    };
    numbers.chunks_exact(9).map(core).collect()
}
