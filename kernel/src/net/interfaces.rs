//! Network interface configuration — parses and applies `/System/etc/network/interfaces`.
//!
//! Supports DHCP and static IPv4 configuration per interface.  The parsed
//! configuration is cached in memory so userspace can query it via syscall.

use super::types::{Ipv4Addr, Ipv6Addr};
use crate::sync::spinlock::Spinlock;
use alloc::string::String;
use alloc::vec::Vec;

const INTERFACES_PATH: &str = "/System/etc/network/interfaces";
const MAX_INTERFACES: usize = 8;

/// Configuration method for a network interface.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IfaceMethod {
    Dhcp,
    Static,
    Loopback,
}

/// Parsed configuration for a single network interface.
#[derive(Clone)]
pub struct IfaceConfig {
    /// Interface name (e.g. "eth0").
    pub name: String,
    /// Configuration method.
    pub method: IfaceMethod,
    /// Static IPv4 address (only meaningful when method == Static).
    pub address: Ipv4Addr,
    /// IPv4 subnet mask (only meaningful when method == Static).
    pub netmask: Ipv4Addr,
    /// IPv4 default gateway (only meaningful when method == Static).
    pub gateway: Ipv4Addr,
    /// IPv4 DNS server (only meaningful when method == Static).
    pub dns: Ipv4Addr,
    /// Static IPv6 address (optional, ::0 if not configured).
    pub ipv6_address: Ipv6Addr,
    /// IPv6 prefix length (typically 64).
    pub ipv6_prefix_len: u8,
    /// IPv6 default gateway.
    pub ipv6_gateway: Ipv6Addr,
    /// IPv6 DNS server.
    pub ipv6_dns: Ipv6Addr,
}

impl IfaceConfig {
    /// Create a default DHCP interface configuration.
    fn new_dhcp(name: &str) -> Self {
        IfaceConfig {
            name: String::from(name),
            method: IfaceMethod::Dhcp,
            address: Ipv4Addr::ZERO,
            netmask: Ipv4Addr::ZERO,
            gateway: Ipv4Addr::ZERO,
            dns: Ipv4Addr::ZERO,
            ipv6_address: Ipv6Addr::UNSPECIFIED,
            ipv6_prefix_len: 64,
            ipv6_gateway: Ipv6Addr::UNSPECIFIED,
            ipv6_dns: Ipv6Addr::UNSPECIFIED,
        }
    }
}

/// Cached interface configurations, loaded from disk.
static IFACE_CONFIGS: Spinlock<Vec<IfaceConfig>> = Spinlock::new(Vec::new());

/// The single active physical stack uses a matching interface profile.
pub(super) fn primary_profile(wifi: bool) -> Option<IfaceConfig> {
    let table = IFACE_CONFIGS.lock();
    table
        .iter()
        .find(|c| {
            c.method != IfaceMethod::Loopback
                && (if wifi {
                    c.name == "wlan0"
                } else {
                    c.name != "wlan0"
                })
        })
        .cloned()
        .or_else(|| wifi.then(|| IfaceConfig::new_dhcp("wlan0")))
}

/// Settings of an interface by name. `eth0` stands for the first wired one.
pub(crate) fn profile(name: &str) -> IfaceConfig {
    let mut found = lookup(name).unwrap_or_else(|| IfaceConfig::new_dhcp(name));
    found.name = name.into();
    found
}
fn lookup(name: &str) -> Option<IfaceConfig> {
    let named = || IFACE_CONFIGS.lock().iter().find(|c| c.name == name).cloned();
    match name {
        "eth0" => primary_profile(false),
        "wlan0" => primary_profile(true),
        _ => named(),
    }
}

/// Load (or reload) the interfaces configuration file from disk.
/// Called at boot after VFS init, and on demand via syscall.
pub fn load_interfaces() {
    let data = match crate::fs::vfs::read_file_to_vec(INTERFACES_PATH) {
        Ok(d) => d,
        Err(_) => {
            crate::serial_verbose_println!("[NET] interfaces file not found: {}", INTERFACES_PATH);
            return;
        }
    };

    let text = match core::str::from_utf8(&data) {
        Ok(t) => t,
        Err(_) => {
            crate::serial_verbose_println!("[NET] interfaces file is not valid UTF-8");
            return;
        }
    };

    let mut configs = parse_interfaces(text);

    // Ensure a loopback interface `lo` is always present.
    let has_lo = configs.iter().any(|c| c.name.as_str() == "lo");
    if !has_lo {
        configs.insert(
            0,
            IfaceConfig {
                name: String::from("lo"),
                method: IfaceMethod::Loopback,
                address: Ipv4Addr([127, 0, 0, 1]),
                netmask: Ipv4Addr([255, 0, 0, 0]),
                gateway: Ipv4Addr::ZERO,
                dns: Ipv4Addr::ZERO,
                ipv6_address: Ipv6Addr::LOOPBACK,
                ipv6_prefix_len: 128,
                ipv6_gateway: Ipv6Addr::UNSPECIFIED,
                ipv6_dns: Ipv6Addr::UNSPECIFIED,
            },
        );
    }

    let count = configs.len();
    {
        let mut table = IFACE_CONFIGS.lock();
        *table = configs;
    }
    super::apply_primary_profile();
    crate::serial_verbose_println!(
        "[OK] Loaded {} interface configs from {}",
        count,
        INTERFACES_PATH
    );
}

