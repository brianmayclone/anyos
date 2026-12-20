//! Pure readers for the bundled geo tables and the country route built on
//! top of them. No I/O, so it is tested on the host
//! (`tests/anysonar_geo.rs`).
//!
//! * `resources/geo_rir.bin`, `resources/geo_dbip.bin` — IP ranges to
//!   country code (`tools/gen_geo.py`).
//! * `resources/world.bin` — countries with German name, label point and
//!   flag, a 0.5° land raster and coastlines (`tools/gen_world.py`).
use alloc::{string::String, vec::Vec};
use core::net::IpAddr;

fn le16(d: &[u8], p: usize) -> usize {
    u16::from_le_bytes([d[p], d[p + 1]]) as usize
}
fn le32(d: &[u8], p: usize) -> u32 {
    u32::from_le_bytes([d[p], d[p + 1], d[p + 2], d[p + 3]])
}
fn le64(d: &[u8], p: usize) -> u64 {
    let mut b = [0u8; 8];
    b.copy_from_slice(&d[p..p + 8]);
    u64::from_le_bytes(b)
}

// ── Address classes ─────────────────────────────────────────────────────────

/// Globally routed unicast address: only these have a country. Private,
/// shared (CGN), loopback, link-local, documentation, benchmark,
/// multicast and reserved space never do.
pub fn is_public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => {
            let o = v.octets();
            !(o[0] == 0
                || o[0] == 10
                || o[0] == 127
                || o[0] >= 224
                || (o[0] == 100 && (o[1] & 0xC0) == 64)
                || (o[0] == 169 && o[1] == 254)
                || (o[0] == 172 && (o[1] & 0xF0) == 16)
                || (o[0] == 192 && o[1] == 168)
                || (o[0] == 192 && o[1] == 0 && (o[2] == 0 || o[2] == 2))
                || (o[0] == 198 && (o[1] & 0xFE) == 18)
                || (o[0] == 198 && o[1] == 51 && o[2] == 100)
                || (o[0] == 203 && o[1] == 0 && o[2] == 113))
        }
        IpAddr::V6(v) => {
            let s = v.segments();
            // Global unicast 2000::/3 minus documentation 2001:db8::/32.
            (s[0] & 0xE000) == 0x2000 && !(s[0] == 0x2001 && s[1] == 0x0db8)
        }
    }
}

// ── IP → country table ──────────────────────────────────────────────────────

pub struct IpTable {
    data: Vec<u8>,
    ncc: usize,
    n4: usize,
    n6: usize,
    cc: usize,
    v4s: usize,
    v4i: usize,
    v6s: usize,
    v6i: usize,
    /// Build date of the table (YYYY-MM-DD).
    pub date: String,
}

impl IpTable {
    pub fn parse(data: Vec<u8>) -> Option<IpTable> {
        if data.len() < 26 || &data[0..4] != b"GEO1" {
            return None;
        }
        let date = String::from(core::str::from_utf8(&data[4..14]).ok()?);
        let ncc = le16(&data, 14);
        let n4 = le32(&data, 18) as usize;
        let n6 = le32(&data, 22) as usize;
        let cc = 26;
        let v4s = cc + ncc * 2;
        let v4i = v4s + n4 * 4;
        let v6s = v4i + n4;
        let v6i = v6s + n6 * 8;
        if data.len() < v6i + n6 {
            return None;
        }
        Some(IpTable { data, ncc, n4, n6, cc, v4s, v4i, v6s, v6i, date })
    }

    /// Number of address ranges (IPv4 + IPv6).
    pub fn ranges(&self) -> usize {
        self.n4 + self.n6
    }

    fn code(&self, idx: u8) -> Option<[u8; 2]> {
        let i = idx as usize;
        if i == 0 || i > self.ncc {
            return None;
        }
        let p = self.cc + (i - 1) * 2;
        Some([self.data[p], self.data[p + 1]])
    }

    /// Country code of a public address; `None` for private/special space
    /// and addresses the table has no country for.
    pub fn lookup(&self, ip: IpAddr) -> Option<[u8; 2]> {
        if !is_public(ip) {
            return None;
        }
        let d = &self.data;
        let (n, at) = match ip {
            IpAddr::V4(v) => {
                let key = u32::from(v);
                (self.n4, last_le(self.n4, |i| le32(d, self.v4s + i * 4) <= key).map(|i| d[self.v4i + i]))
            }
            IpAddr::V6(v) => {
                let key = (u128::from(v) >> 64) as u64;
                (self.n6, last_le(self.n6, |i| le64(d, self.v6s + i * 8) <= key).map(|i| d[self.v6i + i]))
            }
        };
        if n == 0 {
            return None;
        }
        self.code(at?)
    }
}

/// Index of the last element for which the monotone predicate holds.
fn last_le(n: usize, le: impl Fn(usize) -> bool) -> Option<usize> {
    let (mut lo, mut hi) = (0usize, n);
    while lo < hi {
        let mid = (lo + hi) / 2;
        if le(mid) {
            lo = mid + 1;
        } else {
            hi = mid;
        }
    }
    lo.checked_sub(1)
}

