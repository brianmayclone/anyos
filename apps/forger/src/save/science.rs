//! What has been found out, the cores of reactors, boilers and the Tokamaks.

use alloc::collections::BTreeMap;
use anyos_std::json::Value;

use super::lore::{list, numbers};
use crate::reactor::{Core, COLD};
use crate::research::ALL;
use crate::sim::firebox::{self, Firebox};
use crate::sim::science::Science;
use crate::tokamak::{Ring, Wish, WARM};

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

pub fn write_boilers(boilers: &BTreeMap<[i32; 3], Firebox>) -> Value {
    list(boilers.iter().flat_map(|(at, f)| [at[0] as f64, at[1] as f64, at[2] as f64, f.coal as f64, f.fire as f64, f.heat as f64]))
}

pub fn read_boilers(v: &Value) -> BTreeMap<[i32; 3], Firebox> {
    let fire = |c: &[f64]| Firebox { coal: (c[3] as f32).clamp(0.0, firebox::BUNKER), fire: (c[4] as f32).clamp(0.0, 1.0), heat: (c[5] as f32).clamp(firebox::COLD, firebox::PLUG) };
    numbers(v).chunks_exact(6).map(|c| ([c[0] as i32, c[1] as i32, c[2] as i32], fire(c))).collect()
}

pub type Rings = BTreeMap<[i32; 3], (Ring, Wish)>;

pub fn write_rings(rings: &Rings) -> Value {
    let part = |(at, (r, w)): (&[i32; 3], &(Ring, Wish))| {
        let [x, y, z] = at.map(|v| v as f64);
        [x, y, z, r.cold as f64, r.field as f64, r.gas as f64, r.heat as f64, r.fuel as f64, r.wear as f64, w.field as f64, w.gas as f64, w.heating as f64]
    };
    list(rings.iter().flat_map(part))
}

pub fn read_rings(v: &Value) -> Rings {
    let ring = |c: &[f64]| {
        let part = |i: usize| (c[i] as f32).clamp(0.0, 1.0);
        let ring = Ring { cold: (c[3] as f32).clamp(1.0, WARM), field: part(4), gas: part(5), heat: (c[6] as f32).clamp(0.0, 600.0), fuel: part(7), wear: part(8) };
        ([c[0] as i32, c[1] as i32, c[2] as i32], (ring, Wish { field: part(9), gas: part(10), heating: part(11) }))
    };
    numbers(v).chunks_exact(12).map(ring).collect()
}
