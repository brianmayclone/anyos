//! Country lookup for addresses (traceroute hops, connections, DNS answers,
//! ping and scan targets, the public IP): loads the bundled tables in the
//! background and answers "which country is this address registered in".
//!
//! Two sources: the RIR delegation statistics (default, public) and DB-IP
//! Lite (CC BY 4.0), which is only used after the user agreed in the
//! traceroute settings. Nothing leaves the machine; all lookups are local.
//!
//! The network operator (autonomous system) of an address comes from
//! iptoasn.com (PDDL). Only sources usable without an account are used.
//!
//! City and region of traceroute hops (`locate_route`): hints in router host
//! names (OurAirports, public domain, plus carrier codes; always on) and,
//! after consent and opt-in, DB-IP City Lite (CC BY 4.0), checked against
//! the measured round-trip times (`geo_city`).

use crate::geo_city::{self, CityTable, Hints, Located, Place, ReadAt};
use crate::geo_db::{AsInfo, AsnTable, IpTable, World};
use crate::{gfx, util};
use anyos_std::{format, String, Vec};
use core::net::IpAddr;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

pub const SRC_RIR: u8 = 0;
pub const SRC_DBIP: u8 = 1;

/// Selected source; DB-IP only counts when `DBIP_OK` is set as well.
pub static SOURCE: AtomicU8 = AtomicU8::new(SRC_RIR);
/// The user agreed to the DB-IP terms.
pub static DBIP_OK: AtomicBool = AtomicBool::new(false);
/// City and region from DB-IP City Lite (also needs `DBIP_OK`).
pub static CITY_ON: AtomicBool = AtomicBool::new(false);

pub static WORLD: util::Lock<Option<World>> = util::Lock::new(None);
static RIR: util::Lock<Option<IpTable>> = util::Lock::new(None);
static DBIP: util::Lock<Option<IpTable>> = util::Lock::new(None);
static ASN: util::Lock<Option<AsnTable>> = util::Lock::new(None);
static HINTS: util::Lock<Option<Hints>> = util::Lock::new(None);
static CITY: util::Lock<Option<CityTable<FileAt>>> = util::Lock::new(None);
/// Recent DB-IP city lookups (each costs a few file reads).
static CITY_CACHE: util::Lock<Vec<(IpAddr, Option<Place>)>> = util::Lock::new(Vec::new());
/// Place labels handed out as map ids (`place_id`).
static PLACE_IDS: util::Lock<Vec<String>> = util::Lock::new(Vec::new());
/// Loader state per table: 0 = not started, 1 = loading, 2 = done (ok or failed).
static STATE: [AtomicU8; 6] = [AtomicU8::new(0), AtomicU8::new(0), AtomicU8::new(0), AtomicU8::new(0), AtomicU8::new(0), AtomicU8::new(0)];
const T_WORLD: usize = 0;
const T_RIR: usize = 1;
const T_DBIP: usize = 2;
/// Loaded last: countries must not wait for the larger operator table.
const T_ASN: usize = 3;
const T_HINTS: usize = 4;
/// Opened (not loaded): lookups read the file.
const T_CITY: usize = 5;

/// The city table file, read at offsets.
pub struct FileAt {
    fd: u32,
}

impl ReadAt for FileAt {
    fn read_at(&mut self, off: u64, buf: &mut [u8]) -> bool {
        if anyos_std::fs::lseek64(self.fd, off as i64, 0) != Some(off) {
            return false;
        }
        let mut done = 0;
        while done < buf.len() {
            let n = anyos_std::fs::read(self.fd, &mut buf[done..]);
            if n == 0 || n == u32::MAX {
                return false;
            }
            done += n as usize;
        }
        true
    }
}

fn resource_path(name: &str) -> String {
    anyos_std::bundle::resource_path(&format!("resources/{}", name)).unwrap_or_else(|| format!("/Applications/anysonar.app/resources/{}", name))
}

fn resource(name: &str) -> Vec<u8> {
    anyos_std::fs::read_to_vec(&resource_path(name)).unwrap_or_default()
}

/// A completed load with an empty WORLD means the resource was missing or invalid.
pub fn world_load_finished() -> bool {
    STATE[T_WORLD].load(Ordering::Acquire) == 2
}

// Cache presence once, without reading any optional dataset before consent.
static OPTIONAL: AtomicU8 = AtomicU8::new(0);