// ── World ───────────────────────────────────────────────────────────────────

pub struct Country {
    pub code: [u8; 2],
    /// German name.
    pub name: String,
    /// Label point in degrees; `None` for codes without a territory (EU, AP).
    pub pos: Option<(f32, f32)>,
    flag: Option<usize>,
}

impl Country {
    pub fn code_str(&self) -> &str {
        core::str::from_utf8(&self.code).unwrap_or("??")
    }
}

pub struct World {
    data: Vec<u8>,
    pub countries: Vec<Country>,
    pub grid_w: usize,
    pub grid_h: usize,
    /// Row-major country index + 1 per cell (0 = water), row 0 at 90°N.
    pub grid: Vec<u8>,
    pub flag_w: usize,
    pub flag_h: usize,
    /// Coastlines as (lon, lat) in degrees; `line_starts` splits them.
    pub coast: Vec<(f32, f32)>,
    pub line_starts: Vec<usize>,
}

impl World {
    pub fn parse(data: Vec<u8>) -> Option<World> {
        if data.len() < 16 || &data[0..4] != b"WLD1" {
            return None;
        }
        let d = &data;
        let n = le16(d, 4);
        let (gw, gh, fw, fh, nl) = (le16(d, 6), le16(d, 8), le16(d, 10), le16(d, 12), le16(d, 14));
        let mut p = 16;
        let mut countries = Vec::with_capacity(n);
        for _ in 0..n {
            let head = d.get(p..p + 8)?;
            let lon = i16::from_le_bytes([head[2], head[3]]);
            let lat = i16::from_le_bytes([head[4], head[5]]);
            let has_flag = head[6] != 0;
            let ln = head[7] as usize;
            let name = String::from(core::str::from_utf8(d.get(p + 8..p + 8 + ln)?).ok()?);
            p += 8 + ln;
            let flag = if has_flag {
                p += fw * fh * 3;
                Some(p - fw * fh * 3)
            } else {
                None
            };
            let pos = if lon == 0x7FFF { None } else { Some((lon as f32 / 100.0, lat as f32 / 100.0)) };
            countries.push(Country { code: [head[0], head[1]], name, pos, flag });
        }
        if p > d.len() {
            return None;
        }
        let mut grid = Vec::with_capacity(gw * gh);
        for _ in 0..gh {
            let runs = le16(d.get(p..p + 2)?, 0);
            p += 2;
            let row_start = grid.len();
            for _ in 0..runs {
                let r = d.get(p..p + 3)?;
                let len = u16::from_le_bytes([r[0], r[1]]) as usize;
                grid.extend(core::iter::repeat(r[2]).take(len));
                p += 3;
            }
            if grid.len() - row_start != gw {
                return None;
            }
        }
        let mut coast = Vec::new();
        let mut line_starts = Vec::with_capacity(nl + 1);
        for _ in 0..nl {
            let np = le16(d.get(p..p + 2)?, 0);
            p += 2;
            line_starts.push(coast.len());
            let pts = d.get(p..p + np * 4)?;
            for c in pts.chunks_exact(4) {
                let lon = i16::from_le_bytes([c[0], c[1]]) as f32 / 100.0;
                let lat = i16::from_le_bytes([c[2], c[3]]) as f32 / 100.0;
                coast.push((lon, lat));
            }
            p += np * 4;
        }
        line_starts.push(coast.len());
        Some(World { data, countries, grid_w: gw, grid_h: gh, grid, flag_w: fw, flag_h: fh, coast, line_starts })
    }

    /// Index of a country code (the list is sorted by code).
    pub fn index(&self, code: [u8; 2]) -> Option<usize> {
        self.countries.binary_search_by(|c| c.code.cmp(&code)).ok()
    }

    /// RGB pixels (flag_w × flag_h × 3) of a country's flag.
    pub fn flag(&self, i: usize) -> Option<&[u8]> {
        let off = self.countries.get(i)?.flag?;
        self.data.get(off..off + self.flag_w * self.flag_h * 3)
    }

    /// Country index + 1 of the cell holding (lon, lat); 0 = water.
    pub fn cell(&self, lon: f32, lat: f32) -> u8 {
        let x = ((lon + 180.0) / 360.0 * self.grid_w as f32) as isize;
        let y = ((90.0 - lat) / 180.0 * self.grid_h as f32) as isize;
        let x = x.rem_euclid(self.grid_w as isize) as usize;
        let y = y.clamp(0, self.grid_h as isize - 1) as usize;
        self.grid[y * self.grid_w + x]
    }
}

// ── IP → autonomous system ──────────────────────────────────────────────────

fn le24(d: &[u8], p: usize) -> u32 {
    u32::from_le_bytes([d[p], d[p + 1], d[p + 2], 0])
}
fn le48(d: &[u8], p: usize) -> u64 {
    let mut b = [0u8; 8];
    b[..6].copy_from_slice(&d[p..p + 6]);
    u64::from_le_bytes(b)
}

/// Network operator of an address.
#[derive(Clone, Debug, PartialEq)]
pub struct AsInfo {
    pub asn: u32,
    /// Short organisation name, e.g. "Deutsche Telekom".
    pub name: String,
}

