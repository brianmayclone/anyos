//! Separate private caches for default script GETs and classic script elements.
//! Script responses must never be confused with navigation or cookie-bearing
//! subresource responses. Classic scripts also retain the original response headers.
extern crate alloc;
use alloc::{boxed::Box, sync::Arc, vec::Vec};

pub(super) const MAX_ENTRIES: usize = 512;
pub(super) const MAX_BYTES: usize = 8 * 1024 * 1024;
const MAX_BODY: usize = 1024 * 1024;
const MAX_KEY: usize = 4096;
const MAX_SECS: u32 = 300;
// A news page loads several hundred script files. They have to survive the
// next page view, or every module of the graph costs a round trip again.
pub(super) const CLASSIC_ENTRIES: usize = 1024;
pub(super) const CLASSIC_BYTES: usize = 64 * 1024 * 1024;
// The main script of YouTube alone has ten megabytes.
const CLASSIC_BODY: usize = 16 * 1024 * 1024;
const CLASSIC_SECS: u32 = 24 * 60 * 60;
/// Partition of scripts from elsewhere that the page may run but not read.
pub(super) const NO_CORS: &str = "no-cors";
/// How many invalidated addresses are remembered.
const MAX_CHANGED: usize = 64;

pub(super) struct Entry {
    key: Box<str>,
    text: Arc<str>,
    stored_secs: u32,
    stored_ms: u32,
    ttl: u32,
    classic: Option<(Box<str>, Arc<str>)>,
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
        let ttl = freshness(headers, received_bytes, now, request_ms, false)?;
        Some(Self {
            key: key.into(),
            text: text.into(),
            stored_secs: now,
            stored_ms: now_ms,
            ttl,
            classic: None,
        })
    }

    /// The transport has already checked framing and decoded the body.
    /// Keep a strict subset of script MIME types and explicit expiry only.
    /// WebView rechecks CORS and MIME on each use, including cache hits.
    pub(super) fn classic(
        key: &str,
        origin: &str,
        body: &[u8],
        headers: &str,
        wire_len: usize,
        now: u32,
        now_ms: u32,
        request_ms: u32,
    ) -> Option<Self> {
        if key.len() > MAX_KEY
            || origin.len() > MAX_KEY
            || headers.len() > 32768
            || body.is_empty()
            || body.len() > CLASSIC_BODY
            || wire_len > CLASSIC_BODY
        {
            return None;
        }
        let entry = Self::with_headers(key, origin, body, headers, wire_len, now, now_ms, request_ms)?;
        let mut mime = None;
        let mut allow_origin = None;
        for (name, value) in headers.lines().filter_map(|line| line.split_once(':')) {
            if name.eq_ignore_ascii_case("content-type") {
                if mime.replace(value.split(';').next()?.trim()).is_some() {
                    return None;
                }
            } else if name.eq_ignore_ascii_case("access-control-allow-origin")
                && allow_origin.replace(value.trim()).is_some()
            {
                return None;
            }
        }
        if !matches!(
            mime?.to_ascii_lowercase().as_str(),
            "text/javascript" | "application/javascript" | "application/x-javascript"
        ) || (!origin.is_empty() && origin != NO_CORS
            && allow_origin.is_none_or(|allowed| allowed != "*" && allowed != origin))
        {
            return None;
        }
        Some(entry)
    }

    /// What a script fetches from elsewhere without cookies, say icons. The
    /// engine checks CORS on each use. Only text is kept.
    pub(super) fn fetched(
        key: &str, origin: &str, body: &[u8], headers: &str, wire_len: usize,
        now: u32, now_ms: u32, request_ms: u32,
    ) -> Option<Self> {
        if key.len() > MAX_KEY || origin.len() > MAX_KEY || headers.len() > 32768
            || body.is_empty() || body.len() > MAX_BODY || wire_len > MAX_BODY
        {
            return None;
        }
        Self::with_headers(key, origin, body, headers, wire_len, now, now_ms, request_ms)
    }

    fn with_headers(
        key: &str, origin: &str, body: &[u8], headers: &str, wire_len: usize,
        now: u32, now_ms: u32, request_ms: u32,
    ) -> Option<Self> {
        Some(Self {
            key: key.into(),
            text: core::str::from_utf8(body).ok()?.into(),
            stored_secs: now,
            stored_ms: now_ms,
            ttl: freshness(headers, wire_len, now, request_ms, true)?,
            classic: Some((origin.into(), headers.into())),
        })
    }

    fn bytes(&self) -> usize {
        self.key.len()
            + self.text.len()
            + self
                .classic
                .as_ref()
                .map_or(0, |(origin, headers)| origin.len() + headers.len())
    }
}

