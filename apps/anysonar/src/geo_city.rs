//! City and region of traceroute hops. Pure logic (no I/O of its own),
//! host-tested in `tests/anysonar_city.rs`.
//!
//! Three sources, combined in `resolve`:
//! 1. Location hints in the router's host name (`Hints`, from `hints.bin`):
//!    IATA codes ("fra03"), city names ("Frankfurt1"), carrier abbreviations
//!    ("ffm", "frnkge") and Deutsche Telekom city codes ("F.DE.NET.DTAG.DE").
//!    A hint only counts if its country is the country of the address.
//! 2. DB-IP City Lite (`CityTable`, `geo_city.bin`), read with seeks.
//! 3. Plausibility: two places can be at most as far apart as light in fibre
//!    travels in the sum of both round-trip times; whatever contradicts the
//!    better sourced places is dropped.

use alloc::string::String;
use alloc::vec::Vec;
use core::net::IpAddr;

#[derive(Clone, PartialEq, Debug)]
pub struct Place {
    pub city: String,
    pub region: String,
    pub cc: [u8; 2],
    pub lat: f32,
    pub lon: f32,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Src {
    Hostname,
    Dbip,
}

#[derive(Clone, PartialEq, Debug)]
pub struct Located {
    pub place: Place,
    pub src: Src,
}

impl Place {
    /// "Frankfurt am Main, Hessen" (region left out when empty or equal).
    pub fn label(&self) -> String {
        if self.region.is_empty() || self.region == self.city {
            self.city.clone()
        } else {
            alloc::format!("{}, {}", self.city, self.region)
        }
    }
}

// ── Distance ────────────────────────────────────────────────────────────────

fn sin(x: f64) -> f64 {
    // Range-reduced Taylor series; enough for distances in km.
    let pi = core::f64::consts::PI;
    let mut x = x % (2.0 * pi);
    if x > pi {
        x -= 2.0 * pi;
    } else if x < -pi {
        x += 2.0 * pi;
    }
    let x2 = x * x;
    let mut term = x;
    let mut sum = x;
    for n in 1..12 {
        term *= -x2 / ((2 * n) as f64 * (2 * n + 1) as f64);
        sum += term;
    }
    sum
}
fn cos(x: f64) -> f64 {
    sin(x + core::f64::consts::FRAC_PI_2)
}
fn sqrt(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let mut g = if x > 1.0 { x } else { 1.0 };
    for _ in 0..40 {
        g = 0.5 * (g + x / g);
    }
    g
}
fn asin(x: f64) -> f64 {
    // asin(x) = atan(x / sqrt(1 - x²)), atan by halving the angle.
    let x = x.clamp(-1.0, 1.0);
    let mut t = x / sqrt((1.0 - x * x).max(1e-18));
    let mut k = 1.0;
    for _ in 0..4 {
        t = t / (1.0 + sqrt(1.0 + t * t));
        k *= 2.0;
    }
    let t2 = t * t;
    let mut term = t;
    let mut sum = t;
    for n in 1..10 {
        term *= -t2;
        sum += term / (2 * n + 1) as f64;
    }
    sum * k
}

/// Great-circle distance in km.
pub fn distance_km(a: (f32, f32), b: (f32, f32)) -> f32 {
    let r = core::f64::consts::PI / 180.0;
    let (la1, lo1, la2, lo2) = (a.0 as f64 * r, a.1 as f64 * r, b.0 as f64 * r, b.1 as f64 * r);
    let s1 = sin((la2 - la1) / 2.0);
    let s2 = sin((lo2 - lo1) / 2.0);
    let h = s1 * s1 + cos(la1) * cos(la2) * s2 * s2;
    (2.0 * 6371.0 * asin(sqrt(h))) as f32
}

/// Farthest two hops can be apart, given their smallest RTTs in µs: light in
/// fibre covers about 100 km per millisecond of round trip; the slack covers
/// airport vs. city centre and coarse coordinates.
pub fn max_apart_km(rtt_a_us: u32, rtt_b_us: u32) -> f32 {
    (rtt_a_us as f32 + rtt_b_us as f32) / 10.0 + 150.0
}

// ── Host name hints ─────────────────────────────────────────────────────────

const K_IATA: u8 = 0;
const K_NAME: u8 = 1;
const K_ALIAS: u8 = 2;
const K_DTAG: u8 = 3;

struct Hint {
    kind: u8,
    key: String,
    place: Place,
}

pub struct Hints {
    list: Vec<Hint>,
}

fn rd_u32(d: &[u8], p: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(p..p + 4)?.try_into().ok()?))
}

