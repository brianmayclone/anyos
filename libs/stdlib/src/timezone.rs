//! The time zone of the system.
//!
//! `sys::time` and the kernel only know UTC. Everything a person reads as a
//! clock time or as "today" goes through this module, so all programs agree.
//!
//! The chosen zone is one line in `/System/settings/timezone.conf`: the IANA
//! name, a tab and its rule in POSIX notation, for example
//! `Europe/Berlin<TAB>CET-1CEST,M3.5.0,M10.5.0/3`. The rules are the current
//! ones; a time from years with other rules can be off by the difference.
//! `/System/timezones.tsv` holds the choices (see `tools/timezones.py`).

use alloc::string::String;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, Ordering};

pub const CONF_PATH: &str = "/System/settings/timezone.conf";
pub const NETWORK_PATH: &str = "/System/settings/network-time.conf";
pub const LIST_PATH: &str = "/System/timezones.tsv";

const DAY: i64 = 86_400;

/// Days since 1970-01-01 of a date in the Gregorian calendar.
pub fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let y = year as i64 - (month <= 2) as i64;
    let era = y.div_euclid(400);
    let yoe = y.rem_euclid(400);
    let doy = (153 * ((month as i64 + 9) % 12) + 2) / 5 + day as i64 - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

pub fn civil_from_days(days: i64) -> (i32, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + (month <= 2) as i64;
    (year as i32, month as u32, (doy - (153 * mp + 2) / 5 + 1) as u32)
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct DateTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

impl DateTime {
    pub fn from_seconds(seconds: i64) -> Self {
        let (year, month, day) = civil_from_days(seconds.div_euclid(DAY));
        let rest = seconds.rem_euclid(DAY) as u32;
        Self { year, month, day, hour: rest / 3600, minute: rest / 60 % 60, second: rest % 60 }
    }

    pub fn seconds(&self) -> i64 {
        days_from_civil(self.year, self.month, self.day) * DAY
            + (self.hour * 3600 + self.minute * 60 + self.second) as i64
    }
}

/// "Month m, week w, day d" at a time of day that may lie outside the day.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
struct Change {
    month: u32,
    week: u32,
    weekday: u32,
    seconds: i64,
}

impl Change {
    /// Seconds since 1970 on the clock that is valid before the change.
    fn in_year(&self, year: i32) -> i64 {
        let first = days_from_civil(year, self.month, 1);
        let next = if self.month == 12 { (year + 1, 1) } else { (year, self.month + 1) };
        let length = days_from_civil(next.0, next.1, 1) - first;
        // 1970-01-01 was a Thursday, Sunday is 0.
        let start = (first + 4).rem_euclid(7);
        let mut day = (self.weekday as i64 - start).rem_euclid(7) + (self.week as i64 - 1) * 7;
        if day >= length {
            day -= 7;
        }
        (first + day) * DAY + self.seconds
    }
}

/// The rule of a time zone.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Zone {
    /// Seconds east of UTC.
    standard: i32,
    summer: Option<(i32, Change, Change)>,
}

/// Reads POSIX TZ notation from the front.
struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, byte: u8) -> bool {
        let found = self.0.first() == Some(&byte);
        if found {
            self.0 = &self.0[1..];
        }
        found
    }

    fn name(&mut self) -> Option<()> {
        let length = if self.take(b'<') {
            let end = self.0.iter().position(|b| *b == b'>')?;
            self.0 = &self.0[end + 1..];
            return Some(());
        } else {
            self.0.iter().take_while(|b| b.is_ascii_alphabetic()).count()
        };
        self.0 = &self.0[length..];
        (length >= 3).then_some(())
    }

    fn number(&mut self) -> Option<u32> {
        let length = self.0.iter().take_while(|b| b.is_ascii_digit()).count();
        if !(1..=3).contains(&length) {
            return None;
        }
        let value = self.0[..length].iter().fold(0, |n, b| n * 10 + (b - b'0') as u32);
        self.0 = &self.0[length..];
        Some(value)
    }

    /// `[+-]hh[:mm[:ss]]` in seconds.
    fn time(&mut self) -> Option<i32> {
        let negative = self.take(b'-');
        if !negative {
            self.take(b'+');
        }
        let mut total = self.number()? * 3600;
        if self.take(b':') {
            total += self.number()? * 60;
            if self.take(b':') {
                total += self.number()?;
            }
        }
        (total <= 167 * 3600 + 3599).then_some(if negative { -(total as i32) } else { total as i32 })
    }

    fn change(&mut self) -> Option<Change> {
        if !self.take(b',') || !self.take(b'M') {
            return None;
        }
        let month = self.number()?;
        let week = if self.take(b'.') { self.number()? } else { return None };
        let weekday = if self.take(b'.') { self.number()? } else { return None };
        let seconds = if self.take(b'/') { self.time()? } else { 7200 } as i64;
        ((1..=12).contains(&month) && (1..=5).contains(&week) && weekday < 7)
            .then_some(Change { month, week, weekday, seconds })
    }
}

