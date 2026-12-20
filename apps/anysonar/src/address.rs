//! Address identity and wire-independent IPv4/IPv6 target handling.
use alloc::{
    format,
    string::{String, ToString},
};
use core::net::{IpAddr, Ipv6Addr};

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Target {
    pub ip: IpAddr,
    pub zone: Option<String>,
}

impl Target {
    pub fn parse(text: &str) -> Result<Self, String> {
        let text = text.trim();
        let bracketed = text.starts_with('[');
        let text = if bracketed {
            text.strip_prefix('[')
                .and_then(|s| s.strip_suffix(']'))
                .ok_or_else(|| String::from("Ungültige IPv6-Klammern; Port separat angeben"))?
        } else {
            text
        };
        let (literal, zone) = match text.split_once('%') {
            Some((ip, zone)) => {
                if zone.is_empty()
                    || zone.len() > 16
                    || !zone
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
                {
                    return Err(String::from("Ungültige IPv6-Zone"));
                }
                (ip, Some(String::from(zone)))
            }
            None => (text, None),
        };
        let ip: IpAddr = literal
            .parse()
            .map_err(|_| String::from("Ungültige IP-Adresse"))?;
        if bracketed && !matches!(ip, IpAddr::V6(_)) {
            return Err(String::from("Klammern sind nur für IPv6 zulässig"));
        }
        let ip = match ip {
            IpAddr::V6(v6) => match v6.to_ipv4_mapped() {
                Some(v4) => IpAddr::V4(v4),
                None => IpAddr::V6(v6),
            },
            v4 => v4,
        };
        if zone.is_some() && !matches!(ip, IpAddr::V6(_)) {
            return Err(String::from("Eine Zone ist nur für IPv6 zulässig"));
        }
        Ok(Self { ip, zone })
    }
    pub fn display(&self) -> String {
        match &self.zone {
            Some(z) => format!("{}%{}", self.ip, z),
            None => self.ip.to_string(),
        }
    }
    pub fn authority(&self, port: u16) -> String {
        match self.ip {
            IpAddr::V4(_) => format!("{}:{}", self.ip, port),
            IpAddr::V6(_) => match &self.zone {
                Some(z) => format!("[{}%25{}]:{}", self.ip, z, port),
                None => format!("[{}]:{}", self.ip, port),
            },
        }
    }
    /// Pure target validity. Runtime zone-to-interface mapping is checked by
    /// the transport adapter, before any network operation.
    pub fn check_transport(&self) -> Result<(), String> {
        if self.zone.is_none() && matches!(self.ip, IpAddr::V6(ip) if ip.is_unicast_link_local()) {
            return Err(String::from(
                "IPv6-Link-Local benötigt eine Schnittstelle, z. B. %eth0",
            ));
        }
        if self.ip.is_unspecified() || self.ip.is_multicast() {
            return Err(String::from(
                "Bitte eine einzelne Unicast-Zieladresse angeben",
            ));
        }
        Ok(())
    }
    pub fn reverse_name(&self) -> String {
        match self.ip {
            IpAddr::V4(ip) => {
                let b = ip.octets();
                format!("{}.{}.{}.{}.in-addr.arpa", b[3], b[2], b[1], b[0])
            }
            IpAddr::V6(ip) => {
                let mut s = String::with_capacity(72);
                for b in ip.octets().iter().rev() {
                    s.push_str(&format!("{:x}.{:x}.", b & 15, b >> 4));
                }
                s.push_str("ip6.arpa");
                s
            }
        }
    }
}

/// Prefix matching is a filter over known targets; never expands IPv6 networks.
pub fn in_prefix(ip: IpAddr, network: IpAddr, prefix: u8) -> bool {
    match (ip, network) {
        (IpAddr::V4(a), IpAddr::V4(b)) if prefix <= 32 => {
            let mask = if prefix == 0 {
                0
            } else {
                u32::MAX << (32 - prefix)
            };
            u32::from(a) & mask == u32::from(b) & mask
        }
        (IpAddr::V6(a), IpAddr::V6(b)) if prefix <= 128 => {
            let mask = if prefix == 0 {
                0
            } else {
                u128::MAX << (128 - prefix)
            };
            u128::from(a) & mask == u128::from(b) & mask
        }
        _ => false,
    }
}

pub const UNRESOLVED: IpAddr = IpAddr::V6(Ipv6Addr::UNSPECIFIED);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Auto,
    V4,
    V6,
}
impl Family {
    pub fn from_u32(n: u32) -> Self {
        match n {
            1 => Self::V4,
            2 => Self::V6,
            _ => Self::Auto,
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatisch",
            Self::V4 => "IPv4",
            Self::V6 => "IPv6",
        }
    }
    pub fn accepts(self, ip: IpAddr) -> bool {
        match self {
            Self::Auto => true,
            Self::V4 => ip.is_ipv4(),
            Self::V6 => ip.is_ipv6(),
        }
    }
}

/// Copyable persistent interface name for address-specific result keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct InterfaceName {
    bytes: [u8; 16],
    len: u8,
}
impl InterfaceName {
    pub fn new(name: &str) -> Option<Self> {
        if name.is_empty()
            || name.len() > 16
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
        {
            return None;
        }
        let mut bytes = [0; 16];
        bytes[..name.len()].copy_from_slice(name.as_bytes());
        Some(Self {
            bytes,
            len: name.len() as u8,
        })
    }
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes[..self.len as usize]).unwrap_or("")
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct PortAddress {
    pub ip: IpAddr,
    pub zone: Option<InterfaceName>,
}
impl PortAddress {
    pub fn display(self) -> String {
        Target {
            ip: self.ip,
            zone: self.zone.map(|z| String::from(z.as_str())),
        }
        .display()
    }
}