pub fn detect_optional_tables() {
    let mut mask = 0;
    for (index, name) in [(T_DBIP, "geo_dbip.bin"), (T_CITY, "geo_city.bin"),
                          (T_HINTS, "hints.bin"), (T_ASN, "asn.bin")] {
        let mut stat = [0; 7];
        if anyos_std::fs::stat(&resource_path(name), &mut stat) == 0 && stat[1] > 0 {
            mask |= 1 << index;
        }
    }
    OPTIONAL.store(mask, Ordering::Release);
}

fn installed(index: usize) -> bool {
    OPTIONAL.load(Ordering::Acquire) & (1 << index) != 0
}

pub fn dbip_installed() -> bool { installed(T_DBIP) }
pub fn city_installed() -> bool { installed(T_CITY) }
pub fn hints_installed() -> bool { installed(T_HINTS) }
pub fn asn_installed() -> bool { installed(T_ASN) }

/// DB-IP is in use (selected and agreed to).
pub fn dbip_active() -> bool {
    dbip_installed() && SOURCE.load(Ordering::Acquire) == SRC_DBIP && DBIP_OK.load(Ordering::Acquire)
}

/// DB-IP City Lite is switched on (and agreed to).
pub fn city_active() -> bool {
    city_installed() && CITY_ON.load(Ordering::Acquire) && DBIP_OK.load(Ordering::Acquire)
}

fn wanted() -> [bool; 6] {
    [true, true, dbip_active(), asn_installed(), hints_installed(), city_active()]
}

/// Start loading whatever is needed and not loaded yet (call every frame
/// of any page that shows countries; cheap when everything is there).
pub fn ensure(pool: &mut util::Pool) {
    let need = wanted();
    let missing = (0..6).any(|i| need[i] && STATE[i].load(Ordering::Acquire) == 0);
    if missing && !pool.busy() {
        // A failed spawn is retried on the next frame.
        let _ = pool.spawn(load_thread, "geo-load");
    }
}

fn load_thread() {
    let need = wanted();
    for i in [T_WORLD, T_RIR, T_DBIP, T_HINTS, T_ASN, T_CITY] {
        if !need[i] || STATE[i].compare_exchange(0, 1, Ordering::AcqRel, Ordering::Acquire).is_err() {
            continue;
        }
        match i {
            T_WORLD => {
                let w = World::parse(resource("world.bin"));
                *WORLD.lock() = w;
            }
            T_RIR => {
                let t = IpTable::parse(resource("geo_rir.bin"));
                *RIR.lock() = t;
            }
            T_DBIP => {
                let t = IpTable::parse(resource("geo_dbip.bin"));
                *DBIP.lock() = t;
            }
            T_HINTS => {
                let t = Hints::parse(resource("hints.bin"));
                *HINTS.lock() = t;
            }
            T_CITY => {
                let fd = anyos_std::fs::open(&resource_path("geo_city.bin"), 0);
                if fd != u32::MAX {
                    match CityTable::open(FileAt { fd }) {
                        Some(t) => *CITY.lock() = Some(t),
                        None => {
                            anyos_std::fs::close(fd);
                        }
                    }
                }
            }
            _ => {
                let t = AsnTable::parse(resource("asn.bin"));
                *ASN.lock() = t;
            }
        }
        STATE[i].store(2, Ordering::Release);
    }
}

/// Tables needed for the current country source are not loaded yet.
pub fn loading() -> bool {
    let need = wanted();
    (0..3).any(|i| need[i] && STATE[i].load(Ordering::Acquire) != 2)
}

/// (date, IPv4 ranges, IPv6 ranges) of the opened city table.
pub fn city_info() -> Option<(String, u32, u32)> {
    CITY.lock().as_ref().map(|t| (t.date.clone(), t.n4, t.n6))
}

/// City and region of a public address from DB-IP City Lite (cached).
pub fn city(ip: IpAddr) -> Option<Place> {
    if !city_active() || !crate::geo_db::is_public(ip) {
        return None;
    }
    if let Some((_, p)) = CITY_CACHE.lock().iter().find(|(a, _)| *a == ip) {
        return p.clone();
    }
    let p = CITY.lock().as_mut()?.lookup(ip);
    let mut c = CITY_CACHE.lock();
    if c.len() >= 512 {
        c.clear();
    }
    c.push((ip, p.clone()));
    p
}

/// One hop as `locate_route` needs it.
pub struct HopIn<'a> {
    pub ip: Option<IpAddr>,
    pub name: &'a str,
    /// Smallest RTT in µs.
    pub rtt: Option<u32>,
}

