//! Exercise production ARP/NDP and Ethernet after a simulated link switch.
extern crate alloc;

type Settings = [types::Ipv4Addr; 4];
mod lease {
    pub fn forget(_: super::types::MacAddr) {}
}
mod health {
    use core::sync::atomic::AtomicU32;
    pub static NOT_SENT: AtomicU32 = AtomicU32::new(0);
}

use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

static GENERATION: AtomicU64 = AtomicU64::new(1);
static SWITCH_ON_TRACE: AtomicBool = AtomicBool::new(false);
static SWITCH_ON_CHECKSUM: AtomicBool = AtomicBool::new(false);
static SENT: AtomicU64 = AtomicU64::new(0);

#[macro_export]
macro_rules! serial_verbose_println {
    ($($t:tt)*) => {{}};
}

mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 {
            1
        }
        pub fn timer_frequency_hz() -> u64 {
            100
        }
    }
}
mod sync {
    pub mod spinlock {
        use std::sync::{Mutex, MutexGuard};
        pub struct Spinlock<T>(Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(Mutex::new(value))
            }
            pub fn lock(&self) -> MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}
mod drivers {
    pub mod network {
        use super::super::*;
        pub fn transmit_generation(_: &[u8], generation: u64) -> bool {
            if generation != GENERATION.load(Ordering::SeqCst) {
                return false;
            }
            SENT.fetch_add(1, Ordering::SeqCst);
            true
        }
        pub fn transmit_from(_: [u8; 6], _: &[u8]) -> bool {
            false // the adapter of the old identity is gone
        }
    }
}

#[path = "../../kernel/src/net/arp.rs"]
mod arp;
#[path = "../../kernel/src/net/ethernet.rs"]
mod ethernet;
#[path = "../../kernel/src/net/ipv6.rs"]
mod ipv6;
#[path = "../../kernel/src/net/ndp.rs"]
mod ndp;
#[path = "../../kernel/src/net/types.rs"]
mod types;
use types::{Ipv4Addr, Ipv6Addr, MacAddr, NetConfig};

// ipv6.rs imports its namespace from crate::net.
mod net {
    pub(crate) use super::namespace;
}
mod namespace {
    pub struct NetworkNamespace;
    pub static INITIAL: NetworkNamespace = NetworkNamespace;
    impl NetworkNamespace {
        pub fn id(&self) -> u32 {
            0
        }
        pub fn config(&self) -> super::NetConfig {
            super::config()
        }
        pub fn loopback_up(&self) -> bool {
            true
        }
        pub fn ipv4_forwarding(&self) -> bool {
            false
        }
    }
}
/// One adapter. Its generation ends when it changes its role.
mod links {
    use super::*;
    pub type Neighbors = alloc::collections::BTreeMap<u32, (MacAddr, u32)>;
    pub fn alive(generation: u64) -> bool {
        physical_generation() == generation
    }
    pub fn config(generation: u64) -> Option<NetConfig> {
        alive(generation).then(super::config)
    }
    pub fn neighbor(generation: u64, ip: Ipv4Addr) -> Option<MacAddr> {
        alive(generation).then(|| arp::lookup(ip)).flatten()
    }
    pub fn learn(_: [u8; 6], _: Ipv4Addr, _: MacAddr) -> Option<(NetConfig, u64)> {
        None
    }
}
mod forward {
    pub fn resolved(_: super::Ipv4Addr, _: super::MacAddr) {}
}
mod ipv4 {
    pub fn handle_ipv4(_: &[u8], _: super::MacAddr, _: super::MacAddr, _: Option<[u8; 6]>) {}
}
mod icmpv6 {
    use super::*;
    pub const ICMPV6_NEIGHBOR_SOLICITATION: u8 = 135;
    pub const ICMPV6_NEIGHBOR_ADVERTISEMENT: u8 = 136;
    pub const ICMPV6_ROUTER_SOLICITATION: u8 = 133;
    pub fn compute_icmpv6_checksum(_: &mut [u8], _: &Ipv6Addr, _: &Ipv6Addr) {
        if SWITCH_ON_CHECKSUM.swap(false, Ordering::SeqCst) {
            GENERATION.fetch_add(1, Ordering::SeqCst);
        }
    }
    pub fn handle_icmpv6(_: &namespace::NetworkNamespace, _: &ipv6::Ipv6Packet<'_>) {}
}
mod tcp {
    pub fn handle_tcp_v6(_: &super::namespace::NetworkNamespace, _: &super::ipv6::Ipv6Packet<'_>) {}
}
mod udp {
    pub fn handle_udp_v6(_: &super::namespace::NetworkNamespace, _: &super::ipv6::Ipv6Packet<'_>) {}
}
mod trace {
    use super::*;
    pub const DIR_TX: u8 = 1;
    pub const DIR_RX: u8 = 2;
    pub fn record_frame(_: u8, _: &[u8]) {
        if SWITCH_ON_TRACE.swap(false, Ordering::SeqCst) {
            GENERATION.fetch_add(1, Ordering::SeqCst);
        }
    }
}

static NET_CONFIG: sync::spinlock::Spinlock<NetConfig> =
    sync::spinlock::Spinlock::new(NetConfig::new());
fn config() -> NetConfig {
    let mut cfg = NetConfig::new();
    cfg.ip = Ipv4Addr([192, 168, 0, 2]);
    cfg.mac = MacAddr([2, 3, 4, 5, 6, 7]);
    cfg.mask = Ipv4Addr([255, 255, 255, 0]);
    cfg.ipv6_link_local = Ipv6Addr::from_mac_link_local(&cfg.mac);
    cfg
}
fn physical_generation() -> u64 {
    GENERATION.load(Ordering::SeqCst)
}
fn physical_config_identity() -> (NetConfig, bool, u64) {
    (config(), false, physical_generation())
}
fn poll_rx() {}
fn wait_for_poll_progress() {
    panic!("unexpected neighbor retry")
}
fn record_rx_frame(_: usize) {}
fn record_tx_frame(_: usize) {}

#[test]
fn old_neighbor_payloads_never_submit_to_new_generation() {
    let target = Ipv4Addr([192, 168, 0, 1]);
    arp::request(target);
    assert_eq!(SENT.load(Ordering::SeqCst), 1);
    SWITCH_ON_TRACE.store(true, Ordering::SeqCst);
    arp::request(target);
    assert_eq!(SENT.load(Ordering::SeqCst), 1);

    ndp::send_router_solicitation();
    assert_eq!(SENT.load(Ordering::SeqCst), 2);
    // Switch after the NDP link-layer option and checksum were constructed.
    // The IPv6 header builder must keep the original generation.
    SWITCH_ON_CHECKSUM.store(true, Ordering::SeqCst);
    ndp::send_router_solicitation();
    assert_eq!(SENT.load(Ordering::SeqCst), 2);
    SWITCH_ON_TRACE.store(true, Ordering::SeqCst);
    ndp::send_router_solicitation();
    assert_eq!(SENT.load(Ordering::SeqCst), 2);
    // Neighbor resolution must abort immediately if its solicitation belongs
    // to a previous link. No retry or cache lookup may cross the generation.
    SWITCH_ON_CHECKSUM.store(true, Ordering::SeqCst);
    let target = Ipv6Addr([0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 1]);
    assert!(ndp::resolve(target, 10, physical_generation()).is_none());
    assert_eq!(SENT.load(Ordering::SeqCst), 2);

    // DAD solicitation for our address normally emits an advertisement to
    // all nodes. A switch while building its checksum drops that reply.
    let mut solicitation = [0u8; 24];
    solicitation[0] = 135;
    solicitation[8..24].copy_from_slice(&config().ipv6_link_local.0);
    let packet = ipv6::Ipv6Packet {
        interface: 1,
        src: Ipv6Addr::UNSPECIFIED,
        dst: config().ipv6_link_local.solicited_node_multicast(),
        next_header: 58,
        hop_limit: 255,
        payload: &solicitation,
        payload_len: 24,
    };
    ndp::handle_neighbor_solicitation(&packet);
    assert_eq!(SENT.load(Ordering::SeqCst), 3);
    SWITCH_ON_CHECKSUM.store(true, Ordering::SeqCst);
    ndp::handle_neighbor_solicitation(&packet);
    assert_eq!(SENT.load(Ordering::SeqCst), 3);
}
