//! Calendar and event data model plus recurrence expansion.
use crate::date::*;
use alloc::{string::String, vec::Vec};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Freq {
    None,
    Daily,
    Weekly,
    Monthly,
    Yearly,
}

/// Recurrence rule (RFC 5545 subset: FREQ, INTERVAL, COUNT, UNTIL, BYDAY for weekly).
#[derive(Clone, PartialEq, Debug)]
pub struct Rule {
    pub freq: Freq,
    pub interval: u32,
    /// 0 = unlimited.
    pub count: u32,
    /// Last day (inclusive) as day number; `i64::MAX` = unlimited.
    pub until: i64,
    /// Bit n set = weekday n (0 = Monday). 0 = same weekday as start.
    pub byday: u8,
    /// Original RRULE text if it uses features we only approximate. Written back
    /// verbatim as long as the user does not edit the recurrence.
    pub raw: String,
}

impl Rule {
    pub fn none() -> Self {
        Rule { freq: Freq::None, interval: 1, count: 0, until: i64::MAX, byday: 0, raw: String::new() }
    }
    pub fn is_none(&self) -> bool {
        self.freq == Freq::None
    }
}

#[derive(Clone, Debug)]
pub struct Event {
    pub uid: String,
    pub cal: u32,
    pub title: String,
    pub location: String,
    pub notes: String,
    /// Local minutes. For all-day events a multiple of 1440.
    pub start: i64,
    /// Exclusive end. For all-day events a multiple of 1440 (> start).
    pub end: i64,
    pub all_day: bool,
    pub rule: Rule,
    /// Excluded occurrence days (day numbers).
    pub exdates: Vec<i64>,
    /// Day number of the replaced occurrence if this is a RECURRENCE-ID override.
    pub rid: Option<i64>,
    /// IANA zone of DTSTART as found on the server (empty: UTC / app zone). Written back unchanged.
    pub tzid: String,
    /// Minutes before start for a reminder, or -1.
    pub reminder: i32,
    /// Unknown VEVENT lines (ATTENDEE, VALARM blocks…) preserved on write-back.
    pub extra: Vec<String>,
    /// Server resource path and entity tag for CalDAV.
    pub href: String,
    pub etag: String,
    /// Needs to be uploaded.
    pub dirty: bool,
    /// Deleted locally, still to be removed on the server.
    pub deleted: bool,
}

impl Event {
    pub fn new(uid: String, cal: u32, start: i64, end: i64, all_day: bool) -> Self {
        Event {
            uid,
            cal,
            title: String::new(),
            location: String::new(),
            notes: String::new(),
            start,
            end,
            all_day,
            rule: Rule::none(),
            exdates: Vec::new(),
            rid: None,
            tzid: String::new(),
            reminder: -1,
            extra: Vec::new(),
            href: String::new(),
            etag: String::new(),
            dirty: true,
            deleted: false,
        }
    }

    pub fn duration(&self) -> i64 {
        (self.end - self.start).max(0)
    }

    pub fn first_day(&self) -> i64 {
        day_of(self.start)
    }