fn rd_str(d: &[u8], p: &mut usize) -> Option<String> {
    let n = *d.get(*p)? as usize;
    let s = core::str::from_utf8(d.get(*p + 1..*p + 1 + n)?).ok()?;
    *p += 1 + n;
    Some(String::from(s))
}

impl Hints {
    pub fn parse(d: Vec<u8>) -> Option<Hints> {
        if d.get(..4)? != b"HNT1" {
            return None;
        }
        let n = rd_u32(&d, 4)? as usize;
        let mut p = 8;
        let mut list = Vec::with_capacity(n);
        for _ in 0..n {
            let kind = *d.get(p)?;
            let klen = *d.get(p + 1)? as usize;
            let key = String::from(core::str::from_utf8(d.get(p + 2..p + 2 + klen)?).ok()?);
            p += 2 + klen;
            let cc = [*d.get(p)?, *d.get(p + 1)?];
            let lat = rd_u32(&d, p + 2)? as i32 as f32 / 1e4;
            let lon = rd_u32(&d, p + 6)? as i32 as f32 / 1e4;
            p += 10;
            let city = rd_str(&d, &mut p)?;
            let region = rd_str(&d, &mut p)?;
            list.push(Hint { kind, key, place: Place { city, region, cc, lat, lon } });
        }
        Some(Hints { list })
    }

    #[allow(dead_code)] // host tests
    pub fn len(&self) -> usize {
        self.list.len()
    }

    /// The one place `key` names with this kind, in country `cc` or (`None`)
    /// anywhere; `None` when unknown or ambiguous.
    fn find(&self, kind: u8, key: &str, cc: Option<[u8; 2]>) -> Option<&Place> {
        let start = self.list.partition_point(|h| h.key.as_str() < key);
        let mut found: Option<&Place> = None;
        for h in self.list[start..].iter().take_while(|h| h.key == key) {
            if h.kind != kind || cc.is_some_and(|c| h.place.cc != c) {
                continue;
            }
            match found {
                Some(p) if p.city != h.place.city || p.region != h.place.region || p.cc != h.place.cc => return None,
                _ => found = Some(&h.place),
            }
        }
        found
    }

    /// Place named in a router host name. Hints in the country of the
    /// address (`cc`) win; carrier abbreviations, city names and Telekom
    /// codes that name one place worldwide also count when the registered
    /// country differs (carriers register routers at their head office).
    /// Airport codes need the matching country, unless they are written as a
    /// site code with a number (`zrh02`, `lhr01`): backbone carriers name
    /// their sites like that while registering the addresses elsewhere.
    pub fn from_hostname(&self, name: &str, cc: Option<[u8; 2]>) -> Option<Place> {
        let name = name.trim_end_matches('.').to_ascii_lowercase();
        if name.len() > 253 || !name.contains('.') {
            return None;
        }
        let labels: Vec<&str> = name.split('.').collect();
        if name.ends_with(".de.net.dtag.de") && labels.len() >= 6 {
            let code: String = labels[labels.len() - 5].chars().filter(|c| c.is_ascii_alphabetic()).collect();
            if let Some(p) = self.find(K_DTAG, &alloc::format!("dtag{}", code), None) {
                return Some(p.clone());
            }
        }
        // Tokens of all labels but the registered domain, digits trimmed.
        let mut tokens: Vec<String> = Vec::new();
        let mut sites: Vec<String> = Vec::new();
        for label in &labels[..labels.len().saturating_sub(2)] {
            for part in label.split(|c: char| c == '-' || c == '_') {
                let t = part.trim_matches(|c: char| c.is_ascii_digit());
                if t.len() >= 3 && t.len() <= 24 && t.bytes().all(|b| b.is_ascii_lowercase()) && !tokens.iter().any(|x| x == t) {
                    tokens.push(String::from(t));
                }
                // Site code: three letters directly followed by a number.
                let digits = part.get(t.len()..).unwrap_or("");
                if t.len() == 3 && part.starts_with(t) && !digits.is_empty() && digits.len() <= 3
                    && digits.bytes().all(|b| b.is_ascii_digit()) && !STOP.contains(&t) && !sites.iter().any(|x| x == t)
                {
                    sites.push(String::from(t));
                }
            }
        }
        // Airport codes only ever in the address' own country.
        let mut passes: Vec<(u8, Option<[u8; 2]>)> = Vec::new();
        if cc.is_some() {
            passes.extend([(K_ALIAS, cc), (K_NAME, cc), (K_IATA, cc)]);
        }
        passes.extend([(K_ALIAS, None), (K_NAME, None)]);
        for (kind, country) in passes {
            for t in &tokens {
                if kind == K_IATA && (t.len() != 3 || STOP.contains(&t.as_str())) {
                    continue;
                }
                if kind == K_NAME && country.is_none() && t.len() < 6 {
                    continue;
                }
                if let Some(p) = self.find(kind, t, country) {
                    return Some(p.clone());
                }
            }
            if kind == K_ALIAS && country.is_none() {
                for t in &sites {
                    if let Some(p) = self.find(K_IATA, t, None) {
                        return Some(p.clone());
                    }
                }
            }
        }
        None
    }
}

