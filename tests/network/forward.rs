//! Exercise the real kernel Ethernet, ARP and IPv4 receive paths with
//! a capture-only NIC. This test never transmits on a physical interface.
#![allow(dead_code)]
extern crate alloc;
extern crate self as net;
use std::sync::{
    atomic::{AtomicBool, AtomicU32, Ordering},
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
#[path = "../../kernel/src/net/types.rs"]
mod types;
use types::{Ipv4Addr, MacAddr, NetConfig};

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
        pub fn timer_frequency_hz() -> u32 {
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
    }
}
mod trace {
    pub const DIR_RX: u8 = 0;
    pub const DIR_TX: u8 = 1;
    pub fn record_frame(_: u8, _: &[u8]) {}
}
mod ipv6 {
    pub fn handle_ipv6(_: &[u8]) {}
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
    }
}
mod udp {
    pub fn handle_udp(_: &crate::namespace::NetworkNamespace, _: &crate::ipv4::Ipv4Packet) {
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
fn poll_rx() {
    panic!("blocking ARP resolution")
}
fn wait_for_poll_progress() {
    unreachable!()
}

static SENT: Mutex<Vec<Vec<u8>>> = Mutex::new(Vec::new());
static ENABLED: AtomicBool = AtomicBool::new(false);
static LOCAL: AtomicU32 = AtomicU32::new(0);
static TICKS: AtomicU32 = AtomicU32::new(0);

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
}
