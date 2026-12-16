//! Private memory cache for credential-free, default same-origin script GETs.
//! Script responses must never be confused with navigation or cookie-bearing
//! subresource responses. Only store complete, identity-encoded bodies.
extern crate alloc;
use alloc::{boxed::Box, sync::Arc, vec::Vec};

const MAX_ENTRIES: usize = 64;
const MAX_BYTES: usize = 4 * 1024 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_KEY: usize = 4096;
const MAX_SECS: u32 = 300;

pub(super) struct Entry {
    key: Box<str>,
    text: Arc<str>,
    stored_secs: u32,
    stored_ms: u32,
    ttl: u32,
}

impl Entry {
    pub(super) fn new(
        key: &str,
        text: &str,
        headers: &str,
        received_bytes: usize,
        now: u32,
        now_ms: u32,
        request_ms: u32,
    ) -> Option<Self> {
        if key.len() > MAX_KEY
            || text.is_empty()
            || text.len() > MAX_BODY
            || received_bytes > MAX_BODY
        {
            return None;
        }
        let ttl = freshness(headers, received_bytes, now, request_ms)?;
        Some(Self {
            key: key.into(),
            text: text.into(),
            stored_secs: now,
            stored_ms: now_ms,
            ttl,
        })
    }

    fn bytes(&self) -> usize {
        self.key.len() + self.text.len()
    }
}

pub(super) struct Cache {
    entries: Vec<Entry>,
    bytes: usize,
}

impl Cache {
    pub(super) const fn new() -> Self {
        Self {
            entries: Vec::new(),
            bytes: 0,
        }
    }

    pub(super) fn get(&mut self, key: &str, now: u32, now_ms: u32) -> Option<Arc<str>> {
        let i = self.entries.iter().position(|e| &*e.key == key)?;
        let entry = &self.entries[i];
        // Check both clocks to reject RTC rollback and uptime wraparound.
        if now < entry.stored_secs
            || now - entry.stored_secs >= entry.ttl
            || now_ms.wrapping_sub(entry.stored_ms) >= entry.ttl * 1000
        {
            self.remove(i);
            return None;
        }
        Some(entry.text.clone())
    }

    fn remove(&mut self, i: usize) {
        self.bytes -= self.entries.remove(i).bytes();
    }

    pub(super) fn invalidate(&mut self, key: &str) {
        if let Some(i) = self.entries.iter().position(|e| &*e.key == key) {
            self.remove(i);
        }
    }

    pub(super) fn put(&mut self, entry: Entry) {
        self.invalidate(&entry.key);
        while self.entries.len() >= MAX_ENTRIES || self.bytes + entry.bytes() > MAX_BYTES {
            self.remove(0);
        }
        self.bytes += entry.bytes();
        self.entries.push(entry);
    }
}