/// City and region of every hop, checked against the RTTs. Host name hints
/// may name another country than the registered one (head-office
/// registrations); DB-IP places must agree with the shown country.
pub fn locate_route(hops: &[HopIn]) -> Vec<Option<Located>> {
    // Own place (DB-IP of the public address), unless a VPN or proxy is
    // suspected: then the public address is somewhere else.
    let origin = crate::wan::public_ip()
        .filter(|_| !crate::wan::verdict().suspicious())
        .and_then(city);
    let cands: Vec<geo_city::Candidates> = {
        let hints = HINTS.lock();
        hops.iter()
            .map(|h| {
                let public = h.ip.filter(|ip| crate::geo_db::is_public(*ip));
                let cc = public.and_then(code).and_then(|c| <[u8; 2]>::try_from(c.as_bytes()).ok());
                let hostname = match (public, hints.as_ref()) {
                    (Some(_), Some(t)) if !h.name.is_empty() => t.from_hostname(h.name, cc),
                    _ => None,
                };
                (public, cc, hostname, h.rtt)
            })
            .collect::<Vec<_>>()
            .into_iter()
            .map(|(public, cc, hostname, rtt)| {
                let dbip = public.and_then(city).filter(|p| cc.map_or(true, |c| c == p.cc));
                geo_city::Candidates { hostname, dbip, rtt }
            })
            .collect()
    };
    geo_city::resolve_from(origin.as_ref(), &cands)
}

/// Stable small id of a place label for the map (0 = none).
pub fn place_id(p: &Place) -> u32 {
    let label = p.label();
    let mut ids = PLACE_IDS.lock();
    if let Some(i) = ids.iter().position(|l| *l == label) {
        return i as u32 + 1;
    }
    if ids.len() >= 4096 {
        ids.clear();
    }
    ids.push(label);
    ids.len() as u32
}

/// Label of a `place_id`.
pub fn place_name(id: u32) -> Option<String> {
    PLACE_IDS.lock().get((id as usize).checked_sub(1)?).cloned()
}

/// The operator table is not loaded yet.
pub fn asn_loading() -> bool {
    asn_installed() && STATE[T_ASN].load(Ordering::Acquire) != 2
}

/// Network operator (autonomous system) of a public address, if known.
pub fn asn(ip: IpAddr) -> Option<AsInfo> {
    ASN.lock().as_ref()?.lookup(ip)
}

/// (date, number of network operators) of the operator table, if loaded.
pub fn asn_info() -> Option<(String, usize)> {
    ASN.lock().as_ref().map(|t| (t.date.clone(), t.systems()))
}

/// World country index of an address (registered country), if known.
pub fn country(ip: IpAddr) -> Option<usize> {
    let code = {
        let t = if dbip_active() { DBIP.lock() } else { RIR.lock() };
        t.as_ref()?.lookup(ip)?
    };
    WORLD.lock().as_ref()?.index(code)
}

/// Country code of an address, e.g. for text reports.
pub fn code(ip: IpAddr) -> Option<String> {
    let i = country(ip)?;
    let w = WORLD.lock();
    Some(String::from(w.as_ref()?.countries.get(i)?.code_str()))
}

/// German country name.
pub fn name(i: usize) -> String {
    WORLD.lock().as_ref().and_then(|w| w.countries.get(i).map(|c| c.name.clone())).unwrap_or_default()
}

/// (date, number of ranges) of a source table, if loaded.
pub fn info(src: u8) -> Option<(String, usize)> {
    let t = if src == SRC_DBIP { DBIP.lock() } else { RIR.lock() };
    t.as_ref().map(|t| (t.date.clone(), t.ranges()))
}

/// Source line for the map footer (carries the CC BY attribution DB-IP requires).
pub fn attribution_short() -> String {
    let Some((date, _)) = info(if dbip_active() { SRC_DBIP } else { SRC_RIR }) else {
        return if city_active() {
            String::from("Orte: DB-IP.com (CC BY 4.0) · Ländertabelle nicht verfügbar")
        } else if loading() {
            String::from("Ländertabelle wird geladen…")
        } else {
            String::from("IP-Ländertabelle nicht verfügbar")
        };
    };
    if dbip_active() {
        format!("IP-Geolokalisierung von DB-IP.com (CC BY 4.0) · Stand {}", date)
    } else if city_active() {
        format!("Länder laut RIPE NCC, ARIN, APNIC, LACNIC, AFRINIC · Orte: IP-Geolokalisierung von DB-IP.com (CC BY 4.0) · Stand {}", date)
    } else {
        format!("Registrierungsland laut RIPE NCC, ARIN, APNIC, LACNIC, AFRINIC · Stand {}", date)
    }
}

