//! DNS resolver -- resolves hostnames to IPv4 addresses via UDP queries to port 53.
//! Supports A record lookups with caching, repeated queries, and static hosts file.
//!
//! Resolution order: hosts file → cache → DNS query.

use super::types::{IpAddr, Ipv4Addr, Ipv6Addr};
use crate::sync::spinlock::Spinlock;
use alloc::string::String;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicU16, Ordering};

const DNS_PORT: u16 = 53;
const DNS_CACHE_SIZE: usize = 64;
const HOSTS_PATH: &str = "/System/etc/network/hosts";
const MAX_HOSTS_ENTRIES: usize = 128;

// ── Hosts file ──────────────────────────────────────────────────────────────

/// A static hostname→IP mapping from the hosts file.
struct HostEntry {
    hostname: String,
    addr: Ipv4Addr,
}

/// Static hosts table loaded from `/System/etc/network/hosts`.
static HOSTS_TABLE: Spinlock<Vec<HostEntry>> = Spinlock::new(Vec::new());

/// Load (or reload) the hosts file from disk into the in-memory table.
/// Called at boot after VFS init, and on demand via syscall when the file changes.
pub fn load_hosts() {
    let data = match crate::fs::vfs::read_file_to_vec(HOSTS_PATH) {
        Ok(d) => d,
        Err(_) => {
            // Early boot: networkd hasn't projected the hosts blob from
            // confd yet. It will call SYS_NET_CONFIG reload_hosts once
            // the projection is written. Not an error.
            crate::serial_verbose_println!(
                "[NET] hosts file not yet present (networkd will populate): {}",
                HOSTS_PATH
            );
            return;
        }
    };

    let text = match core::str::from_utf8(&data) {
        Ok(t) => t,
        Err(_) => {
            crate::serial_verbose_println!("[NET] hosts file is not valid UTF-8");
            return;
        }
    };

    let mut entries: Vec<HostEntry> = Vec::new();

    for line in text.split('\n') {
        let line = line.trim();
        // Skip empty lines and comments
        if line.is_empty() || line.starts_with('#') {
            continue;
        }

        // Split on whitespace: first token is IP, rest are hostnames/aliases
        let mut parts = line.split_whitespace();
        let ip_str = match parts.next() {
            Some(s) => s,
            None => continue,
        };

        let ip = match Ipv4Addr::parse(ip_str) {
            Some(a) => a,
            None => continue,
        };

        // Each remaining token is a hostname or alias
        for name in parts {
            if entries.len() >= MAX_HOSTS_ENTRIES {
                break;
            }
            entries.push(HostEntry {
                hostname: String::from(name),
                addr: ip,
            });
        }
    }

    let count = entries.len();
    {
        let mut table = HOSTS_TABLE.lock();
        *table = entries;
    }
    crate::serial_verbose_println!("[OK] Loaded {} hosts entries from {}", count, HOSTS_PATH);
}

/// Look up a hostname in the static hosts table.
fn hosts_lookup(hostname: &str) -> Option<Ipv4Addr> {
    let table = HOSTS_TABLE.lock();
    for entry in table.iter() {
        if entry.hostname.eq_ignore_ascii_case(hostname) {
            return Some(entry.addr);
        }
    }
    None
}

/// A cached DNS entry.
struct DnsCacheEntry {
    hostname: String,
    addr: Ipv4Addr,
    /// PIT tick when this entry was cached.
    cached_at: u32,
}

/// Simple DNS cache — stores up to DNS_CACHE_SIZE entries, evicts oldest on overflow.
static DNS_CACHE: Spinlock<Vec<DnsCacheEntry>> = Spinlock::new(Vec::new());
static NEXT_DNS_SRC_PORT: AtomicU16 = AtomicU16::new(49152);
static NEXT_DNS_TXID: AtomicU16 = AtomicU16::new(0xAAB0);

/// Look up a cached DNS entry. Returns None if not cached or expired (5 min TTL).
fn cache_lookup(hostname: &str) -> Option<Ipv4Addr> {
    let cache = DNS_CACHE.lock();
    let now = crate::arch::hal::timer_current_ticks();
    let ttl_ticks = 300 * crate::arch::hal::timer_frequency_hz() as u32; // 5 minutes
    for entry in cache.iter() {
        if entry.hostname == hostname {
            if now.wrapping_sub(entry.cached_at) < ttl_ticks {
                return Some(entry.addr);
            }
        }
    }
    None
}