impl Zone {
    pub const UTC: Self = Self { standard: 0, summer: None };

    /// Reads a rule in POSIX notation.
    pub fn parse(rule: &str) -> Option<Self> {
        let mut r = Reader(rule.as_bytes());
        r.name()?;
        // POSIX counts west of UTC.
        let standard = -r.time()?;
        let mut summer = None;
        if !r.0.is_empty() {
            r.name()?;
            let offset = if r.0.first() == Some(&b',') { standard + 3600 } else { -r.time()? };
            summer = Some((offset, r.change()?, r.change()?));
        }
        let sane = |offset: i32| offset.abs() <= 15 * 3600;
        (r.0.is_empty() && sane(standard) && summer.map_or(true, |s| sane(s.0)))
            .then_some(Self { standard, summer })
    }

    /// Seconds east of UTC at a UTC time.
    pub fn offset_at(&self, utc: i64) -> i32 {
        let Some((offset, begin, end)) = &self.summer else { return self.standard };
        let year = civil_from_days((utc + self.standard as i64).div_euclid(DAY)).0;
        let begin = begin.in_year(year) - self.standard as i64;
        let end = end.in_year(year) - *offset as i64;
        let summer = if begin < end {
            (begin..end).contains(&utc)
        } else {
            !(end..begin).contains(&utc)
        };
        if summer { *offset } else { self.standard }
    }

    pub fn to_local(&self, utc: i64) -> i64 {
        utc + self.offset_at(utc) as i64
    }

    /// A clock time that occurs twice means the first one. One that is
    /// skipped in spring moves on by the skipped time.
    pub fn to_utc(&self, local: i64) -> i64 {
        let Some((summer, ..)) = self.summer else { return local - self.standard as i64 };
        let (large, small) = (self.standard.max(summer) as i64, self.standard.min(summer) as i64);
        let first = local - large;
        if self.to_local(first) == local { first } else { local - small }
    }
}

// ── The zone of this system ─────────────────────────────────────────────

/// Programs that run for long notice a new zone after this time.
const RELOAD_MS: u32 = 3000;

struct Cached {
    id: String,
    zone: Zone,
    read_at: u32,
}

struct Cache {
    busy: AtomicBool,
    value: UnsafeCell<Option<Cached>>,
}

// `busy` lets one thread at a time at the value.
unsafe impl Sync for Cache {}

static CACHE: Cache = Cache { busy: AtomicBool::new(false), value: UnsafeCell::new(None) };

impl Cache {
    /// Without waiting: `None` if another thread is at it.
    fn with<R>(&self, work: impl FnOnce(&mut Option<Cached>) -> R) -> Option<R> {
        if self.busy.swap(true, Ordering::Acquire) {
            return None;
        }
        let result = work(unsafe { &mut *self.value.get() });
        self.busy.store(false, Ordering::Release);
        Some(result)
    }
}

/// Name and rule from one line of the settings file or of the list, in which
/// more columns may follow.
pub fn parse_line(line: &str) -> Option<(&str, Zone)> {
    let mut columns = line.trim_end().split('\t');
    let id = columns.next().filter(|id| !id.is_empty())?;
    Some((id, Zone::parse(columns.next()?)?))
}

/// Until someone chooses a zone, the language says where the computer is.
/// English is spoken in too many zones for a guess.
fn fallback(language: &str) -> &'static str {
    match language.trim() {
        "de" => "Europe/Berlin\tCET-1CEST,M3.5.0,M10.5.0/3",
        "fr" => "Europe/Paris\tCET-1CEST,M3.5.0,M10.5.0/3",
        "it" => "Europe/Rome\tCET-1CEST,M3.5.0,M10.5.0/3",
        "es" => "Europe/Madrid\tCET-1CEST,M3.5.0,M10.5.0/3",
        "pl" => "Europe/Warsaw\tCET-1CEST,M3.5.0,M10.5.0/3",
        "gsw" => "Europe/Zurich\tCET-1CEST,M3.5.0,M10.5.0/3",
        _ => "UTC\tUTC0",
    }
}

