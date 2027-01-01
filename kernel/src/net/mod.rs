//! Network stack coordinator.
//! Provides global network configuration, packet polling, and sub-module access.

pub mod arp;
pub(crate) mod avm;
pub(crate) mod changes;
pub mod checksum;
pub mod dhcp;
pub mod dns;
pub mod ethernet;
mod forward;
#[cfg(target_arch = "x86_64")]
pub(crate) mod health;
pub mod icmp;
pub mod icmpv6;
pub mod interfaces;
pub mod ipv4;
pub mod ipv6;
pub(crate) mod large;
pub(crate) mod lease;
pub(crate) mod links;
pub mod namespace;
pub mod ndp;
pub mod osfp;
pub mod probe_budget;
pub mod tcp;
pub mod trace;
pub mod trace6_wire;
pub mod types;
pub mod udp;
pub mod udp_audience;
pub mod wifi;

use crate::sync::spinlock::Spinlock;
#[cfg(target_arch = "x86_64")]
pub(crate) mod primary_rx;
#[cfg(target_arch = "x86_64")]
pub(crate) mod worker;
use core::sync::atomic::{AtomicU64, Ordering};
#[cfg(target_arch = "x86_64")]
pub(crate) use primary_rx::{poll_primary_rx, other_adapter, recover, switch_idle};
use types::{Ipv4Addr, Ipv6Addr, MacAddr, NetConfig};

/// Global network configuration protected by a spinlock.
static NET_CONFIG: Spinlock<NetConfig> = Spinlock::new(NetConfig::new());

static RX_PACKETS: AtomicU64 = AtomicU64::new(0);
static TX_PACKETS: AtomicU64 = AtomicU64::new(0);
static RX_BYTES: AtomicU64 = AtomicU64::new(0);
static TX_BYTES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy)]
pub struct NetIoStats {
    pub rx_packets: u64,
    pub tx_packets: u64,
    pub rx_bytes: u64,
    pub tx_bytes: u64,
}

pub fn record_rx_frame(bytes: usize) {
    RX_PACKETS.fetch_add(1, Ordering::Relaxed);
    RX_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    #[cfg(target_arch = "x86_64")]
    health::RECEIVED.now();
}

pub fn record_tx_frame(bytes: usize) {
    TX_PACKETS.fetch_add(1, Ordering::Relaxed);
    TX_BYTES.fetch_add(bytes as u64, Ordering::Relaxed);
    #[cfg(target_arch = "x86_64")]
    health::SENT.now();
}

pub fn io_stats() -> NetIoStats {
    NetIoStats {
        rx_packets: RX_PACKETS.load(Ordering::Relaxed),
        tx_packets: TX_PACKETS.load(Ordering::Relaxed),
        rx_bytes: RX_BYTES.load(Ordering::Relaxed),
        tx_bytes: TX_BYTES.load(Ordering::Relaxed),
    }
}

/// Initialize loopback and transport tables after probing optional NICs.
pub fn init() {
    // Get MAC from the registered NIC driver (E1000, VirtIO Net, etc.)
    let mac_bytes = crate::drivers::network::get_mac().unwrap_or([0; 6]);
    let mac = MacAddr(mac_bytes);

    // Generate IPv6 link-local address from MAC (EUI-64)
    let link_local = if mac_bytes == [0; 6] {
        Ipv6Addr::UNSPECIFIED
    } else {
        Ipv6Addr::from_mac_link_local(&mac)
    };

    {
        let mut cfg = NET_CONFIG.lock();
        cfg.mac = mac;
        cfg.ipv6_link_local = link_local;
    }

    arp::init();
    udp::init();
    tcp::init();

    crate::serial_verbose_println!(
        "[OK] Network stack initialized (MAC={}, IPv6 LL={})",
        mac,
        link_local
    );
}

/// Get a snapshot of the current network config.
pub fn config() -> NetConfig {
    let cfg = NET_CONFIG.lock();
    NetConfig {
        ip: cfg.ip,
        mask: cfg.mask,
        gateway: cfg.gateway,
        dns: cfg.dns,
        mac: cfg.mac,
        ipv6_link_local: cfg.ipv6_link_local,
        ipv6_addr: cfg.ipv6_addr,
        ipv6_prefix_len: cfg.ipv6_prefix_len,
        ipv6_gateway: cfg.ipv6_gateway,
        ipv6_dns: cfg.ipv6_dns,
    }
}

