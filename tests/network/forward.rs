//! Exercise the real kernel Ethernet, ARP and IPv4 receive paths with
//! a capture-only NIC. This test never transmits on a physical interface.
#![allow(dead_code)]
extern crate alloc;

type Settings = [types::Ipv4Addr; 4];
mod lease {
    pub fn forget(_: super::types::MacAddr) {}
}
mod health {
    use core::sync::atomic::AtomicU32;
    pub static NOT_SENT: AtomicU32 = AtomicU32::new(0);
}

extern crate self as net;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering},
    Mutex,
};
#[path = "../../kernel/src/net/arp.rs"]
mod arp;
#[path = "../../kernel/src/net/checksum.rs"]
mod checksum;
#[path = "../../kernel/src/net/ethernet.rs"]
mod ethernet;
#[path = "../../kernel/src/net/forward.rs"]
mod forward;
#[path = "../../kernel/src/net/ipv4.rs"]
mod ipv4;
#[path = "../../kernel/src/net/links.rs"]
mod links;
mod interfaces {
    use crate::types::Ipv4Addr;
    pub struct IfaceConfig {
        pub address: Ipv4Addr,
        pub netmask: Ipv4Addr,
        pub gateway: Ipv4Addr,
        pub dns: Ipv4Addr,
    }
}
#[path = "../../kernel/src/net/ndp.rs"]
mod ndp;
#[path = "../../kernel/src/net/types.rs"]
mod types;
use types::{Ipv4Addr, Ipv6Addr, MacAddr, NetConfig};

#[macro_export]
macro_rules! serial_verbose_println {
    ($($arg:tt)*) => {};
}
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(v: T) -> Self {
                Self(std::sync::Mutex::new(v))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}
mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 {
            crate::TICKS.load(std::sync::atomic::Ordering::Relaxed)
        }
        pub fn timer_frequency_hz() -> u64 {
            100
        }
    }
}
mod drivers {
    pub mod network {
        pub fn transmit(bytes: &[u8]) -> bool {
            crate::SENT.lock().unwrap().push(bytes.to_vec());
            true
        }
        pub fn transmit_from(_: [u8; 6], _: &[u8]) -> bool {
            unreachable!("only the preferred adapter exists here")
        }
        pub fn transmit_generation(bytes: &[u8], generation: u64) -> bool {
            generation == crate::physical_generation() && transmit(bytes)
        }
    }
}
mod trace {
    pub const DIR_RX: u8 = 0;
    pub const DIR_TX: u8 = 1;
    pub fn record_frame(_: u8, _: &[u8]) {}
}
mod ipv6 {
    use crate::types::Ipv6Addr;
    pub struct Ipv6Packet<'a> {
        pub src: Ipv6Addr,
        pub payload: &'a [u8],
    }
    pub fn handle_ipv6(_: &[u8]) {}
    pub fn send_ndp_from(_: Ipv6Addr, _: Ipv6Addr, _: &[u8], generation: u64) -> bool {
        generation == crate::physical_generation()
    }
}
mod icmpv6 {
    use crate::types::Ipv6Addr;
    pub const ICMPV6_ROUTER_SOLICITATION: u8 = 133;
    pub const ICMPV6_NEIGHBOR_SOLICITATION: u8 = 135;
    pub const ICMPV6_NEIGHBOR_ADVERTISEMENT: u8 = 136;
    pub fn compute_icmpv6_checksum(_: &mut [u8], _: &Ipv6Addr, _: &Ipv6Addr) {}
}
mod namespace {
    use super::*;
    pub struct NetworkNamespace;
    pub static INITIAL: NetworkNamespace = NetworkNamespace;
    impl NetworkNamespace {
        pub fn id(&self) -> u32 {
            0
        }
        pub fn config(&self) -> NetConfig {
            super::config()
        }
        pub fn ipv4_forwarding(&self) -> bool {
            ENABLED.load(Ordering::Acquire)
        }
        pub fn loopback_up(&self) -> bool {
            true
        }
    }
}
mod udp {
    pub fn handle_udp(_: &crate::namespace::NetworkNamespace, _: &crate::ipv4::Ipv4Packet, _: bool) {
        crate::LOCAL.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    }
}
mod tcp {
    pub fn handle_tcp(_: &crate::namespace::NetworkNamespace, _: &crate::ipv4::Ipv4Packet) {
        unreachable!()
    }
}
mod icmp {
    pub fn handle_icmp(_: &crate::namespace::NetworkNamespace, _: &crate::ipv4::Ipv4Packet) {
        unreachable!()
    }
}
fn record_rx_frame(_: usize) {}
fn record_tx_frame(_: usize) {}
fn physical_generation() -> u64 {
    GENERATION.load(Ordering::Acquire)
}
fn physical_config_identity() -> (NetConfig, bool, u64) {
    (config(), false, physical_generation())
}
fn poll_rx() {
    assert!(
        SWITCH_ON_POLL.swap(false, Ordering::AcqRel),
        "unexpected blocking neighbor resolution"
    );
    GENERATION.fetch_add(1, Ordering::Release);
    arp::insert(ip(8), DST);
    ndp::insert(NDP_TARGET, DST);
}
fn wait_for_poll_progress() {
    unreachable!()
}