/// Parse the interfaces config text into a list of interface configurations.
fn parse_interfaces(text: &str) -> Vec<IfaceConfig> {
    let mut configs: Vec<IfaceConfig> = Vec::new();

    for line in text.split('\n') {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        let mut parts = line.split_whitespace();
        let keyword = match parts.next() {
            Some(k) => k,
            None => continue,
        };

        match keyword {
            "iface" => {
                if configs.len() >= MAX_INTERFACES {
                    break;
                }
                let name = match parts.next() {
                    Some(n) => n,
                    None => continue,
                };
                let method_str = match parts.next() {
                    Some(m) => m,
                    None => continue,
                };
                let method = match method_str {
                    "dhcp" => IfaceMethod::Dhcp,
                    "static" => IfaceMethod::Static,
                    "loopback" => IfaceMethod::Loopback,
                    _ => continue,
                };
                configs.push(IfaceConfig {
                    name: String::from(name),
                    method,
                    address: Ipv4Addr::ZERO,
                    netmask: Ipv4Addr::ZERO,
                    gateway: Ipv4Addr::ZERO,
                    dns: Ipv4Addr::ZERO,
                    ipv6_address: Ipv6Addr::UNSPECIFIED,
                    ipv6_prefix_len: 64,
                    ipv6_gateway: Ipv6Addr::UNSPECIFIED,
                    ipv6_dns: Ipv6Addr::UNSPECIFIED,
                });
            }
            "address" | "netmask" | "gateway" | "dns" => {
                // These are sub-keys for the most recent iface block
                if let Some(cfg) = configs.last_mut() {
                    if let Some(val_str) = parts.next() {
                        if let Some(addr) = Ipv4Addr::parse(val_str) {
                            match keyword {
                                "address" => cfg.address = addr,
                                "netmask" => cfg.netmask = addr,
                                "gateway" => cfg.gateway = addr,
                                "dns" => cfg.dns = addr,
                                _ => {}
                            }
                        }
                    }
                }
            }
            "ipv6_address" | "ipv6_gateway" | "ipv6_dns" => {
                if let Some(cfg) = configs.last_mut() {
                    if let Some(val_str) = parts.next() {
                        // Handle "addr/prefix" notation for ipv6_address
                        if keyword == "ipv6_address" {
                            if let Some(slash) = val_str.find('/') {
                                let addr_str = &val_str[..slash];
                                let prefix_str = &val_str[slash + 1..];
                                if let Some(addr) = Ipv6Addr::parse(addr_str) {
                                    cfg.ipv6_address = addr;
                                    if let Ok(pl) = prefix_str.parse::<u8>() {
                                        cfg.ipv6_prefix_len = pl;
                                    }
                                }
                            } else if let Some(addr) = Ipv6Addr::parse(val_str) {
                                cfg.ipv6_address = addr;
                            }
                        } else if let Some(addr) = Ipv6Addr::parse(val_str) {
                            match keyword {
                                "ipv6_gateway" => cfg.ipv6_gateway = addr,
                                "ipv6_dns" => cfg.ipv6_dns = addr,
                                _ => {}
                            }
                        }
                    }
                }
            }
            _ => {} // Ignore unknown keywords
        }
    }

    configs
}

/// Get a snapshot of the current interface configurations.
pub fn get_configs() -> Vec<IfaceConfig> {
    IFACE_CONFIGS.lock().clone()
}

