//! Inferred next-hop branches from the active interface configuration.

use core::net::IpAddr;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd)]
pub enum Branch {
    Direct,
    Gateway(IpAddr),
    Unknown(bool), // true for IPv6
}

pub struct Config {
    pub ip4: [u8; 4],
    pub mask4: [u8; 4],
    pub gw4: [u8; 4],
    pub ip6: [u8; 16],
    pub prefix6: u8,
    pub link6: [u8; 16],
    pub gw6: [u8; 16],
}

impl Config {
    pub fn branch(&self, ip: IpAddr) -> Branch {
        if ip.is_loopback() {
            return Branch::Direct;
        }
        match ip {
            IpAddr::V4(v4) => {
                let mask = u32::from_be_bytes(self.mask4);
                let own = u32::from_be_bytes(self.ip4);
                let gateway = IpAddr::from(self.gw4);
                if v4.is_unspecified() || v4.is_multicast() || v4.is_broadcast() || self.ip4 == [0; 4] {
                    return Branch::Unknown(false);
                }
                if self.gw4 != [0; 4] && ip == gateway {
                    return Branch::Gateway(gateway);
                }
                if ip == IpAddr::from(self.ip4) || (mask != 0 && u32::from(v4) & mask == own & mask) {
                    return Branch::Direct;
                }
                if mask == 0 { return Branch::Unknown(false); }
                if self.gw4 == [0; 4] { Branch::Unknown(false) } else { Branch::Gateway(gateway) }
            }
            IpAddr::V6(v6) => {
                let gateway = IpAddr::from(self.gw6);
                if v6.is_unspecified() || v6.is_multicast() {
                    return Branch::Unknown(true);
                }
                if self.gw6 != [0; 16] && ip == gateway {
                    return Branch::Gateway(gateway);
                }
                if v6.is_unicast_link_local() {
                    return if self.link6 != [0; 16] { Branch::Direct } else { Branch::Unknown(true) };
                }
                if self.ip6 != [0; 16] {
                    if ip == IpAddr::from(self.ip6) {
                        return Branch::Direct;
                    }
                    if (1..=128).contains(&self.prefix6) {
                        let shift = 128 - self.prefix6;
                        if u128::from(v6) >> shift == u128::from_be_bytes(self.ip6) >> shift {
                            return Branch::Direct;
                        }
                    }
                }
                if self.gw6 == [0; 16] || self.ip6 == [0; 16] || !(1..=128).contains(&self.prefix6) {
                    Branch::Unknown(true)
                } else {
                    Branch::Gateway(gateway)
                }
            }
        }
    }
}