/// Draw a country's flag with its top-left corner at (x, y); returns the
/// width used (0 if the country has no flag).
pub fn draw_flag(fb: &mut gfx::Fb, x: i32, y: i32, country: usize) -> i32 {
    let w = WORLD.lock();
    match w.as_ref() {
        Some(w) => draw_flag_in(fb, w, x, y, country),
        None => 0,
    }
}

/// `draw_flag` for callers that already hold the world lock.
pub fn draw_flag_in(fb: &mut gfx::Fb, w: &World, x: i32, y: i32, country: usize) -> i32 {
    let Some(px) = w.flag(country) else { return 0 };
    fb.blit_rgb(x, y, w.flag_w as i32, w.flag_h as i32, px, 255);
    fb.rrect_stroke(x - 1, y - 1, w.flag_w as i32 + 2, w.flag_h as i32 + 2, 2, 1, crate::ui::CYAN_DIM, 120);
    w.flag_w as i32
}

// ── Shared country tag for tables and fact rows ─────────────────────────────

/// What a country tag shows for an address.
#[derive(Clone, Copy, PartialEq)]
pub enum Tag {
    Country(usize),
    /// Private, shared (CGN) or otherwise non-routed space.
    Local,
    /// Tables still loading.
    Loading,
    Unknown,
}

pub fn tag(ip: IpAddr) -> Tag {
    if !crate::geo_db::is_public(ip) {
        return Tag::Local;
    }
    match country(ip) {
        Some(c) => Tag::Country(c),
        None if loading() => Tag::Loading,
        None => Tag::Unknown,
    }
}

/// Country code (e.g. "DE") of a world index.
pub fn code_of(i: usize) -> String {
    WORLD.lock().as_ref().and_then(|w| w.countries.get(i).map(|c| String::from(c.code_str()))).unwrap_or_default()
}

/// World index of a country code.
pub fn index_of(code: &str) -> Option<usize> {
    let b = code.as_bytes();
    if b.len() != 2 {
        return None;
    }
    WORLD.lock().as_ref()?.index([b[0].to_ascii_uppercase(), b[1].to_ascii_uppercase()])
}

/// Draw flag plus country code (`long` = German name) for an address, with
/// the text baseline of a 12 px row at `ty`; at most `max_w` wide. Local
/// addresses read "Lokal", unknown public ones draw nothing. Returns the
/// width used.
pub fn draw_tag(fb: &mut gfx::Fb, x: i32, ty: i32, ip: IpAddr, long: bool, max_w: i32) -> i32 {
    use crate::ui;
    let (fw, text, color) = match tag(ip) {
        Tag::Country(c) => {
            let fw = if max_w >= 24 { draw_flag(fb, x, ty - 1, c) } else { 0 };
            (fw, if long { name(c) } else { code_of(c) }, ui::TEXT_DIM)
        }
        Tag::Local => (0, String::from("Lokal"), ui::TEXT_FAINT),
        Tag::Loading => (0, String::from("…"), ui::TEXT_FAINT),
        Tag::Unknown => return 0,
    };
    let tx = if fw > 0 { x + fw + 6 } else { x };
    let room = max_w - (tx - x);
    if room < 14 || text.is_empty() {
        return fw;
    }
    let tw = gfx::Fb::text_w(&text, 12, gfx::FONT_REG).min(room);
    fb.text_fit(tx, ty, 12, gfx::FONT_REG, color, &text, room);
    tx - x + tw
}

/// Width `draw_tag` will take (for laying out text after it).
pub fn tag_width(ip: IpAddr, long: bool) -> i32 {
    match tag(ip) {
        Tag::Country(c) => {
            let fw = WORLD.lock().as_ref().map(|w| w.flag_w as i32).unwrap_or(0);
            let t = if long { name(c) } else { code_of(c) };
            fw + 6 + gfx::Fb::text_w(&t, 12, gfx::FONT_REG)
        }
        Tag::Local => gfx::Fb::text_w("Lokal", 12, gfx::FONT_REG),
        Tag::Loading => gfx::Fb::text_w("…", 12, gfx::FONT_REG),
        Tag::Unknown => 0,
    }
}

/// Source line for pages that show countries; only DB-IP requires it.
pub fn draw_attribution(fb: &mut gfx::Fb, x: i32, y: i32, w: i32) {
    if dbip_active() {
        fb.text_fit(x, y, 10, gfx::FONT_REG, crate::ui::TEXT_FAINT, "Länder: IP-Geolokalisierung von DB-IP.com (CC BY 4.0)", w);
    }
}