#[cfg(target_arch = "x86_64")]
static PHYSICAL_GENERATION: AtomicU64 = AtomicU64::new(0);
#[cfg(target_arch = "x86_64")]
static PHYSICAL_WIFI: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

pub(crate) fn physical_generation() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        PHYSICAL_GENERATION.load(Ordering::Acquire)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        0
    }
}

pub(crate) fn physical_wifi() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        PHYSICAL_WIFI.load(Ordering::Acquire)
    }
    #[cfg(not(target_arch = "x86_64"))]
    {
        false
    }
}

#[cfg(target_arch = "x86_64")]
pub(crate) fn select_physical_link(mac: [u8; 6], wifi: bool) {
    let mut cfg = NET_CONFIG.lock();
    changes::ipv4(&cfg, Ipv4Addr::ZERO, Ipv4Addr::ZERO);
    changes::ipv6(&cfg, Ipv6Addr::UNSPECIFIED, 64);
    // Both adapters keep their addresses, so their connections go on.
    let adopted = links::promote(mac);
    links::demote(&cfg, arp::take());
    *cfg = NetConfig::new();
    cfg.mac = MacAddr(mac);
    if mac != [0; 6] {
        cfg.ipv6_link_local = Ipv6Addr::from_mac_link_local(&cfg.mac);
    }
    arp::init();
    ndp::clear();
    forward::clear();
    PHYSICAL_WIFI.store(wifi, Ordering::Release);
    PHYSICAL_GENERATION.store(links::next_generation(), Ordering::Release);
    if let Some((old, neighbors)) = adopted.filter(|(old, _)| old.ip != Ipv4Addr::ZERO) {
        changes::ipv4(&cfg, old.ip, old.mask);
        (cfg.ip, cfg.mask, cfg.gateway, cfg.dns) = (old.ip, old.mask, old.gateway, old.dns);
        arp::restore(neighbors);
    } else {
        apply_profile(&mut cfg, &current_profile(mac, wifi));
    }
}

fn preferred_name() -> alloc::string::String {
    current_profile(config().mac.0, physical_wifi()).name
}
/// Settings of the preferred adapter
fn current_profile(mac: [u8; 6], wifi: bool) -> interfaces::IfaceConfig {
    #[cfg(target_arch = "x86_64")]
    let name = crate::drivers::network::interface_name(mac, wifi);
    #[cfg(not(target_arch = "x86_64"))]
    let name = { let _ = (mac, wifi); "eth0" };
    interfaces::profile(&name)
}

fn apply_profile(cfg: &mut NetConfig, profile: &interfaces::IfaceConfig) {
    if profile.method == interfaces::IfaceMethod::Static {
        lease::forget(cfg.mac);
        changes::ipv4(cfg, profile.address, profile.netmask);
        cfg.ip = profile.address;
        cfg.mask = profile.netmask;
        cfg.gateway = profile.gateway;
        cfg.dns = profile.dns;
        if !profile.ipv6_address.is_unspecified() {
            changes::ipv6(cfg, profile.ipv6_address, profile.ipv6_prefix_len);
            cfg.ipv6_addr = profile.ipv6_address;
            cfg.ipv6_prefix_len = profile.ipv6_prefix_len;
            cfg.ipv6_gateway = profile.ipv6_gateway;
            cfg.ipv6_dns = profile.ipv6_dns;
        }
    }
}

pub(crate) fn apply_primary_profile() {
    let mut cfg = NET_CONFIG.lock();
    let profile = current_profile(cfg.mac.0, physical_wifi());
    apply_profile(&mut cfg, &profile);
}

