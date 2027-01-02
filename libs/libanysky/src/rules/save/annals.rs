//! The books of a town. Crowns may be below zero.

use super::{In, Out, MOST};
use crate::rules::annals::{Annals, Season, LINES};

fn write_season(o: &mut Out, s: &Season) {
    for n in s.0 { o.num((n.unsigned_abs() << 1) | u64::from(n < 0)); }
}
fn read_season(i: &mut In) -> Option<Season> {
    let mut s = Season::default();
    for k in 0..LINES {
        let n = i.upto((MOST as u64) << 1)?;
        s.0[k] = (n >> 1) as i64 * if n & 1 != 0 { -1 } else { 1 };
    }
    Some(s)
}

pub(super) fn write(o: &mut Out, a: &Annals) {
    write_season(o, &a.now);
    a.past.iter().for_each(|s| write_season(o, s));
    o.num(u64::from(a.closed));
    o.num(u64::from(a.year.is_some()));
    if let Some(y) = &a.year { write_season(o, y); }
    a.today.iter().chain(&a.yesterday).for_each(|n| o.num(u64::from(*n)));
}

pub(super) fn read(i: &mut In) -> Option<Annals> {
    let mut a = Annals { now: read_season(i)?, ..Annals::default() };
    for s in &mut a.past { *s = read_season(i)?; }
    a.closed = i.upto(u64::from(u32::MAX))? as u32;
    a.year = if i.upto(1)? == 1 { Some(read_season(i)?) } else { None };
    for n in a.today.iter_mut().chain(&mut a.yesterday) { *n = i.upto(u64::from(u32::MAX))? as u32; }
    Some(a)
}