    /// Last day (inclusive) the event touches.
    pub fn last_day(&self) -> i64 {
        day_of((self.end - 1).max(self.start))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Local,
    CalDav,
    Ics,
    Microsoft,
}

#[derive(Clone, Debug)]
pub struct Calendar {
    pub id: u32,
    pub name: String,
    pub color: u32,
    pub visible: bool,
    pub kind: Kind,
    pub url: String,
    pub user: String,
    /// Password, or the OAuth refresh token for `oauth` calendars (keyring only).
    pub pass: String,
    /// Signed in with Google OAuth (Bearer token instead of Basic auth).
    pub oauth: bool,
    /// Secret loaded from a legacy plaintext file that could not be moved to the keyring.
    pub legacy_plain: bool,
    pub readonly: bool,
    pub ctag: String,
    pub last_sync: i64,
}

impl Calendar {
    pub fn local(id: u32, name: &str, color: u32) -> Self {
        Calendar {
            id,
            name: name.into(),
            color,
            visible: true,
            kind: Kind::Local,
            url: String::new(),
            user: String::new(),
            pass: String::new(),
            oauth: false,
            legacy_plain: false,
            readonly: false,
            ctag: String::new(),
            last_sync: 0,
        }
    }
}

/// One concrete instance of an event inside the visible range.
#[derive(Clone, Copy, Debug)]
pub struct Occ {
    /// Index into the event vector.
    pub ev: usize,
    pub start: i64,
    pub end: i64,
}

/// A RECURRENCE-ID override for the instance of `master` on `day`
/// (same time of day and duration as the series, no rule of its own).
pub fn make_override(master: &Event, day: i64) -> Event {
    let mut o = master.clone();
    o.rule = Rule::none();
    o.exdates = Vec::new();
    o.rid = Some(day);
    o.start = day * MIN_PER_DAY + minute_of_day(master.start);
    o.end = o.start + master.duration();
    o.deleted = false;
    o
}

/// Remove the instance on `day` from series `uid`: drop its override (if any)
/// and add an EXDATE to the master. Returns the master's index.
pub fn exclude_occurrence(events: &mut Vec<Event>, uid: &str, day: i64) -> Option<usize> {
    events.retain(|e| !(e.uid == uid && e.rid == Some(day)));
    let m = events.iter().position(|e| e.uid == uid && e.rid.is_none())?;
    if !events[m].exdates.contains(&day) {
        events[m].exdates.push(day);
    }
    Some(m)
}

const MAX_ITER: u32 = 20000;

/// Expand `ev` into occurrences intersecting `[from_day, to_day)`.
/// `hidden` lists days on which override events replace the master instance.
pub fn expand(idx: usize, ev: &Event, from_day: i64, to_day: i64, hidden: &[i64], out: &mut Vec<Occ>) {
    let lo = from_day * MIN_PER_DAY;
    let hi = to_day * MIN_PER_DAY;
    let dur = ev.duration();
    let mut push = |start: i64| {
        let d = day_of(start);
        if ev.exdates.contains(&d) || hidden.contains(&d) {
            return;
        }
        if start < hi && start + dur.max(1) > lo {
            out.push(Occ { ev: idx, start, end: start + dur });
        }
    };

    let r = &ev.rule;
    if r.freq == Freq::None {
        push(ev.start);
        return;
    }
    let interval = r.interval.max(1) as i64;
    let tod = minute_of_day(ev.start);
    let sday = day_of(ev.start);
    let until = r.until;
    let mut n: u32 = 0; // occurrences generated so far (for COUNT)
    let limited = r.count > 0;

    match r.freq {
        Freq::Daily => {
            let mut k = if limited || ev.end <= lo { 0 } else { ((from_day - sday) / interval - 1).max(0) };
            for _ in 0..MAX_ITER {
                let day = sday + k * interval;
                if day > until || day * MIN_PER_DAY >= hi {
                    break;
                }
                if limited {
                    n += 1;
                    if n > r.count {
                        break;
                    }
                }
                push(day * MIN_PER_DAY + tod);
                k += 1;
            }
        }
        Freq::Weekly => {
            let mask = if r.byday == 0 { 1u8 << weekday(sday) } else { r.byday };
            let base = week_start(sday);
            let mut w = if limited { 0 } else { ((from_day - base) / (7 * interval) - 1).max(0) };
            'outer: for _ in 0..MAX_ITER {
                let wk = base + w * 7 * interval;
                if wk * MIN_PER_DAY >= hi || wk > until {
                    break;
                }
                for wd in 0..7u32 {
                    if mask & (1 << wd) == 0 {
                        continue;
                    }
                    let day = wk + wd as i64;
                    if day < sday {
                        continue;
                    }
                    if day > until {
                        break 'outer;
                    }
                    if limited {
                        n += 1;
                        if n > r.count {
                            break 'outer;
                        }
                    }
                    push(day * MIN_PER_DAY + tod);
                }
                w += 1;
            }
        }
        Freq::Monthly | Freq::Yearly => {
            let step = if r.freq == Freq::Monthly { interval } else { interval * 12 } as i32;
            let (y0, m0, dom) = civil_from_days(sday);
            let first = days_from_civil(y0, m0, 1);
            for k in 0..MAX_ITER as i32 {
                let (y, m, _) = civil_from_days(add_months(first, k * step));
                // Skip months that do not have this day (31st etc.) like RFC 5545.
                if dom > days_in_month(y, m) {
                    if days_from_civil(y, m, 1) * MIN_PER_DAY >= hi {
                        break;
                    }
                    continue;
                }
                let day = days_from_civil(y, m, dom);
                if day > until || day * MIN_PER_DAY >= hi {
                    break;
                }
                if limited {
                    n += 1;
                    if n > r.count {
                        break;
                    }
                }
                push(day * MIN_PER_DAY + tod);
            }
        }
        Freq::None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn ev(freq: Freq, count: u32) -> Event {
        let mut e = Event::new("u".into(), 1, make(2026, 12, 14, 9, 0), make(2026, 12, 14, 10, 0), false);
        e.rule = Rule { freq, interval: 1, count, until: i64::MAX, byday: 0, raw: String::new() };
        e
    }
    #[test]
    fn single() {
        let e = ev(Freq::None, 0);
        let mut o = Vec::new();
        expand(0, &e, days_from_civil(2026, 12, 14), days_from_civil(2026, 12, 15), &[], &mut o);
        assert_eq!(o.len(), 1);
    }
    #[test]
    fn daily_count() {
        let e = ev(Freq::Daily, 3);
        let mut o = Vec::new();
        expand(0, &e, days_from_civil(2026, 12, 1), days_from_civil(2027, 1, 30), &[], &mut o);
        assert_eq!(o.len(), 3);
    }
    #[test]
    fn weekly_byday() {
        let mut e = ev(Freq::Weekly, 0);
        e.rule.byday = 0b0010101; // Mo, We, Fr
        let mut o = Vec::new();
        expand(0, &e, days_from_civil(2026, 12, 14), days_from_civil(2026, 12, 21), &[], &mut o);
        assert_eq!(o.len(), 3);
    }
    #[test]
    fn monthly_skips_missing_day() {
        let mut e = ev(Freq::Monthly, 0);
        e.start = make(2026, 1, 31, 9, 0);
        e.end = make(2026, 1, 31, 10, 0);
        let mut o = Vec::new();
        expand(0, &e, days_from_civil(2026, 1, 1), days_from_civil(2026, 5, 1), &[], &mut o);
        assert_eq!(o.len(), 2); // Jan 31, Mar 31
    }
    #[test]
    fn yearly_exdate_and_hidden() {
        let mut e = ev(Freq::Yearly, 0);
        e.exdates.push(days_from_civil(2027, 12, 14));
        let mut o = Vec::new();
        expand(0, &e, days_from_civil(2026, 1, 1), days_from_civil(2030, 1, 1), &[days_from_civil(2028, 12, 14)], &mut o);
        assert_eq!(o.len(), 2); // 2026 and 2029 (2027 excluded, 2028 overridden)
    }
    #[test]
    fn fast_forward_matches_full() {
        let e = ev(Freq::Daily, 0);
        let mut o = Vec::new();
        expand(0, &e, days_from_civil(2030, 3, 1), days_from_civil(2030, 3, 8), &[], &mut o);
        assert_eq!(o.len(), 7);
    }
    #[test]
    fn single_occurrence_override_and_exclude() {
        let m = ev(Freq::Daily, 0);
        let day = days_from_civil(2026, 12, 15);
        let mut o = make_override(&m, day);
        o.start += 300; // moved to 14:00
        o.end += 300;
        let mut evs = alloc::vec![m, o];
        let hidden: Vec<i64> = evs.iter().filter_map(|e| e.rid).collect();
        let mut out = Vec::new();
        expand(0, &evs[0], day - 1, day + 2, &hidden, &mut out);
        assert_eq!(out.len(), 2); // 14th and 16th; the 15th is replaced
        let mut ov = Vec::new();
        expand(1, &evs[1], day, day + 1, &[], &mut ov);
        assert_eq!((ov.len(), minute_of_day(ov[0].start)), (1, 14 * 60));
        // Deleting that instance drops the override and excludes the day.
        assert_eq!(exclude_occurrence(&mut evs, "u", day), Some(0));
        assert_eq!(evs.len(), 1);
        let mut out = Vec::new();
        expand(0, &evs[0], day - 1, day + 2, &[], &mut out);
        assert_eq!(out.len(), 2);
    }
}