/// Serialize interface configs into a byte buffer for userspace consumption.
///
/// Format per entry (128 bytes):
///   - `[0]`:      method (0=dhcp, 1=static, 2=loopback)
///   - `[1]`:      name length
///   - `[2..18]`:  name bytes (max 16 chars, null-padded)
///   - `[18..22]`: IPv4 address
///   - `[22..26]`: IPv4 netmask
///   - `[26..30]`: IPv4 gateway
///   - `[30..34]`: IPv4 dns
///   - `[34]`:     IPv6 prefix length
///   - `[35..37]`: reserved
///   - `[37..53]`: IPv6 address (16 bytes)
///   - `[53..69]`: IPv6 gateway (16 bytes)
///   - `[69..85]`: IPv6 dns (16 bytes)
///   - `[85..128]`: reserved (zeroed)
///
/// Returns the number of entries written.
pub fn serialize_configs(buf: &mut [u8]) -> u32 {
    let configs = IFACE_CONFIGS.lock();
    let entry_size = 128;
    let max_entries = buf.len() / entry_size;
    let count = configs.len().min(max_entries);

    for (i, cfg) in configs.iter().enumerate() {
        if i >= count {
            break;
        }
        let off = i * entry_size;

        // Zero out the entry
        for b in &mut buf[off..off + entry_size] {
            *b = 0;
        }

        buf[off] = match cfg.method {
            IfaceMethod::Dhcp => 0,
            IfaceMethod::Static => 1,
            IfaceMethod::Loopback => 2,
        };

        let name_bytes = cfg.name.as_bytes();
        let name_len = name_bytes.len().min(16);
        buf[off + 1] = name_len as u8;
        buf[off + 2..off + 2 + name_len].copy_from_slice(&name_bytes[..name_len]);

        buf[off + 18..off + 22].copy_from_slice(&cfg.address.0);
        buf[off + 22..off + 26].copy_from_slice(&cfg.netmask.0);
        buf[off + 26..off + 30].copy_from_slice(&cfg.gateway.0);
        buf[off + 30..off + 34].copy_from_slice(&cfg.dns.0);

        // IPv6 fields
        buf[off + 34] = cfg.ipv6_prefix_len;
        buf[off + 37..off + 53].copy_from_slice(&cfg.ipv6_address.0);
        buf[off + 53..off + 69].copy_from_slice(&cfg.ipv6_gateway.0);
        buf[off + 69..off + 85].copy_from_slice(&cfg.ipv6_dns.0);
    }

    count as u32
}