/// Three-letter words of router names that are also airport codes.
const STOP: [&str; 54] = [
    "net", "gin", "ccr", "ear", "rtr", "isp", "dsl", "cpe", "int", "ext", "agg", "acc", "cdn", "srv", "nat", "cgn", "irb",
    "lag", "asr", "pos", "bdr", "edg", "cor", "dyn", "gig", "ten", "eth", "tge", "xge", "hun", "bun", "bbr", "mpr", "agr",
    "cpr", "pcr", "ipr", "lsr", "ptp", "vpn", "srx", "ptx", "qfx", "crs", "ncs", "nxs", "atm", "ser", "ixp", "pni", "bgp",
    "esr", "cer", "per",
];

// ── DB-IP City Lite ─────────────────────────────────────────────────────────

/// Random access to the table file (a file on anyOS, a byte vector in tests).
pub trait ReadAt {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> bool;
}

impl ReadAt for Vec<u8> {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> bool {
        match self.get(off as usize..off as usize + buf.len()) {
            Some(s) => {
                buf.copy_from_slice(s);
                true
            }
            None => false,
        }
    }
}

pub struct CityTable<R: ReadAt> {
    src: R,
    pub date: String,
    nplace: u32,
    pub n4: u32,
    pub n6: u32,
    off: [u32; 9],
    idx4: Vec<u32>,
    idx6: Vec<u32>,
}

const O_REG: usize = 0;
const O_PLACE: usize = 1;
const O_LO4: usize = 3;
const O_PL4: usize = 4;
const O_K6: usize = 6;
const O_PL6: usize = 7;
const O_STR: usize = 8;
const NONE: u32 = u32::MAX;

impl<R: ReadAt> CityTable<R> {
    pub fn open(mut src: R) -> Option<Self> {
        let mut h = [0u8; 68];
        if !src.read_at(0, &mut h) || &h[..4] != b"CIT1" {
            return None;
        }
        let date = String::from(core::str::from_utf8(&h[4..14]).ok()?);
        let u = |i: usize| u32::from_le_bytes([h[16 + i * 4], h[17 + i * 4], h[18 + i * 4], h[19 + i * 4]]);
        let (nplace, n4, n6) = (u(1), u(2), u(3));
        let mut off = [0u32; 9];
        for (i, o) in off.iter_mut().enumerate() {
            *o = u(4 + i);
        }
        let mut idx = |o: u32| -> Option<Vec<u32>> {
            let mut b = alloc::vec![0u8; 65537 * 4];
            if !src.read_at(o as u64, &mut b) {
                return None;
            }
            Some(b.chunks_exact(4).map(|c| u32::from_le_bytes([c[0], c[1], c[2], c[3]])).collect())
        };
        let idx4 = idx(off[2])?;
        let idx6 = idx(off[5])?;
        Some(CityTable { src, date, nplace, n4, n6, off, idx4, idx6 })
    }

    fn u32_at(&mut self, off: u64) -> Option<u32> {
        let mut b = [0u8; 4];
        if self.src.read_at(off, &mut b) { Some(u32::from_le_bytes(b)) } else { None }
    }

    fn string(&mut self, rel: u32) -> Option<String> {
        let base = self.off[O_STR] as u64 + rel as u64;
        let mut n = [0u8; 1];
        if !self.src.read_at(base, &mut n) {
            return None;
        }
        let mut s = alloc::vec![0u8; n[0] as usize];
        if !self.src.read_at(base + 1, &mut s) {
            return None;
        }
        String::from_utf8(s).ok()
    }

    fn place(&mut self, i: u32) -> Option<Place> {
        if i == NONE || i >= self.nplace {
            return None;
        }
        let mut b = [0u8; 16];
        if !self.src.read_at(self.off[O_PLACE] as u64 + i as u64 * 16, &mut b) {
            return None;
        }
        let w = |k: usize| u32::from_le_bytes([b[k], b[k + 1], b[k + 2], b[k + 3]]);
        let (reg, name, lat, lon) = (w(0), w(4), w(8) as i32, w(12) as i32);
        let mut r = [0u8; 8];
        if !self.src.read_at(self.off[O_REG] as u64 + reg as u64 * 8, &mut r) {
            return None;
        }
        let region = self.string(u32::from_le_bytes([r[4], r[5], r[6], r[7]]))?;
        let city = self.string(name)?;
        Some(Place { city, region, cc: [r[0], r[1]], lat: lat as f32 / 1e4, lon: lon as f32 / 1e4 })
    }