/// Insert or update a DNS cache entry.
fn cache_insert(hostname: &str, addr: Ipv4Addr) {
    let mut cache = DNS_CACHE.lock();
    let now = crate::arch::hal::timer_current_ticks();
    // Update existing entry if present.
    for entry in cache.iter_mut() {
        if entry.hostname == hostname {
            entry.addr = addr;
            entry.cached_at = now;
            return;
        }
    }
    // Evict oldest if at capacity.
    if cache.len() >= DNS_CACHE_SIZE {
        cache.remove(0);
    }
    cache.push(DnsCacheEntry {
        hostname: String::from(hostname),
        addr,
        cached_at: now,
    });
}

/// Flush the in-kernel DNS cache.
pub fn flush_cache() {
    DNS_CACHE.lock().clear();
}

fn next_txid() -> u16 {
    NEXT_DNS_TXID.fetch_add(1, Ordering::Relaxed)
}

fn bind_query_port() -> Option<u16> {
    for _ in 0..256 {
        let candidate = NEXT_DNS_SRC_PORT.fetch_add(1, Ordering::Relaxed);
        let port = if candidate < 49152 { 49152 } else { candidate };
        let port = if port == u16::MAX { 49152 } else { port };
        if super::udp::bind(port) {
            return Some(port);
        }
    }
    None
}

/// How long to wait for a reply to each query, in ticks. UDP may lose either
/// packet, and a server that has to ask others first can take a second.
const WAITS: [u32; 3] = [500, 1000, 1500];

/// What a datagram means for an open query.
#[derive(Debug, PartialEq)]
pub(crate) enum Reply {
    /// An answer, also if it says that the name does not exist.
    Final,
    /// The server could not answer this time.
    Busy,
    /// Not a reply to this query.
    Other,
}

pub(crate) fn classify(data: &[u8], txid: u16) -> Reply {
    if data.len() < 12 || data[..2] != txid.to_be_bytes() || data[2] & 0x80 == 0 {
        return Reply::Other;
    }
    if data[3] & 0x0F == 2 { Reply::Busy } else { Reply::Final }
}

/// Send a query until a reply arrives.
fn exchange(server: Ipv4Addr, query: &[u8], txid: u16) -> Result<Vec<u8>, &'static str> {
    let src_port = bind_query_port().ok_or("DNS: no free UDP source port")?;
    let mut result = Err("DNS timeout");
    'queries: for wait in WAITS {
        if !super::udp::send(server, src_port, DNS_PORT, query) {
            result = Err("DNS send failed");
            break;
        }
        let start = crate::arch::hal::timer_current_ticks();
        loop {
            let left = wait.saturating_sub(crate::arch::hal::timer_current_ticks().wrapping_sub(start));
            let Some(dgram) = super::udp::recv_timeout(src_port, None, left) else { break };
            match classify(&dgram.data, txid) {
                Reply::Final => {
                    result = Ok(dgram.data);
                    break 'queries;
                }
                // The next query after the pause may succeed.
                Reply::Busy => result = Err("DNS query failed"),
                Reply::Other => {}
            }
        }
    }
    super::udp::unbind(src_port);
    result
}

/// Resolve a hostname to an IPv4 address.
///
/// Resolution order: hosts file → cache → DNS query.
/// DNS results are cached for 5 minutes.
pub fn resolve(hostname: &str) -> Result<Ipv4Addr, &'static str> {
    if super::namespace::current().id() != 0 {
        return if hostname.eq_ignore_ascii_case("localhost") {
            Ok(Ipv4Addr([127, 0, 0, 1]))
        } else {
            Err("No DNS server configured")
        };
    }
    // 1. Check static hosts file.
    if let Some(addr) = hosts_lookup(hostname) {
        return Ok(addr);
    }

    // 2. Check DNS cache.
    if let Some(addr) = cache_lookup(hostname) {
        return Ok(addr);
    }

    let cfg = super::config();
    if cfg.dns == Ipv4Addr::ZERO {
        return Err("No DNS server configured");
    }

    // Build DNS query
    let txid = next_txid();
    let query = build_query(hostname, txid);

    let result = exchange(cfg.dns, &query, txid).and_then(|reply| parse_response(&reply, txid));

    // Cache successful results.
    if let Ok(addr) = result {
        cache_insert(hostname, addr);
    }

    result
}

