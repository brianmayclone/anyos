//! What the clock on the mainboard shows.
//!
//! anyOS alone would keep it in UTC, Windows keeps it in local time. The first
//! answer of a time server tells which one it is. That is remembered and the
//! clock is left as it is, because two systems that both adjust it for summer
//! time would adjust it twice.

/// How far a clock may be off and still count as "shows this time".
const NEAR: i64 = 120;
/// The hardware clock counts whole seconds, smaller differences are noise.
const PRECISE: i64 = 2;
const QUARTER: i64 = 900;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Verdict {
    /// Quarters of an hour that the hardware clock is ahead of UTC.
    pub ahead: i8,
    /// The clock is wrong and has to be set.
    pub wrong: bool,
}

/// `off` is what the hardware clock shows minus UTC, in seconds. `zone` holds
/// the offsets of the chosen zone in winter and summer; without a choice any
/// full hour may be local time. `known` is the last verdict.
pub fn judge(off: i64, zone: Option<[i32; 2]>, known: i8) -> Verdict {
    let near = |seconds: i64| (off - seconds).abs() <= NEAR;
    let local = match zone {
        Some(offsets) => offsets.into_iter().map(i64::from).find(|o| near(*o)),
        None => Some((off + 1800).div_euclid(3600) * 3600).filter(|o| near(*o) && (-12..=14).contains(&(*o / 3600))),
    };
    let base = if near(0) { 0 } else { local.unwrap_or(known as i64 * QUARTER) };
    Verdict { ahead: (base / QUARTER) as i8, wrong: (off - base).abs() > PRECISE }
}

/// The remembered verdict, 0 if there is none.
pub fn parse(text: &str) -> i8 {
    text.trim().parse().ok().filter(|q| (-48..=56).contains(q)).unwrap_or(0)
}
