//! Does the public IP belong to the own Internet access? Pure rules (no I/O),
//! host-tested in `tests/anysonar_wan.rs`.
//!
//! The public IPv4 address an echo service sees is compared with a reference
//! for the access itself, strongest first:
//! 1. the router's WAN address (UPnP IGD `GetExternalIPAddress`): a different
//!    address means the traffic leaves through something else, even in the
//!    same country;
//! 2. the own global IPv6 address: its prefix comes from the provider, and
//!    VPN clients often tunnel IPv4 only;
//! 3. a country the user remembered while no VPN was active.

use alloc::string::String;
use crate::geo_db::is_public;
use core::net::IpAddr;

/// Where the reference country comes from.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Ref {
    Router,
    Ipv6,
    Remembered,
}

impl Ref {
    pub fn label(self) -> &'static str {
        match self {
            Ref::Router => "according to the router",
            Ref::Ipv6 => "according to the own IPv6 address",
            Ref::Remembered => "remembered",
        }
    }
}

/// Country code, `[0, 0]` = unknown.
pub type Cc = [u8; 2];

#[derive(Clone, Copy, Default)]
pub struct Inputs {
    pub public: Option<IpAddr>,
    pub public_cc: Option<Cc>,
    /// Router WAN address (any class; non-public means CGN / double NAT).
    pub router: Option<IpAddr>,
    pub router_cc: Option<Cc>,
    /// Own global IPv6 address.
    pub v6: Option<IpAddr>,
    pub v6_cc: Option<Cc>,
    pub home: Option<Cc>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Verdict {
    /// Public IP or every reference missing.
    Unknown,
    /// The public IP is the router's own WAN address.
    SameAddress,
    /// Same country as the reference.
    Match(Ref, Cc),
    /// The public IP is in another country: VPN, proxy (or travelling, for a
    /// remembered country).
    CountryDiffers { reference: Ref, public: Cc, home: Cc },
    /// Same country, but not the router's WAN address: VPN or proxy in the
    /// same country.
    OtherAddress(Cc),
}

impl Verdict {
    /// Traffic most likely leaves through a VPN or proxy.
    pub fn suspicious(self) -> bool {
        matches!(self, Verdict::CountryDiffers { .. } | Verdict::OtherAddress(_))
    }
}

/// The router reports a WAN address that is not public itself (provider
/// NAT / double NAT): it cannot be compared with the public IP.
pub fn router_behind_nat(i: &Inputs) -> bool {
    matches!(i.router, Some(r) if !is_public(r))
}

pub fn evaluate(i: &Inputs) -> Verdict {
    let (Some(public), Some(pcc)) = (i.public, i.public_cc) else {
        return Verdict::Unknown;
    };
    if let Some(router) = i.router.filter(|r| is_public(*r) && r.is_ipv4() == public.is_ipv4()) {
        if router == public {
            return Verdict::SameAddress;
        }
        return match i.router_cc {
            Some(rcc) if rcc != pcc => Verdict::CountryDiffers { reference: Ref::Router, public: pcc, home: rcc },
            _ => Verdict::OtherAddress(pcc),
        };
    }
    let v6 = i.v6.filter(|a| is_public(*a)).and(i.v6_cc).map(|c| (Ref::Ipv6, c));
    let reference = v6.or(i.home.map(|c| (Ref::Remembered, c)));
    match reference {
        Some((r, home)) if home != pcc => Verdict::CountryDiffers { reference: r, public: pcc, home },
        Some((r, home)) => Verdict::Match(r, home),
        None => Verdict::Unknown,
    }
}

// ── UPnP IGD wire helpers ───────────────────────────────────────────────────

/// Service types that answer `GetExternalIPAddress`.
pub const WAN_SERVICES: [&str; 3] = [
    "urn:schemas-upnp-org:service:WANIPConnection:2",
    "urn:schemas-upnp-org:service:WANIPConnection:1",
    "urn:schemas-upnp-org:service:WANPPPConnection:1",
];

fn field<'a>(s: &'a str, tag: &str) -> Option<&'a str> {
    let open = alloc::format!("<{}>", tag);
    let close = alloc::format!("</{}>", tag);
    let start = s.find(&open)? + open.len();
    let len = s[start..].find(&close)?;
    Some(s[start..start + len].trim())
}

/// (service type, control URL) of the first WAN connection service in an
/// IGD device description.
pub fn wan_control(xml: &str) -> Option<(String, String)> {
    let mut best: Option<(usize, String, String)> = None;
    for block in xml.split("<service>").skip(1) {
        let block = block.split("</service>").next().unwrap_or(block);
        let (Some(ty), Some(url)) = (field(block, "serviceType"), field(block, "controlURL")) else { continue };
        if let Some(rank) = WAN_SERVICES.iter().position(|s| *s == ty) {
            if url.is_empty() || url.len() > 256 || url.bytes().any(|b| b <= 32 || b >= 127) {
                continue;
            }
            if best.as_ref().map_or(true, |b| rank < b.0) {
                best = Some((rank, String::from(ty), String::from(url)));
            }
        }
    }
    best.map(|(_, t, u)| (t, u))
}

pub fn soap_body(service: &str) -> String {
    alloc::format!(
        "<?xml version=\"1.0\"?>\r\n<s:Envelope xmlns:s=\"http://schemas.xmlsoap.org/soap/envelope/\" s:encodingStyle=\"http://schemas.xmlsoap.org/soap/encoding/\"><s:Body><u:GetExternalIPAddress xmlns:u=\"{}\"></u:GetExternalIPAddress></s:Body></s:Envelope>\r\n",
        service
    )
}

/// `NewExternalIPAddress` from the SOAP answer (namespace prefixes allowed).
pub fn external_ip(xml: &str) -> Option<IpAddr> {
    let start = xml.find("NewExternalIPAddress>")? + "NewExternalIPAddress>".len();
    let len = xml[start..].find('<')?;
    let v: IpAddr = xml[start..start + len].trim().parse().ok()?;
    if v.is_unspecified() { None } else { Some(v) }
}