/// Resolve a hostname to an IPv6 address via AAAA record lookup.
///
/// Resolution order: DNS cache (v6) → DNS query (AAAA).
/// Falls back to None if no AAAA record is found.
pub fn resolve_v6(hostname: &str) -> Result<Ipv6Addr, &'static str> {
    if super::namespace::current().id() != 0 {
        return if hostname.eq_ignore_ascii_case("localhost") {
            Ok(Ipv6Addr::LOOPBACK)
        } else {
            Err("No DNS server configured")
        };
    }
    let cfg = super::config();
    // Prefer IPv6 DNS server, fall back to IPv4 DNS
    let dns_server = if !cfg.ipv6_dns.is_unspecified() {
        // TODO: Use IPv6 DNS when UDP over IPv6 is fully integrated
        // For now, fall back to IPv4 DNS server for AAAA queries
        if cfg.dns == Ipv4Addr::ZERO {
            return Err("No DNS server configured");
        }
        cfg.dns
    } else if cfg.dns == Ipv4Addr::ZERO {
        return Err("No DNS server configured");
    } else {
        cfg.dns
    };

    // Build DNS query for AAAA record
    let txid = next_txid();
    let query = build_query_aaaa(hostname, txid);

    exchange(dns_server, &query, txid).and_then(|reply| parse_response_v6(&reply, txid))
}

/// Build a DNS query for AAAA record (IPv6).
fn build_query_aaaa(hostname: &str, txid: u16) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);

    // Transaction ID
    pkt.push((txid >> 8) as u8);
    pkt.push((txid & 0xFF) as u8);
    // Flags: standard query, recursion desired
    pkt.push(0x01);
    pkt.push(0x00);
    // Questions: 1
    pkt.push(0x00);
    pkt.push(0x01);
    // Answers: 0
    pkt.push(0x00);
    pkt.push(0x00);
    // Authority: 0
    pkt.push(0x00);
    pkt.push(0x00);
    // Additional: 0
    pkt.push(0x00);
    pkt.push(0x00);

    for label in hostname.split('.') {
        let bytes = label.as_bytes();
        if bytes.len() > 63 {
            continue;
        }
        pkt.push(bytes.len() as u8);
        pkt.extend_from_slice(bytes);
    }
    pkt.push(0);

    // Type: AAAA (28)
    pkt.push(0x00);
    pkt.push(0x1C);
    // Class: IN
    pkt.push(0x00);
    pkt.push(0x01);

    pkt
}

/// Parse a DNS response for AAAA records.
fn parse_response_v6(data: &[u8], txid: u16) -> Result<Ipv6Addr, &'static str> {
    if data.len() < 12 {
        return Err("DNS response too short");
    }

    if data[0] != (txid >> 8) as u8 || data[1] != (txid & 0xFF) as u8 {
        return Err("DNS transaction ID mismatch");
    }

    if data[2] & 0x80 == 0 {
        return Err("DNS: not a response");
    }

    let rcode = data[3] & 0x0F;
    if rcode != 0 {
        return Err("DNS query failed");
    }

    let answer_count = ((data[6] as u16) << 8) | data[7] as u16;
    if answer_count == 0 {
        return Err("DNS: no answers");
    }

    let mut off = 12;
    off = skip_name(data, off)?;
    off += 4;
    if off > data.len() {
        return Err("DNS: truncated");
    }

    for _ in 0..answer_count {
        if off >= data.len() {
            break;
        }
        off = skip_name(data, off)?;
        if off + 10 > data.len() {
            return Err("DNS: truncated answer");
        }

        let rtype = ((data[off] as u16) << 8) | data[off + 1] as u16;
        let rdlength = ((data[off + 8] as u16) << 8) | data[off + 9] as u16;
        off += 10;

        if rtype == 28 && rdlength == 16 {
            // AAAA record
            if off + 16 > data.len() {
                return Err("DNS: truncated AAAA record");
            }
            let mut addr = [0u8; 16];
            addr.copy_from_slice(&data[off..off + 16]);
            return Ok(Ipv6Addr(addr));
        }

        off += rdlength as usize;
    }

    Err("DNS: no AAAA record found")
}

