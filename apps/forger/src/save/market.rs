//! Stocks and moods of the villages somebody has seen.

use anyos_std::json::Value;

use super::lore::{list, numbers};
use crate::life::market::{Market, Markets, Trade, GOODS};

pub fn write(m: &Markets) -> Value {
    let mut out = Value::new_object();
    out.set("now", m.now.into());
    let mut all = Value::new_array();
    for (at, v) in &m.all {
        let mut item = Value::new_object();
        item.set("at", list(at.iter().map(|c| *c as f64)));
        item.set("trades", list(v.trades.iter().map(|t| *t as u8 as f64)));
        item.set("stock", list(v.stock.iter().flat_map(|(id, n)| [*id as f64, *n as f64])));
        item.set("seen", v.seen.into());
        item.set("grudge", (v.grudge as f64).into());
        all.push(item);
    }
    out.set("villages", all);
    out
}

fn market(v: &Value) -> Option<([i32; 3], Market)> {
    let at = numbers(&v["at"]);
    let at = [*at.first()? as i32, *at.get(1)? as i32, *at.get(2)? as i32];
    let mut trades = numbers(&v["trades"]).into_iter().map(|t| Trade::from_u8(t as u8));
    let mut next = || trades.next().flatten();
    let trades = [next()?, next()?, next()?, next()?, next()?];
    let known = |id: crate::block::Id| GOODS.iter().any(|g| g.0 == id);
    let stock = numbers(&v["stock"]).chunks_exact(2).map(|s| (s[0] as crate::block::Id, (s[1] as f32).clamp(0.0, 9999.0))).filter(|s| known(s.0)).collect();
    let seen = v["seen"].as_u64().unwrap_or(0) as u32;
    Some((at, Market { trades, stock, seen, grudge: (v["grudge"].as_f64().unwrap_or(0.0) as f32).clamp(0.0, 1.0), lit: false }))
}

pub fn read(v: &Value) -> Markets {
    let all = v["villages"].as_array().into_iter().flatten().filter_map(market).take(512).collect();
    Markets { now: v["now"].as_u64().unwrap_or(0).min(u32::MAX as u64 / 2) as u32, rest: 0.0, all }
}