    /// Index of the last range start <= key within `[lo, hi)`, reading
    /// `width`-byte keys at `base` (u16 low halves or u64 starts).
    fn search(&mut self, base: u32, width: u64, lo: u32, hi: u32, key: u64) -> Option<Option<u32>> {
        let n = (hi - lo) as usize;
        let mut buf = alloc::vec![0u8; n * width as usize];
        if n > 0 && !self.src.read_at(base as u64 + lo as u64 * width, &mut buf) {
            return None;
        }
        let at = |i: usize| -> u64 {
            let c = &buf[i * width as usize..(i + 1) * width as usize];
            if width == 2 { u16::from_le_bytes([c[0], c[1]]) as u64 } else { u64::from_le_bytes(c.try_into().unwrap()) }
        };
        let (mut a, mut b) = (0usize, n);
        while a < b {
            let m = (a + b) / 2;
            if at(m) <= key { a = m + 1 } else { b = m }
        }
        Some(if a == 0 { None } else { Some(lo + a as u32 - 1) })
    }

    pub fn lookup(&mut self, ip: IpAddr) -> Option<Place> {
        let (bucket, low, v4) = match ip {
            IpAddr::V4(v) => {
                let x = u32::from(v);
                ((x >> 16) as usize, (x & 0xFFFF) as u64, true)
            }
            IpAddr::V6(v) => {
                let x = (u128::from(v) >> 64) as u64;
                ((x >> 48) as usize, x, false)
            }
        };
        let idx = if v4 { &self.idx4 } else { &self.idx6 };
        let (lo, hi) = (idx[bucket], idx[bucket + 1]);
        let (base, width, pl) = if v4 { (self.off[O_LO4], 2, self.off[O_PL4]) } else { (self.off[O_K6], 8, self.off[O_PL6]) };
        // A bucket can hold up to 65536 IPv4 ranges; bounded by construction.
        let hit = match self.search(base, width, lo, hi, low)? {
            Some(i) => i,
            None if lo > 0 => lo - 1,
            None => return None,
        };
        let p = self.u32_at(pl as u64 + hit as u64 * 4)?;
        self.place(p)
    }
}

// ── Combining the sources ───────────────────────────────────────────────────

/// One hop's candidates and its smallest RTT (µs; `None` = no answer).
pub struct Candidates {
    pub hostname: Option<Place>,
    pub dbip: Option<Place>,
    pub rtt: Option<u32>,
}

/// Pick at most one place per hop. Host name hints are trusted more than
/// DB-IP; earlier hops before later ones. A place is kept only if it is
/// physically reachable from every place kept so far (`max_apart_km`).
#[allow(dead_code)] // host tests
pub fn resolve(hops: &[Candidates]) -> Vec<Option<Located>> {
    resolve_from(None, hops)
}

/// `resolve` with the place of this machine (`origin`, RTT 0) as a further
/// bound: a hop answering after `rtt` cannot be farther away than that.
pub fn resolve_from(origin: Option<&Place>, hops: &[Candidates]) -> Vec<Option<Located>> {
    let mut order: Vec<(u8, usize)> = Vec::new();
    for (i, h) in hops.iter().enumerate() {
        if h.hostname.is_some() {
            order.push((0, i));
        }
        if h.dbip.is_some() {
            order.push((1, i));
        }
    }
    order.sort();
    let mut out: Vec<Option<Located>> = alloc::vec![None; hops.len()];
    for (rank, i) in order {
        if out[i].is_some() {
            continue;
        }
        let (place, src) = if rank == 0 { (hops[i].hostname.clone(), Src::Hostname) } else { (hops[i].dbip.clone(), Src::Dbip) };
        let Some(place) = place else { continue };
        let ok = out.iter().enumerate().all(|(j, o)| match (o, hops[i].rtt, hops[j].rtt) {
            (Some(other), Some(a), Some(b)) => distance_km((place.lat, place.lon), (other.place.lat, other.place.lon)) <= max_apart_km(a, b),
            _ => true,
        }) && match (origin, hops[i].rtt) {
            (Some(o), Some(a)) => distance_km((place.lat, place.lon), (o.lat, o.lon)) <= max_apart_km(a, 0),
            _ => true,
        };
        if ok {
            out[i] = Some(Located { place, src });
        }
    }
    out
}