fn build_query(hostname: &str, txid: u16) -> Vec<u8> {
    let mut pkt = Vec::with_capacity(64);

    // Transaction ID
    pkt.push((txid >> 8) as u8);
    pkt.push((txid & 0xFF) as u8);
    // Flags: standard query, recursion desired
    pkt.push(0x01);
    pkt.push(0x00);
    // Questions: 1
    pkt.push(0x00);
    pkt.push(0x01);
    // Answers: 0
    pkt.push(0x00);
    pkt.push(0x00);
    // Authority: 0
    pkt.push(0x00);
    pkt.push(0x00);
    // Additional: 0
    pkt.push(0x00);
    pkt.push(0x00);

    // Question: encode hostname as DNS labels
    for label in hostname.split('.') {
        let bytes = label.as_bytes();
        if bytes.len() > 63 {
            continue;
        }
        pkt.push(bytes.len() as u8);
        pkt.extend_from_slice(bytes);
    }
    pkt.push(0); // Root label

    // Type: A (host address)
    pkt.push(0x00);
    pkt.push(0x01);
    // Class: IN (Internet)
    pkt.push(0x00);
    pkt.push(0x01);

    pkt
}

fn parse_response(data: &[u8], txid: u16) -> Result<Ipv4Addr, &'static str> {
    if data.len() < 12 {
        return Err("DNS response too short");
    }

    // Check transaction ID
    if data[0] != (txid >> 8) as u8 || data[1] != (txid & 0xFF) as u8 {
        return Err("DNS transaction ID mismatch");
    }

    // Check response flag
    if data[2] & 0x80 == 0 {
        return Err("DNS: not a response");
    }

    // Check RCODE (bits 0-3 of byte 3)
    let rcode = data[3] & 0x0F;
    if rcode != 0 {
        return Err("DNS query failed");
    }

    let answer_count = ((data[6] as u16) << 8) | data[7] as u16;
    if answer_count == 0 {
        return Err("DNS: no answers");
    }

    // Skip question section
    let mut off = 12;
    // Skip QNAME
    off = skip_name(data, off)?;
    // Skip QTYPE + QCLASS
    off += 4;
    if off > data.len() {
        return Err("DNS: truncated");
    }

    // Parse answers
    for _ in 0..answer_count {
        if off >= data.len() {
            break;
        }
        // Skip NAME (may be a pointer)
        off = skip_name(data, off)?;
        if off + 10 > data.len() {
            return Err("DNS: truncated answer");
        }

        let rtype = ((data[off] as u16) << 8) | data[off + 1] as u16;
        let rdlength = ((data[off + 8] as u16) << 8) | data[off + 9] as u16;
        off += 10;

        if rtype == 1 && rdlength == 4 {
            // A record
            if off + 4 > data.len() {
                return Err("DNS: truncated A record");
            }
            return Ok(Ipv4Addr([
                data[off],
                data[off + 1],
                data[off + 2],
                data[off + 3],
            ]));
        }

        off += rdlength as usize;
    }

    Err("DNS: no A record found")
}

fn skip_name(data: &[u8], mut off: usize) -> Result<usize, &'static str> {
    // DNS names can be either labels or pointers (or mix)
    let mut jumps = 0;
    loop {
        if off >= data.len() {
            return Err("DNS: name overflow");
        }
        let b = data[off];
        if b == 0 {
            // End of name
            return Ok(off + 1);
        }
        if b & 0xC0 == 0xC0 {
            // Pointer — skip 2 bytes, done
            return Ok(off + 2);
        }
        // Label: skip length + label bytes
        off += 1 + (b as usize);
        jumps += 1;
        if jumps > 128 {
            return Err("DNS: name too long");
        }
    }
}
