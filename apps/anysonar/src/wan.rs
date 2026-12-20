//! Does the public IP match the own Internet access? Collects the references
//! (`wan_rules` explains them) and turns the verdict into page text.
//!
//! The router is asked over UPnP IGD only: SSDP search, its description and
//! one SOAP call, all to the default gateway and nowhere else.

use crate::wan_rules::{self, Cc, Inputs, Ref, Verdict};
use crate::{diag, discovery_wire as wire, geo, ui, util};
use anyos_std::{format, String};
use core::net::IpAddr;
use core::sync::atomic::AtomicBool;

pub struct Router {
    /// WAN address the router reported.
    pub ip: Option<IpAddr>,
    pub busy: bool,
    /// A query finished (with or without an answer).
    pub done: bool,
}

pub static ROUTER: util::Lock<Router> = util::Lock::new(Router { ip: None, busy: false, done: false });
/// Country the user remembered as the own access; `[0, 0]` = none.
pub static HOME: util::Lock<Cc> = util::Lock::new([0, 0]);
static RUN: AtomicBool = AtomicBool::new(true);

/// Ask the router for its WAN address (background).
pub fn start(pool: &mut util::Pool) {
    if pool.busy() {
        return;
    }
    ROUTER.lock().busy = true;
    if !pool.spawn(router_thread, "igd") {
        ROUTER.lock().busy = false;
    }
}

fn router_thread() {
    let ip = query_router();
    let mut r = ROUTER.lock();
    r.ip = ip;
    r.busy = false;
    r.done = true;
}

/// SSDP search for an Internet Gateway Device answering from `gw`.
fn find_igd(gw: [u8; 4]) -> Option<String> {
    let port = util::udp_open(100)?;
    for st in ["urn:schemas-upnp-org:device:InternetGatewayDevice:2", "urn:schemas-upnp-org:device:InternetGatewayDevice:1"] {
        let q = format!("M-SEARCH * HTTP/1.1\r\nHOST: 239.255.255.250:1900\r\nMAN: \"ssdp:discover\"\r\nMX: 1\r\nST: {}\r\n\r\n", st);
        anyos_std::net::udp_sendto(&[239, 255, 255, 250], 1900, port, q.as_bytes(), 0);
        // UPnP 1.1 devices answer unicast searches as well.
        anyos_std::net::udp_sendto(&gw, 1900, port, q.as_bytes(), 0);
    }
    let end = util::now_ms().wrapping_add(1600);
    let mut buf = [0u8; 4096];
    let mut found = None;
    while (end.wrapping_sub(util::now_ms()) as i32) > 0 {
        let n = anyos_std::net::udp_recvfrom(port, &mut buf);
        if n == u32::MAX || n < 8 {
            continue;
        }
        let n = (n as usize).min(buf.len());
        let plen = (u16::from_le_bytes([buf[6], buf[7]]) as usize).min(n - 8);
        if buf[0..4] != gw {
            continue;
        }
        if let Some(r) = wire::ssdp(&buf[8..8 + plen]) {
            found = Some(r.location);
            break;
        }
    }
    util::udp_close(port);
    found
}

fn query_router() -> Option<IpAddr> {
    let gw = util::net_cfg().gw;
    if gw == [0; 4] {
        return None;
    }
    let gwip = IpAddr::V4(gw.into());
    let at_gateway = |host: &str| util::resolve_target(host).map(|t| t.ip == gwip).unwrap_or(false);
    let (host, port, path) = wire::http_location(&find_igd(gw)?)?;
    if !at_gateway(&host) {
        return None;
    }
    let (200, xml) = util::http_get(gwip, port, &host, &path, 48_000, 1500, &RUN)? else { return None };
    let (service, control) = wan_rules::wan_control(&xml)?;
    let (chost, cport, cpath) = if control.starts_with("http://") {
        let (h, p, path) = wire::http_location(&control)?;
        if !at_gateway(&h) {
            return None;
        }
        (h, p, path)
    } else {
        (host, port, if control.starts_with('/') { control } else { format!("/{}", control) })
    };
    let headers = format!("Content-Type: text/xml; charset=\"utf-8\"\r\nSOAPAction: \"{}#GetExternalIPAddress\"\r\n", service);
    let (status, body) = util::http_request(gwip, cport, &chost, "POST", &cpath, &headers, &wan_rules::soap_body(&service), 8000, 1500, &RUN)?;
    if status != 200 {
        return None;
    }
    wan_rules::external_ip(&body)
}

