//! Which target fits which input field. The favorites are one list for the
//! whole app; every field shows the entries it can work with. Syntax only:
//! nothing is resolved, no range is expanded (this runs for every frame).
use crate::{address::Target, targets::valid_hostname};
use alloc::{format, string::String, vec::Vec};
use core::net::{IpAddr, Ipv4Addr};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fit {
    /// One address or host name.
    Host,
    /// Up to this many addresses or host names.
    Hosts(usize),
    /// Lists, ranges and networks, as in the scan of several targets.
    Targets,
    /// The same without IPv6.
    Targets4,
    /// Anything that can be looked up in the DNS.
    DnsName,
    /// Address of a DNS server.
    DnsServer,
    /// Address with prefix; a single address gets the usual one.
    Subnet,
    /// Host name, address or web address.
    TlsHost,
}

/// Same limit as `targets::parse`: at most 1024 hosts.
const MIN_PREFIX4: u8 = 22;
const MAX_RANGE: u32 = 1024;

fn separator(c: char) -> bool {
    c == ',' || c == ';' || c.is_whitespace()
}
fn address(s: &str) -> Option<Target> {
    Target::parse(s).ok().filter(|t| t.check_transport().is_ok())
}
fn host(s: &str) -> bool {
    address(s).is_some() || valid_hostname(s)
}
fn network(s: &str, v6: bool) -> bool {
    let Some((base, prefix)) = s.split_once('/') else { return false };
    let (Ok(base), Ok(prefix)) = (Target::parse(base), prefix.parse::<u8>()) else { return false };
    match base.ip {
        IpAddr::V4(_) => (MIN_PREFIX4..=32).contains(&prefix),
        IpAddr::V6(ip) => v6 && prefix <= 128 && (base.zone.is_some() || !ip.is_unicast_link_local()),
    }
}
/// `10.0.0.1-10.0.0.9` or `10.0.0.1-9`.
fn range(s: &str) -> bool {
    let Some((a, b)) = s.split_once('-') else { return false };
    let Ok(a) = a.parse::<Ipv4Addr>() else { return false };
    let first = u32::from(a);
    let last = match (b.parse::<Ipv4Addr>(), b.parse::<u8>()) {
        (Ok(b), _) => u32::from(b),
        (_, Ok(b)) => first & !0xff | b as u32,
        _ => return false,
    };
    last >= first && last - first < MAX_RANGE
}

pub fn fits(fit: Fit, text: &str) -> bool {
    let mut parts = text.split(separator).filter(|s| !s.is_empty()).peekable();
    if parts.peek().is_none() {
        return false;
    }
    match fit {
        Fit::Host => host(text),
        Fit::Hosts(max) => {
            let parts: Vec<&str> = parts.collect();
            parts.len() <= max && parts.iter().all(|s| host(s))
        }
        Fit::Targets => parts.all(|s| host(s) || network(s, true) || range(s)),
        Fit::Targets4 => parts.all(|s| {
            address(s).map_or(valid_hostname(s), |t| t.ip.is_ipv4()) || network(s, false) || range(s)
        }),
        Fit::DnsName => {
            Target::parse(text).is_ok()
                || !text.contains(separator) && !text.contains(['/', ':']) && text.chars().any(char::is_alphabetic)
        }
        Fit::DnsServer => address(text).is_some_and(|t| t.zone.is_none()),
        Fit::Subnet => address(text).is_some_and(|t| t.zone.is_none()) || crate::subnet::calculate(text).is_ok(),
        Fit::TlsHost => {
            host(text)
                || ["https://", "http://"].iter().any(|p| text.strip_prefix(p).is_some_and(|rest| {
                    host(rest.split('/').next().unwrap_or(""))
                }))
        }
    }
}

/// Text for the field. The subnet calculator needs a prefix, so a single
/// address gets the one of the own network or the usual /24 and /64.
pub fn value(fit: Fit, text: &str, own: ([u8; 4], u8)) -> String {
    if fit == Fit::Subnet {
        if let Ok(t) = Target::parse(text) {
            let prefix = match t.ip {
                IpAddr::V6(_) => 64,
                IpAddr::V4(_) if own.0 != [0; 4] && crate::address::in_prefix(t.ip, own.0.into(), own.1) => own.1,
                IpAddr::V4(_) => 24,
            };
            return format!("{}/{}", t.ip, prefix);
        }
    }
    String::from(text)
}