/// Deserialize interface configs from a userspace buffer and save to disk.
///
/// Uses the same 128-byte-per-entry format as `serialize_configs`.
/// After parsing, writes the new config to `/System/etc/network/interfaces`
/// and updates the in-memory cache.
pub fn apply_and_save(buf: &[u8], count: u32) -> u32 {
    let count = count as usize;
    let entry_size = 128;
    if count == 0 || buf.len() < count * entry_size {
        return u32::MAX;
    }

    let mut configs: Vec<IfaceConfig> = Vec::new();

    for i in 0..count {
        let off = i * entry_size;
        let method = match buf[off] {
            0 => IfaceMethod::Dhcp,
            1 => IfaceMethod::Static,
            2 => IfaceMethod::Loopback,
            _ => continue,
        };

        let name_len = (buf[off + 1] as usize).min(16);
        let name = match core::str::from_utf8(&buf[off + 2..off + 2 + name_len]) {
            Ok(s) => String::from(s),
            Err(_) => continue,
        };

        let address = Ipv4Addr([buf[off + 18], buf[off + 19], buf[off + 20], buf[off + 21]]);
        let netmask = Ipv4Addr([buf[off + 22], buf[off + 23], buf[off + 24], buf[off + 25]]);
        let gateway = Ipv4Addr([buf[off + 26], buf[off + 27], buf[off + 28], buf[off + 29]]);
        let dns = Ipv4Addr([buf[off + 30], buf[off + 31], buf[off + 32], buf[off + 33]]);

        // IPv6 fields
        let ipv6_prefix_len = buf[off + 34];
        let mut ipv6_addr_bytes = [0u8; 16];
        let mut ipv6_gw_bytes = [0u8; 16];
        let mut ipv6_dns_bytes = [0u8; 16];
        ipv6_addr_bytes.copy_from_slice(&buf[off + 37..off + 53]);
        ipv6_gw_bytes.copy_from_slice(&buf[off + 53..off + 69]);
        ipv6_dns_bytes.copy_from_slice(&buf[off + 69..off + 85]);

        configs.push(IfaceConfig {
            name,
            method,
            address,
            netmask,
            gateway,
            dns,
            ipv6_address: Ipv6Addr(ipv6_addr_bytes),
            ipv6_prefix_len: if ipv6_prefix_len > 0 {
                ipv6_prefix_len
            } else {
                64
            },
            ipv6_gateway: Ipv6Addr(ipv6_gw_bytes),
            ipv6_dns: Ipv6Addr(ipv6_dns_bytes),
        });
    }

    // Generate config file text
    let mut text = String::from("# anyOS network interfaces configuration\n");
    text.push_str("#\n");
    text.push_str("# Syntax:\n");
    text.push_str("#   iface <name> dhcp\n");
    text.push_str("#\n");
    text.push_str("#   iface <name> static\n");
    text.push_str("#     address <ip>\n");
    text.push_str("#     netmask <mask>\n");
    text.push_str("#     gateway <gw>\n");
    text.push_str("#     dns <dns>\n");
    text.push('\n');

    for cfg in &configs {
        match cfg.method {
            IfaceMethod::Dhcp => {
                text.push_str("iface ");
                text.push_str(&cfg.name);
                text.push_str(" dhcp\n");
            }
            IfaceMethod::Static => {
                text.push_str("iface ");
                text.push_str(&cfg.name);
                text.push_str(" static\n");
                push_ip_line(&mut text, "  address ", cfg.address);
                push_ip_line(&mut text, "  netmask ", cfg.netmask);
                push_ip_line(&mut text, "  gateway ", cfg.gateway);
                push_ip_line(&mut text, "  dns ", cfg.dns);
                if !cfg.ipv6_address.is_unspecified() {
                    push_ipv6_addr_line(
                        &mut text,
                        "  ipv6_address ",
                        cfg.ipv6_address,
                        cfg.ipv6_prefix_len,
                    );
                    if !cfg.ipv6_gateway.is_unspecified() {
                        push_ipv6_line(&mut text, "  ipv6_gateway ", cfg.ipv6_gateway);
                    }
                    if !cfg.ipv6_dns.is_unspecified() {
                        push_ipv6_line(&mut text, "  ipv6_dns ", cfg.ipv6_dns);
                    }
                }
            }
            IfaceMethod::Loopback => {
                text.push_str("iface ");
                text.push_str(&cfg.name);
                text.push_str(" loopback\n");
                push_ip_line(&mut text, "  address ", cfg.address);
                push_ip_line(&mut text, "  netmask ", cfg.netmask);
            }
        }
    }

    // Write to disk
    let write_ok = write_file(INTERFACES_PATH, text.as_bytes());

    let names = super::links::names().into_iter().chain([super::preferred_name()]);
    let fixed = |name: &String| profile(name).method == IfaceMethod::Static;
    let before: Vec<String> = names.filter(fixed).collect();
    *IFACE_CONFIGS.lock() = configs;
    // Back from a fixed address: DHCP starts over without one.
    for name in before.iter().filter(|name| !fixed(name)) {
        if !super::links::configure(name, None) {
            super::set_config(Ipv4Addr::ZERO, Ipv4Addr::ZERO, Ipv4Addr::ZERO, Ipv4Addr::ZERO);
        }
    }
    for name in super::links::names().iter().filter(|name| fixed(name)) {
        super::links::configure(name, Some(&profile(name)));
    }
    super::apply_primary_profile();

    if write_ok {
        0
    } else {
        u32::MAX
    }
}

/// Helper: append "  <prefix><ip>\n" to a string.
fn push_ip_line(text: &mut String, prefix: &str, ip: Ipv4Addr) {
    use core::fmt::Write;
    text.push_str(prefix);
    let _ = write!(text, "{}", ip);
    text.push('\n');
}

/// Helper: append "  <prefix><ipv6>\n" to a string.
fn push_ipv6_line(text: &mut String, prefix: &str, ip: Ipv6Addr) {
    use core::fmt::Write;
    text.push_str(prefix);
    let _ = write!(text, "{}", ip);
    text.push('\n');
}

/// Helper: append "  <prefix><ipv6>/<prefix_len>\n" to a string.
fn push_ipv6_addr_line(text: &mut String, prefix: &str, ip: Ipv6Addr, prefix_len: u8) {
    use core::fmt::Write;
    text.push_str(prefix);
    let _ = write!(text, "{}/{}", ip, prefix_len);
    text.push('\n');
}

/// Write bytes to a file, creating/truncating as needed.
fn write_file(path: &str, data: &[u8]) -> bool {
    use crate::fs::file::FileFlags;
    use crate::fs::vfs;
    let _internal = vfs::enter::Internal::begin();
    let fd = match vfs::open(path, FileFlags::CREATE_WRITE) {
        Ok(f) => f,
        Err(_) => return false,
    };
    let ok = vfs::write(fd, data).is_ok();
    let _ = vfs::close(fd);
    ok
}