/// `resources/asn.bin` (`tools/gen_asn.py`, data from iptoasn.com, PDDL).
pub struct AsnTable {
    data: Vec<u8>,
    nas: usize,
    n4: usize,
    n6: usize,
    sys: usize,
    v4s: usize,
    v4i: usize,
    v6s: usize,
    v6i: usize,
    names: usize,
    pub date: String,
}

impl AsnTable {
    pub fn parse(data: Vec<u8>) -> Option<AsnTable> {
        if data.len() < 26 || &data[0..4] != b"ASN1" {
            return None;
        }
        let date = String::from(core::str::from_utf8(&data[4..14]).ok()?);
        let nas = le32(&data, 14) as usize;
        let n4 = le32(&data, 18) as usize;
        let n6 = le32(&data, 22) as usize;
        let sys = 26;
        let v4s = sys + nas * 8;
        let v4i = v4s + n4 * 3;
        let v6s = v4i + n4 * 3;
        let v6i = v6s + n6 * 6;
        let names = v6i + n6 * 3;
        if data.len() < names {
            return None;
        }
        Some(AsnTable { data, nas, n4, n6, sys, v4s, v4i, v6s, v6i, names, date })
    }

    /// Number of address ranges (IPv4 + IPv6).
    /// Number of autonomous systems (network operators) in the table.
    pub fn systems(&self) -> usize {
        self.nas
    }

    #[allow(dead_code)] // used by the host tests
    pub fn ranges(&self) -> usize {
        self.n4 + self.n6
    }

    /// Operator of a public address; `None` for private space, unrouted
    /// ranges (e.g. exchange LANs) and unknown addresses.
    pub fn lookup(&self, ip: IpAddr) -> Option<AsInfo> {
        if !is_public(ip) {
            return None;
        }
        let d = &self.data;
        let idx = match ip {
            IpAddr::V4(v) => {
                let key = u32::from(v) >> 8;
                le24(d, self.v4i + last_le(self.n4, |i| le24(d, self.v4s + i * 3) <= key)? * 3)
            }
            IpAddr::V6(v) => {
                let key = (u128::from(v) >> 80) as u64;
                le24(d, self.v6i + last_le(self.n6, |i| le48(d, self.v6s + i * 6) <= key)? * 3)
            }
        } as usize;
        if idx >= self.nas {
            return None;
        }
        let asn = le32(d, self.sys + idx * 8);
        let off = self.names + le32(d, self.sys + idx * 8 + 4) as usize;
        let len = *d.get(off)? as usize;
        let name = core::str::from_utf8(d.get(off + 1..off + 1 + len)?).ok()?;
        Some(AsInfo { asn, name: String::from(name) })
    }
}

// ── Route ───────────────────────────────────────────────────────────────────

/// One traceroute hop reduced to what the map needs.
#[derive(Clone, Copy)]
pub struct RouteHop {
    pub ttl: u8,
    /// World country index (`None`: silent, private or unknown).
    pub country: Option<usize>,
    pub rtt: u32,
    /// City of the hop, if located (`id` from `geo::place_id`).
    pub place: Option<StopPlace>,
}

/// A located city on the route.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct StopPlace {
    pub id: u32,
    pub lon: f32,
    pub lat: f32,
}

/// A country the route passes, with the hops it spent there.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stop {
    pub country: usize,
    pub first_ttl: u8,
    pub last_ttl: u8,
    pub hops: u8,
    /// RTT of the last hop with an answer in this country (`u32::MAX`: none).
    pub rtt: u32,
    /// The user's own location (from the public address), not a hop.
    pub origin: bool,
    /// City of the stop, when its hops were located.
    pub place: Option<StopPlace>,
}

/// Collapse hops into the sequence of countries the route crosses.
/// Consecutive hops in one country form one stop unless they were located
/// in different cities; hops without a country are left out. `origin` (the own public address' country) starts the
/// route; without it the route starts at the first located hop.
pub fn route_stops(origin: Option<usize>, hops: &[RouteHop]) -> Vec<Stop> {
    let mut out: Vec<Stop> = Vec::new();
    if let Some(c) = origin {
        out.push(Stop { country: c, first_ttl: 0, last_ttl: 0, hops: 0, rtt: u32::MAX, origin: true, place: None });
    }
    for h in hops {
        let Some(c) = h.country else { continue };
        let same_city = |s: &Stop| match (s.place, h.place) {
            (Some(a), Some(b)) => a.id == b.id,
            _ => true,
        };
        match out.last_mut() {
            Some(s) if s.country == c && same_city(s) => {
                if s.hops == 0 {
                    s.first_ttl = h.ttl;
                }
                if s.place.is_none() {
                    s.place = h.place;
                }
                s.last_ttl = h.ttl;
                s.hops = s.hops.saturating_add(1);
                if h.rtt != u32::MAX {
                    s.rtt = h.rtt;
                }
            }
            _ => out.push(Stop { country: c, first_ttl: h.ttl, last_ttl: h.ttl, hops: 1, rtt: h.rtt, origin: false, place: h.place }),
        }
    }
    out
}