fn cc_of(ip: IpAddr) -> Option<Cc> {
    let c = geo::code(ip)?;
    let b = c.as_bytes();
    if b.len() == 2 { Some([b[0], b[1]]) } else { None }
}

pub fn public_ip() -> Option<IpAddr> {
    diag::PUBLIC.lock().ip.parse().ok()
}

pub fn inputs() -> Inputs {
    let public = public_ip();
    let router = ROUTER.lock().ip;
    let g6 = util::net_cfg6().global;
    let v6 = if g6 == [0; 16] { None } else { Some(IpAddr::V6(g6.into())) };
    let home = *HOME.lock();
    Inputs {
        public,
        public_cc: public.and_then(cc_of),
        router,
        router_cc: router.and_then(cc_of),
        v6,
        v6_cc: v6.and_then(cc_of),
        home: if home == [0, 0] { None } else { Some(home) },
    }
}

pub fn verdict() -> Verdict {
    wan_rules::evaluate(&inputs())
}

/// German country name of a code (falls back to the code).
pub fn country_name(cc: Cc) -> String {
    let code = core::str::from_utf8(&cc).unwrap_or("??");
    geo::index_of(code).map(geo::name).filter(|n| !n.is_empty()).unwrap_or_else(|| String::from(code))
}

pub fn home_str() -> String {
    let h = *HOME.lock();
    if h == [0, 0] { String::new() } else { String::from(core::str::from_utf8(&h).unwrap_or("")) }
}

pub fn set_home(code: &str) {
    let b = code.as_bytes();
    *HOME.lock() = if b.len() == 2 && b.iter().all(|c| c.is_ascii_alphabetic()) { [b[0].to_ascii_uppercase(), b[1].to_ascii_uppercase()] } else { [0, 0] };
}

/// Short badge for the verdict: (text, colour), `None` when undecided.
pub fn badge(v: Verdict) -> Option<(&'static str, u32)> {
    match v {
        Verdict::SameAddress => Some(("DIREKT", ui::GREEN)),
        Verdict::Match(..) => Some(("LAND PASST", ui::GREEN)),
        Verdict::CountryDiffers { .. } => Some(("VPN / PROXY?", ui::ORANGE)),
        Verdict::OtherAddress(_) => Some(("VPN / PROXY?", ui::YELLOW)),
        Verdict::Unknown => None,
    }
}

/// One explanatory line for the "Mein Netzwerk" page: (text, colour).
pub fn describe(i: &Inputs, v: Verdict) -> (String, u32) {
    let nat = if wan_rules::router_behind_nat(i) { " Der Router hat selbst keine öffentliche WAN-Adresse (Provider-NAT)." } else { "" };
    match v {
        Verdict::Unknown if i.public.is_none() => (String::new(), ui::TEXT_FAINT),
        Verdict::Unknown if geo::loading() => (String::from("Länderdaten werden geladen…"), ui::TEXT_FAINT),
        Verdict::Unknown if i.public_cc.is_none() => (String::from("Für die öffentliche IP ist kein Land bekannt."), ui::TEXT_FAINT),
        Verdict::Unknown => (
            format!("Kein Vergleichswert: Router ohne UPnP-Auskunft, keine globale IPv6-Adresse.{} Ohne aktives VPN kannst du das Land merken.", nat),
            ui::TEXT_DIM,
        ),
        Verdict::SameAddress => (String::from("Die öffentliche IP ist die WAN-Adresse deines Routers: kein VPN und kein Proxy im Weg."), ui::GREEN),
        Verdict::Match(r, cc) => (format!("Öffentliche IP und Anschluss: {} ({}).{}", country_name(cc), r.label(), nat), ui::GREEN),
        Verdict::CountryDiffers { reference: Ref::Remembered, public, home } => (
            format!("Öffentliche IP: {} · Anschluss: {} (gemerkt). Ein VPN oder Proxy ist aktiv, oder du bist unterwegs.", country_name(public), country_name(home)),
            ui::ORANGE,
        ),
        Verdict::CountryDiffers { reference, public, home } => (
            format!("Öffentliche IP: {} · Anschluss: {} ({}). Vermutlich ist ein VPN oder Proxy aktiv.", country_name(public), country_name(home), reference.label()),
            ui::ORANGE,
        ),
        Verdict::OtherAddress(cc) => (
            format!(
                "Öffentliche IP ({}) ist nicht die WAN-Adresse deines Routers ({}). Vermutlich ein VPN oder Proxy im selben Land.",
                country_name(cc),
                i.router.map(|r| format!("{}", r)).unwrap_or_default()
            ),
            ui::YELLOW,
        ),
    }
}
