//! What helpers and night walkers have learnt, as a part of a saved world.
//! Only the helper of the owner is kept, guests come with new numbers.

use alloc::vec::Vec;
use anyos_std::json::Value;

use crate::block;
use crate::life::learn::lesson::{Lesson, Part, MOST};
use crate::life::learn::{Apprentice, Lore};
use crate::net::server::HOST;

pub(super) fn numbers(v: &Value) -> Vec<f64> {
    v.as_array().into_iter().flatten().map(|n| n.as_f64().unwrap_or(0.0)).collect()
}

pub(super) fn list(numbers: impl Iterator<Item = f64>) -> Value {
    let mut out = Value::new_array();
    numbers.for_each(|n| out.push(n.into()));
    out
}

fn set_lesson(l: &Lesson) -> Value {
    let mut out = Value::new_object();
    out.set("faces", (l.faces as u32).into());
    out.set("parts", list(l.parts.iter().flat_map(|p| [p.at[0] as f64, p.at[1] as f64, p.at[2] as f64, p.id as f64, p.side as f64])));
    out
}

fn lesson(v: &Value) -> Lesson {
    let parts = numbers(&v["parts"]);
    let parts = parts.chunks_exact(5).take(MOST).filter_map(|p| {
        let at = [p[0] as i32, p[1] as i32, p[2] as i32];
        let id = Some(p[3] as block::Id).filter(|&id| block::is_collectible(id) && !block::is_vehicle(id))?;
        Some(Part { at, id, side: p[4] as u8 % 4 })
    });
    Lesson { parts: parts.collect(), faces: v["faces"].as_u64().unwrap_or(0) as u8 % 4 }
}

pub fn write(lore: &Lore) -> Value {
    let mut out = Value::new_object();
    out.set("tactics", list(lore.tactics.worth.iter().map(|w| *w as f64)));
    out.set("nights", (lore.nights as u32).into());
    if let Some(h) = lore.helpers.get(&HOST) {
        let mut item = Value::new_object();
        item.set("now", set_lesson(&h.works.now));
        item.set("before", set_lesson(&h.works.before));
        item.set("skills", list(h.skills.0.iter().map(|s| *s as f64)));
        item.set("taste", list(h.taste.list.iter().flat_map(|t| [t.0 as f64, t.1 as f64])));
        item.set("fears", list(h.fears.list.iter().flat_map(|(c, left)| [c[0] as f64, c[1] as f64, c[2] as f64, *left as f64])));
        out.set("helper", item);
    }
    out
}

pub fn read(v: &Value) -> Lore {
    let mut lore = Lore::default();
    for (to, from) in lore.tactics.worth.iter_mut().zip(numbers(&v["tactics"])) {
        *to = (from as f32).clamp(0.0, 1.0);
    }
    lore.nights = v["nights"].as_u64().unwrap_or(0).min(u16::MAX as u64) as u16;
    let h = &v["helper"];
    if h.as_object().is_none() {
        return lore;
    }
    let mut known = Apprentice::default();
    (known.works.now, known.works.before) = (lesson(&h["now"]), lesson(&h["before"]));
    for (to, from) in known.skills.0.iter_mut().zip(numbers(&h["skills"])) {
        *to = (from as f32).clamp(0.0, 1000.0);
    }
    known.taste.list = numbers(&h["taste"]).chunks_exact(2).take(16).map(|t| (t[0] as block::Id, (t[1] as f32).clamp(0.0, 100.0))).collect();
    known.fears.list = numbers(&h["fears"]).chunks_exact(4).take(24).map(|f| ([f[0] as i32, f[1] as i32, f[2] as i32], (f[3] as f32).clamp(0.0, 1200.0))).collect();
    lore.helpers.insert(HOST, known);
    lore
}