/// Name, tab and POSIX rule of the zone of this system, for programs that
/// bring their own code for time zones.
pub fn system_line() -> String {
    let line = crate::fs::read_to_string(CONF_PATH).unwrap_or_default();
    if parse_line(&line).is_some() {
        return line.trim_end().into();
    }
    let language = crate::fs::read_to_string("/System/settings/language.conf");
    fallback(&language.unwrap_or_default()).into()
}

fn load() -> (String, Zone) {
    let line = system_line();
    let (id, zone) = parse_line(&line).unwrap_or(("UTC", Zone::UTC));
    (String::from(id), zone)
}

/// Work with name and rule of the zone of this system.
fn with_system<R>(work: impl Fn(&str, Zone) -> R) -> R {
    let now = crate::sys::uptime_ms();
    let cached = CACHE.with(|cached| {
        let fresh = cached.as_ref().is_some_and(|c| now.wrapping_sub(c.read_at) < RELOAD_MS);
        if !fresh {
            let (id, zone) = load();
            *cached = Some(Cached { id, zone, read_at: now });
        }
        cached.as_ref().map(|c| work(&c.id, c.zone))
    });
    cached.flatten().unwrap_or_else(|| {
        let (id, zone) = load();
        work(&id, zone)
    })
}

/// The rule of the zone of this system.
pub fn system() -> Zone {
    with_system(|_, zone| zone)
}

/// The zone that someone chose, without the guess from the language.
pub fn chosen() -> Option<Zone> {
    let line = crate::fs::read_to_string(CONF_PATH).ok()?;
    parse_line(&line).map(|(_, zone)| zone)
}

/// Whether the clock follows a time server. It does unless switched off.
pub fn network_time() -> bool {
    crate::fs::read_to_string(NETWORK_PATH).map_or(true, |text| text.trim() != "off")
}

pub fn set_network_time(on: bool) -> bool {
    crate::fs::write_bytes(NETWORK_PATH, if on { b"on\n" } else { b"off\n" }).is_ok()
}

/// The IANA name of the zone of this system.
pub fn system_id() -> String {
    with_system(|id, _| String::from(id))
}

/// Store the zone for the whole system. `line` comes from the list.
pub fn set_system(line: &str) -> bool {
    let mut columns = line.trim_end().split('\t');
    let (Some((id, _)), Some(rule)) = (parse_line(line), columns.nth(1)) else { return false };
    let saved = crate::fs::write_bytes(CONF_PATH, alloc::format!("{id}\t{rule}\n").as_bytes());
    CACHE.with(|cached| *cached = None);
    saved.is_ok()
}

/// The record of `sys::time` as seconds since 1970, if it holds a date.
fn seconds_of(t: &[u8; 8]) -> Option<i64> {
    let time = DateTime {
        year: u16::from_le_bytes([t[0], t[1]]) as i32,
        month: t[2] as u32,
        day: t[3] as u32,
        hour: t[4] as u32,
        minute: t[5] as u32,
        second: t[6] as u32,
    };
    ((1..=12).contains(&time.month) && time.day > 0).then(|| time.seconds())
}

/// Seconds since 1970 in UTC, 0 without a usable clock.
pub fn now_utc() -> i64 {
    let mut t = [0u8; 8];
    crate::sys::time(&mut t);
    seconds_of(&t).unwrap_or(0)
}

/// A stored time, such as the one of a file, for people to read.
pub fn local(utc: i64) -> DateTime {
    DateTime::from_seconds(system().to_local(utc))
}

/// Date and time of day here and now.
pub fn now() -> DateTime {
    local(now_utc())
}

/// Like `sys::time`, but in the zone of this system. Reads the settings from
/// the disk now and then.
pub fn local_time(buf: &mut [u8; 8]) -> u32 {
    local_time_in(system(), buf)
}

/// Like `local_time`, but never reads the disk.
pub fn local_time_in(zone: Zone, buf: &mut [u8; 8]) -> u32 {
    let result = crate::sys::time(buf);
    if let Some(utc) = seconds_of(buf) {
        let t = DateTime::from_seconds(zone.to_local(utc));
        let year = (t.year as u16).to_le_bytes();
        *buf = [
            year[0], year[1], t.month as u8, t.day as u8, t.hour as u8, t.minute as u8, t.second as u8, 0,
        ];
    }
    result
}