static SENT: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
static ENABLED: AtomicBool = AtomicBool::new(false);
static LOCAL: AtomicU32 = AtomicU32::new(0);
static TICKS: AtomicU32 = AtomicU32::new(0);
static GENERATION: AtomicU64 = AtomicU64::new(1);
static SWITCH_ON_POLL: AtomicBool = AtomicBool::new(false);
static NET_CONFIG: sync::spinlock::Spinlock<NetConfig> =
    sync::spinlock::Spinlock::new(NetConfig::new());
const NDP_TARGET: Ipv6Addr = Ipv6Addr([0xfe, 0x80, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 9]);

const OUR: MacAddr = MacAddr([2, 0, 0, 0, 0, 1]);
const SRC: MacAddr = MacAddr([2, 0, 0, 0, 0, 2]);
const DST: MacAddr = MacAddr([2, 0, 0, 0, 0, 3]);
fn ip(octet: u8) -> Ipv4Addr {
    Ipv4Addr([192, 0, 2, octet])
}
fn config() -> NetConfig {
    let mut cfg = NetConfig::new();
    cfg.ip = ip(1);
    cfg.mask = Ipv4Addr([255, 255, 255, 0]);
    cfg.mac = OUR;
    cfg.ipv6_link_local = Ipv6Addr::from_mac_link_local(&OUR);
    cfg.gateway = ip(254);
    cfg
}
fn packet(dst: Ipv4Addr, ttl: u8) -> Vec<u8> {
    let mut p = vec![0; 28];
    p[0] = 0x45;
    p[3] = 28;
    p[8] = ttl;
    p[9] = 17;
    p[12..16].copy_from_slice(&ip(2).0);
    p[16..20].copy_from_slice(&dst.0);
    p[20..].copy_from_slice(&[0x12, 0x34, 0x56, 0x78, 0, 8, 0, 0]);
    let sum = checksum::internet_checksum(&p[..20]);
    p[10..12].copy_from_slice(&sum.to_be_bytes());
    ethernet::build_frame(OUR, SRC, ethernet::ETHERTYPE_IPV4, &p)
}
fn take() -> Vec<Vec<u8>> {
    std::mem::take(&mut *SENT.lock().unwrap())
}

#[test]
fn transit() {
    arp::init();
    let data = packet(ip(3), 64);
    ethernet::handle_frame(&data);
    assert!(take().is_empty());
    assert_eq!(LOCAL.load(Ordering::Relaxed), 0);
    ENABLED.store(true, Ordering::Release);
    ethernet::handle_frame(&data);
    let query = take();
    assert_eq!(query.len(), 1);
    assert_eq!(
        ethernet::parse(&query[0]).unwrap().ethertype,
        ethernet::ETHERTYPE_ARP
    );
    arp::insert(ip(3), DST);
    let frames = take();
    assert_eq!(frames.len(), 1);
    let frame = ethernet::parse(&frames[0]).unwrap();
    assert_eq!(frame.src, OUR);
    assert_eq!(frame.dst, DST);
    let forwarded = ipv4::parse(frame.payload).unwrap();
    assert_eq!(forwarded.ttl, 63);
    assert_eq!(forwarded.src, ip(2));
    assert_eq!(forwarded.dst, ip(3));
    assert_eq!(forwarded.payload, &data[34..42]);
    arp::insert(config().gateway, DST);
    ethernet::handle_frame(&packet(Ipv4Addr([198, 51, 100, 1]), 2));
    assert_eq!(take().len(), 1);
    ethernet::handle_frame(&packet(ip(3), 1));
    let errors = take();
    let reply = ipv4::parse(ethernet::parse(&errors[0]).unwrap().payload).unwrap();
    assert_eq!((reply.src, reply.dst, reply.protocol), (ip(1), ip(2), 1));
    assert_eq!(&reply.payload[..2], &[11, 0]);
    assert_eq!(checksum::internet_checksum(reply.payload), 0);
    for dest in [
        ip(1),
        ip(255),
        Ipv4Addr::BROADCAST,
        Ipv4Addr([224, 0, 0, 1]),
    ] {
        ethernet::handle_frame(&packet(dest, 64));
    }
    assert_eq!(LOCAL.load(Ordering::Relaxed), 4);
    let mut other = data.clone();
    other[..6].fill(0xff);
    ethernet::handle_frame(&other);
    let mut corrupt = data.clone();
    corrupt[22] ^= 1;
    ethernet::handle_frame(&corrupt);
    ethernet::handle_frame(&packet(Ipv4Addr([127, 0, 0, 1]), 2));
    assert!(take().is_empty());
    ethernet::handle_frame(&packet(ip(4), 64));
    assert_eq!(take().len(), 1);
    TICKS.store(500, Ordering::Relaxed);
    arp::insert(ip(4), DST);
    assert!(take().is_empty());

    // A reply learned after a link change must not satisfy the old request.
    let old = physical_generation();
    SWITCH_ON_POLL.store(true, Ordering::Release);
    assert!(arp::resolve(ip(8), 100, old).is_none());
    assert_eq!(arp::resolve(ip(8), 100, physical_generation()), Some(DST));
    assert_eq!(take().len(), 1);
    ndp::clear();
    let old = physical_generation();
    SWITCH_ON_POLL.store(true, Ordering::Release);
    assert!(ndp::resolve(NDP_TARGET, 100, old).is_none());
    assert_eq!(
        ndp::resolve(NDP_TARGET, 100, physical_generation()),
        Some(DST)
    );
}