fn decimal(s: &str) -> Option<u32> {
    if !s.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

// RFC 9111 §§4.2.1–4.2.3. Conservative subset: a malformed or unsupported
// policy forces a normal GET. Never fall back to a heuristic for explicit expiry.
fn freshness(headers: &str, size: usize, now: u32, request_ms: u32) -> Option<u32> {
    if now == 0 {
        return None;
    }
    let mut length = None;
    let mut age = None;
    let mut max_age = None;
    let mut date = None;
    let mut expires = None;
    let mut modified = None;
    let mut lines = headers.lines();
    let mut status = lines.next()?.split_ascii_whitespace();
    if !matches!(status.next()?, "HTTP/1.1" | "HTTP/1.0") || status.next()? != "200" {
        return None;
    }
    for line in lines {
        if line.is_empty() {
            break;
        }
        let (name, value) = line.split_once(':')?;
        if name.trim() != name {
            return None;
        }
        let value = value.trim();
        if name.eq_ignore_ascii_case("Cache-Control") {
            for part in value.split(',') {
                let part = part.trim();
                if part.eq_ignore_ascii_case("public") || part.eq_ignore_ascii_case("immutable") {
                    continue;
                }
                let (directive, seconds) = part.split_once('=')?;
                if !directive.trim().eq_ignore_ascii_case("max-age") || max_age.is_some() {
                    return None;
                }
                max_age = Some(decimal(seconds.trim())?);
            }
        } else if name.eq_ignore_ascii_case("Vary") {
            // These request fields are constant for a given URL in Surf.
            if !value.split(',').all(|field| {
                ["Accept", "Accept-Encoding", "Accept-Language", "User-Agent"]
                    .iter()
                    .any(|allowed| field.trim().eq_ignore_ascii_case(allowed))
            }) {
                return None;
            }
        } else if [
            "Set-Cookie",
            "Set-Cookie2",
            "Content-Range",
            "Transfer-Encoding",
            "Content-Encoding",
            "Pragma",
            "WWW-Authenticate",
        ]
        .iter()
        .any(|n| name.eq_ignore_ascii_case(n))
        {
            return None;
        } else if name.eq_ignore_ascii_case("Content-Length") {
            if length.replace(decimal(value)?).is_some() {
                return None;
            }
        } else if name.eq_ignore_ascii_case("Age") {
            if age.replace(decimal(value)?).is_some() {
                return None;
            }
        } else if name.eq_ignore_ascii_case("Date") {
            if date.replace(http_date(value)?).is_some() {
                return None;
            }
        } else if name.eq_ignore_ascii_case("Expires") {
            if expires.replace(http_date(value)?).is_some() {
                return None;
            }
        } else if name.eq_ignore_ascii_case("Last-Modified") {
            if modified.replace(http_date(value)?).is_some() {
                return None;
            }
        }
    }
    if length? as usize != size {
        return None;
    }
    let date = date?;
    let lifetime = if let Some(seconds) = max_age {
        seconds
    } else if let Some(expiry) = expires {
        expiry.checked_sub(date)?
    } else {
        // A 200 response with no explicit expiry may use up to 10% of
        // the interval since Last-Modified, capped locally at five minutes.
        (date.checked_sub(modified?)? / 10).min(MAX_SECS)
    };
    let corrected_age = age.unwrap_or(0).saturating_add(request_ms.div_ceil(1000));
    let ttl = lifetime.checked_sub(corrected_age.max(now.saturating_sub(date)))?;
    (ttl > 0).then_some(ttl.min(MAX_SECS))
}

// IMF-fixdate only. Unrecognized date formats bypass this cache.
fn http_date(value: &str) -> Option<u32> {
    if value.len() != 29
        || !value.is_ascii()
        || !value.ends_with(" GMT")
        || &value[3..5] != ", "
        || &value[7..8] != " "
        || &value[11..12] != " "
        || &value[16..17] != " "
        || &value[19..20] != ":"
        || &value[22..23] != ":"
    {
        return None;
    }
    let month = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ]
    .iter()
    .position(|&m| m == &value[8..11])?;
    let year = decimal(&value[12..16])?;
    let day = decimal(&value[5..7])?;
    let hour = decimal(&value[17..19])?;
    let min = decimal(&value[20..22])?;
    let sec = decimal(&value[23..25])?;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    if year < 1970
        || day == 0
        || day > [31, 28 + leap as u32, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31][month]
        || hour >= 24
        || min >= 60
        || sec >= 60
    {
        return None;
    }
    let days = days_from_civil(year as i32, month as i32 + 1, day as i32) as u32;
    if ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"][days as usize % 7] != &value[..3] {
        return None;
    }
    days.checked_mul(86400)?
        .checked_add(hour * 3600 + min * 60 + sec)
}

pub(crate) fn days_from_civil(year: i32, month: i32, day: i32) -> i32 {
    let y = year - if month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let mp = month + if month > 2 { -3 } else { 9 };
    let doy = (153 * mp + 2) / 5 + day - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}
