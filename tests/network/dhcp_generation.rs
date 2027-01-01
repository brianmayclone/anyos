//! Host test for DHCP reply routing across link changes.
extern crate alloc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};

#[macro_export]
macro_rules! serial_verbose_println {
    ($($args:tt)*) => {};
}

#[path = "../../kernel/src/net/dhcp.rs"]
mod dhcp;
#[path = "../../kernel/src/net/types.rs"]
mod types;
mod lease {
    pub use crate::times::Times;
}
mod times {
    #[derive(Clone, Copy)]
    pub struct Times;
    impl Times {
        pub fn new(_: Option<u32>, _: Option<u32>, _: Option<u32>) -> Option<Self> {
            None
        }
    }
}
fn uptime_ms() -> u64 {
    0
}
fn next_station(_: u64, _: types::Ipv4Addr) -> Option<types::MacAddr> {
    None
}
static GENERATION: AtomicU64 = AtomicU64::new(1);
static CHANGE_ON_REQUEST: AtomicBool = AtomicBool::new(false);
static CLOCK: AtomicU32 = AtomicU32::new(0);

mod arch {
    pub mod hal {
        use std::sync::atomic::Ordering;
        pub fn timer_current_ticks() -> u32 {
            crate::CLOCK.fetch_add(1, Ordering::Relaxed)
        }
        pub fn timer_frequency_hz() -> u64 { 1000 }
    }
}
fn physical_generation() -> u64 {
    GENERATION.load(Ordering::Relaxed)
}
fn physical_snapshot() -> (types::MacAddr, u64) {
    (types::MacAddr([2, 1, 2, 3, 4, 5]), physical_generation())
}
/// One adapter. Its generation ends when it changes its role.
mod links {
    use super::types::NetConfig;
    pub fn alive(generation: u64) -> bool {
        super::physical_generation() == generation
    }
    pub fn config(generation: u64) -> Option<NetConfig> {
        alive(generation).then(|| {
            let mut cfg = NetConfig::new();
            cfg.mac = super::physical_snapshot().0;
            cfg
        })
    }
}
fn poll() {}
fn wait_for_poll_progress() {}

mod udp {
    use super::{
        types::{Ipv4Addr, MacAddr},
        *,
    };
    use std::sync::Mutex;
    pub struct Datagram {
        pub src_port: u16,
        pub data: Vec<u8>,
    }
    static QUEUE: Mutex<Vec<Datagram>> = Mutex::new(Vec::new());
    static BOUND: AtomicBool = AtomicBool::new(false);
    /// So many questions still get lost.
    pub static LOST: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    pub fn bind(_: u16) -> bool {
        !BOUND.swap(true, Ordering::Relaxed)
    }
    pub fn unbind(_: u16) {
        QUEUE.lock().unwrap().clear();
        BOUND.store(false, Ordering::Relaxed);
    }
    pub fn send_raw(
        _: Ipv4Addr,
        _: Ipv4Addr,
        _: MacAddr,
        _: u16,
        _: u16,
        request: &[u8],
        generation: u64,
    ) -> bool {
        assert_eq!(generation, physical_generation());
        let request_kind = request[242];
        if LOST.fetch_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_sub(1)).is_ok() {
            return true;
        }
        let mut reply = vec![0; 244];
        reply[0..3].copy_from_slice(&[2, 1, 6]);
        reply[4..8].copy_from_slice(&request[4..8]);
        reply[16..20].copy_from_slice(&[10, 0, 0, 12]);
        reply[28..34].copy_from_slice(&request[28..34]);
        reply[236..240].copy_from_slice(&[99, 130, 83, 99]);
        reply[240..244].copy_from_slice(&[53, 1, if request_kind == 1 { 2 } else { 5 }, 255]);
        let mut wrong = reply.clone();
        wrong[4] ^= 1;
        let mut queue = QUEUE.lock().unwrap();
        queue.push(Datagram {
            src_port: 67,
            data: wrong,
        });
        queue.push(Datagram {
            src_port: 67,
            data: reply,
        });
        if request_kind == 3 && CHANGE_ON_REQUEST.load(Ordering::Relaxed) {
            GENERATION.fetch_add(1, Ordering::Relaxed);
        }
        true
    }
    pub fn recv(_: u16) -> Option<Datagram> {
        let mut queue = QUEUE.lock().unwrap();
        (!queue.is_empty()).then(|| queue.remove(0))
    }
}

#[test]
fn obsolete_ack_cannot_complete_exchange() {
    let result = dhcp::discover(Some(1)).unwrap();
    assert_eq!(result.generation, 1);
    assert_eq!(result.ip.0, [10, 0, 0, 12]);
    CHANGE_ON_REQUEST.store(true, Ordering::Relaxed);
    assert!(dhcp::discover(Some(1)).is_err());
    CHANGE_ON_REQUEST.store(false, Ordering::Relaxed);
    assert!(dhcp::discover(Some(1)).is_err());
    assert_eq!(dhcp::discover(Some(2)).unwrap().generation, 2);
    // A link that has just come up can lose one question, not more.
    udp::LOST.store(1, Ordering::Relaxed);
    assert!(dhcp::discover(Some(2)).is_ok());
    udp::LOST.store(2, Ordering::Relaxed);
    assert!(dhcp::discover(Some(2)).is_err());
}