/// Reapply the persistent static profile if the caller still refers to the
/// selected physical link. Keep identity validation and configuration commit
/// under the same lock as a link switch.
pub(crate) fn reapply_static_profile(expected_generation: u64) -> bool {
    if let Some(name) = links::name(expected_generation) {
        let p = interfaces::profile(&name);
        return p.method == interfaces::IfaceMethod::Static
            && links::apply(expected_generation, p.address, p.netmask, p.gateway, p.dns);
    }
    let mut cfg = NET_CONFIG.lock();
    let profile = current_profile(cfg.mac.0, physical_wifi());
    apply_static_profile_if_current(
        &mut cfg,
        &profile,
        expected_generation,
        physical_generation(),
    )
}

fn apply_static_profile_if_current(
    cfg: &mut NetConfig,
    profile: &interfaces::IfaceConfig,
    expected_generation: u64,
    current_generation: u64,
) -> bool {
    if expected_generation != current_generation
        || profile.method != interfaces::IfaceMethod::Static
    {
        return false;
    }
    apply_profile(cfg, profile);
    true
}

#[cfg(test)]
mod profile_tests {
    use super::*;

    #[test]
    fn static_reapply_restores_profile_only_on_current_link() {
        let mut cfg = NetConfig::new();
        cfg.ip = Ipv4Addr([10, 0, 0, 99]);
        let profile = interfaces::IfaceConfig {
            name: alloc::string::String::from("eth0"),
            method: interfaces::IfaceMethod::Static,
            address: Ipv4Addr([10, 0, 0, 4]),
            netmask: Ipv4Addr([255, 255, 255, 0]),
            gateway: Ipv4Addr([10, 0, 0, 1]),
            dns: Ipv4Addr([10, 0, 0, 1]),
            ipv6_address: Ipv6Addr([0xfd, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 4]),
            ipv6_prefix_len: 64,
            ipv6_gateway: Ipv6Addr::UNSPECIFIED,
            ipv6_dns: Ipv6Addr::UNSPECIFIED,
        };
        assert!(!apply_static_profile_if_current(&mut cfg, &profile, 2, 3));
        assert_eq!(cfg.ip.0, [10, 0, 0, 99]);
        assert!(apply_static_profile_if_current(&mut cfg, &profile, 3, 3));
        assert_eq!(cfg.ip.0, profile.address.0);
        assert_eq!(cfg.ipv6_addr.0, profile.ipv6_address.0);
    }
}

/// Address, network, router and name server
type Settings = [Ipv4Addr; 4];

/// Decide about the settings of an adapter and change them under the lock that
/// guards them. `None` if the adapter changed its role by now.
fn change_ipv4<T>(
    generation: u64,
    decide: impl FnOnce(types::MacAddr, Settings) -> (Option<Settings>, T),
) -> Option<T> {
    let mut cfg = NET_CONFIG.lock();
    if generation != physical_generation() {
        drop(cfg);
        return links::change(generation, decide);
    }
    let (new, result) = decide(cfg.mac, [cfg.ip, cfg.mask, cfg.gateway, cfg.dns]);
    if let Some(new) = new {
        changes::ipv4(&cfg, new[0], new[1]);
        [cfg.ip, cfg.mask, cfg.gateway, cfg.dns] = new;
    }
    Some(result)
}
/// Hardware address of the next station from this adapter to `dst`
fn next_station(generation: u64, dst: Ipv4Addr) -> Option<types::MacAddr> {
    ipv4::neighbor(&links::config(generation)?, dst, generation)
}
/// Milliseconds since the start, does not begin again
fn uptime_ms() -> u64 {
    #[cfg(target_arch = "x86_64")]
    return crate::arch::x86::pit::real_ms_since_boot();
    #[cfg(target_arch = "aarch64")]
    crate::arch::hal::timer_current_ticks64()
}

/// Take a configuration snapshot and its interface identity under one lock.
pub(crate) fn physical_config_identity() -> (NetConfig, bool, u64) {
    let cfg = NET_CONFIG.lock();
    let mut copy = NetConfig::new();
    copy.ip = cfg.ip;
    copy.mask = cfg.mask;
    copy.gateway = cfg.gateway;
    copy.dns = cfg.dns;
    copy.mac = cfg.mac;
    copy.ipv6_link_local = cfg.ipv6_link_local;
    copy.ipv6_addr = cfg.ipv6_addr;
    copy.ipv6_prefix_len = cfg.ipv6_prefix_len;
    copy.ipv6_gateway = cfg.ipv6_gateway;
    copy.ipv6_dns = cfg.ipv6_dns;
    (copy, physical_wifi(), physical_generation())
}