pub(super) struct Cache {
    entries: Vec<Entry>,
    epoch: u64,
    /// Addresses invalidated last, with the epoch from then on.
    changed: Vec<(Box<str>, u64)>,
    /// Requests from before this epoch may have missed an invalidation.
    known_since: u64,
    bytes: usize,
    max_entries: usize,
    max_bytes: usize,
}

impl Cache {
    pub(super) const fn new(max_entries: usize, max_bytes: usize) -> Self {
        Self {
            entries: Vec::new(),
            epoch: 0,
            changed: Vec::new(),
            known_since: 0,
            bytes: 0,
            max_entries,
            max_bytes,
        }
    }

    pub(super) fn get(&mut self, key: &str, now: u32, now_ms: u32) -> Option<Arc<str>> {
        let e = self.lookup(key, now, now_ms)?;
        e.classic.is_none().then(|| e.text.clone())
    }

    pub(super) fn get_classic(
        &mut self,
        key: &str,
        origin: &str,
        now: u32,
        now_ms: u32,
    ) -> Option<(Arc<str>, Arc<str>)> {
        let e = self.lookup(key, now, now_ms)?;
        let (partition, headers) = e.classic.as_ref()?;
        (partition.as_ref() == origin).then(|| (e.text.clone(), headers.clone()))
    }

    fn lookup(&mut self, key: &str, now: u32, now_ms: u32) -> Option<&Entry> {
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
        Some(&self.entries[i])
    }

    fn remove(&mut self, i: usize) {
        self.bytes -= self.entries.remove(i).bytes();
    }

    // A POST or explicit reload must invalidate even an outstanding
    // miss. Other addresses keep theirs: pages post all the time.
    pub(super) fn epoch(&self) -> u64 {
        self.epoch
    }

    pub(super) fn put_if_current(&mut self, epoch: u64, entry: Entry) {
        if epoch >= self.known_since
            && !self.changed.iter().any(|(key, since)| *key == entry.key && *since > epoch)
        {
            self.put(entry);
        }
    }

    pub(super) fn invalidate(&mut self, key: &str) {
        self.epoch += 1;
        self.changed.retain(|(known, _)| **known != *key);
        if self.changed.len() == MAX_CHANGED {
            self.known_since = self.changed.remove(0).1;
        }
        self.changed.push((key.into(), self.epoch));
        self.remove_key(key);
    }

    fn remove_key(&mut self, key: &str) {
        if let Some(i) = self.entries.iter().position(|e| &*e.key == key) {
            self.remove(i);
        }
    }

    pub(super) fn put(&mut self, entry: Entry) {
        self.remove_key(&entry.key);
        while !self.entries.is_empty()
            && (self.entries.len() >= self.max_entries || self.bytes + entry.bytes() > self.max_bytes)
        {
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
fn freshness(headers: &str, size: usize, now: u32, request_ms: u32, classic: bool) -> Option<u32> {
    if now == 0 {
        return None;
    }
    let mut encoded = false;
    let mut chunked = false;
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
                if part.eq_ignore_ascii_case("public")
                    || part.eq_ignore_ascii_case("immutable")
                    || (classic && part.eq_ignore_ascii_case("no-transform"))
                {
                    continue;
                }
                // About shared caches, or about stale responses. Those are
                // never used here.
                let directive = part.split('=').next()?.trim();
                if classic && ["must-revalidate", "proxy-revalidate", "s-maxage",
                    "stale-while-revalidate", "stale-if-error"]
                    .iter().any(|known| directive.eq_ignore_ascii_case(known))
                {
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
                    // Classic entries are kept per origin.
                    || (classic && field.trim().eq_ignore_ascii_case("Origin"))
            }) {
                return None;
            }
        } else if classic && name.eq_ignore_ascii_case("content-encoding") {
            if encoded
                || !(value.eq_ignore_ascii_case("gzip") || value.eq_ignore_ascii_case("deflate"))
            {
                return None;
            }
            encoded = true;
        } else if classic && name.eq_ignore_ascii_case("transfer-encoding") {
            // The transport rejects a chunked body without its last chunk.
            if chunked || !value.eq_ignore_ascii_case("chunked") {
                return None;
            }
            chunked = true;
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
    let complete = match length {
        Some(length) => !chunked && length as usize == size,
        None => chunked,
    };
    if !complete || (classic && max_age.is_none() && expires.is_none()) {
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
    (ttl > 0).then_some(ttl.min(if classic { CLASSIC_SECS } else { MAX_SECS }))
}

// IMF-fixdate only. Unrecognized date formats bypass this cache.
pub(super) fn http_date(value: &str) -> Option<u32> {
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