/// Another router or name server. The address stays with its DHCP server.
pub(crate) fn set_servers(gateway: Option<Ipv4Addr>, dns: Option<Ipv4Addr>) {
    let mut cfg = NET_CONFIG.lock();
    cfg.gateway = gateway.unwrap_or(cfg.gateway);
    cfg.dns = dns.unwrap_or(cfg.dns);
}

/// Set the network configuration by hand.
pub fn set_config(ip: Ipv4Addr, mask: Ipv4Addr, gateway: Ipv4Addr, dns: Ipv4Addr) {
    let mut cfg = NET_CONFIG.lock();
    lease::forget(cfg.mac);
    changes::ipv4(&cfg, ip, mask);
    cfg.ip = ip;
    cfg.mask = mask;
    cfg.gateway = gateway;
    cfg.dns = dns;
}

/// Update IPv6 network configuration (e.g. after SLAAC or DHCPv6).
pub fn set_config_v6(addr: Ipv6Addr, prefix_len: u8, gateway: Ipv6Addr, dns: Ipv6Addr) {
    let mut cfg = NET_CONFIG.lock();
    changes::ipv6(&cfg, addr, prefix_len);
    cfg.ipv6_addr = addr;
    cfg.ipv6_prefix_len = prefix_len;
    cfg.ipv6_gateway = gateway;
    cfg.ipv6_dns = dns;
}

/// Load network configuration files from disk (hosts + interfaces).
/// Call after VFS is initialized and the root filesystem is mounted.
pub fn load_config_files() {
    dns::load_hosts();
    interfaces::load_interfaces();

    // Send Router Solicitation to discover IPv6 routers and trigger SLAAC
    ndp::send_router_solicitation();
}

/// Poll for incoming packets and dispatch them through the protocol stack.
/// Task context only. Physical RX never uses scheduler identity.
pub fn poll() {
    let stack = namespace::current();
    if stack.id() == 0 {
        poll_rx();
    }
    maintain(&stack);
}

/// Send the acknowledgements and repeated segments that are due.
fn maintain(stack: &namespace::NetworkNamespace) {
    // Rate-limit retransmission checks (every 2 ticks = 20ms).
    // Must match DELAYED_ACK_TICKS so delayed ACKs are flushed on time.
    let now = crate::arch::hal::timer_current_ticks();
    let last = stack.last_check.load(Ordering::Relaxed);
    if now.wrapping_sub(last) >= 2 {
        stack.last_check.store(now, Ordering::Relaxed);
        tcp::maintain(stack);
    }
}

/// Fast path: process incoming packets only, no retransmission checks.
/// Used by recv/send hot paths and IRQ handler for maximum throughput.
pub fn poll_rx() {
    #[cfg(target_arch = "x86_64")]
    {
        // Poll only the primary NIC selected by the network driver registry.
        // Multiple emulated NICs can exist at once in QEMU; accepting RX from a
        // non-primary card mixes MAC identities and poisons ARP/TCP state.
        poll_primary_rx();
    }

    #[cfg(target_arch = "aarch64")]
    {
        crate::drivers::network::poll_rx();
        while let Some(packet) = crate::drivers::network::recv_packet() {
            ethernet::handle_frame(&packet);
        }
    }
}

/// Yield briefly between polling attempts in blocking network helpers.
///
/// Normal syscall/kernel-thread callers should not busy-spin while waiting for
/// ARP/NDP/DNS/ICMP/DHCP progress. If interrupts are currently disabled, we may
/// be in an IRQ or another non-preemptible section, so falling back to a CPU
/// pause is safer than entering the scheduler.
pub(crate) fn wait_for_poll_progress() {
    if crate::arch::hal::interrupts_enabled() {
        let wake_at = crate::arch::hal::timer_current_ticks().wrapping_add(1);
        crate::task::scheduler::sleep_until(wake_at);
    } else {
        core::hint::spin_loop();
    }
}
