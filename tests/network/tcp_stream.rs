//! Exercise the real anyOS transmit queue without a NIC or wall-clock delays.
//! The recording transport controls exactly when the peer ACKs each segment.
#![allow(dead_code)]
extern crate alloc;
use std::sync::{
    atomic::{AtomicU32, Ordering},
    Mutex, MutexGuard,
};
#[path = "../../kernel/src/net/checksum.rs"]
pub mod checksum;
#[path = "../../kernel/src/net/tcp/stream.rs"]
mod stream;
#[path = "../../kernel/src/net/tcp/tcb.rs"]
mod tcb;
#[path = "../../kernel/src/net/types.rs"]
pub mod types;
use tcb::*;

static CLOCK: AtomicU32 = AtomicU32::new(0);
mod arch {
    pub mod hal {
        pub fn timer_current_ticks() -> u32 {
            crate::CLOCK.load(crate::Ordering::Relaxed)
        }
    }
}
mod net {
    pub use crate::{checksum, types};
    pub mod ipv4 {
        pub const PROTO_TCP: u8 = 6;
        pub struct Ipv4Packet<'a> {
            pub src: super::types::Ipv4Addr,
            pub dst: super::types::Ipv4Addr,
            pub payload: &'a [u8],
        }
    }
    pub mod ipv6 {
        pub const PROTO_TCP: u8 = 6;
        pub struct Ipv6Packet<'a> {
            pub src: super::types::Ipv6Addr,
            pub dst: super::types::Ipv6Addr,
            pub payload: &'a [u8],
        }
    }
    pub fn poll() {}
    pub fn wait_for_poll_progress() {
        crate::CLOCK.fetch_add(1, crate::Ordering::Relaxed);
    }
}
struct Connections(Mutex<Option<Vec<Option<Tcb>>>>);
impl Connections {
    fn lock(&self) -> MutexGuard<'_, Option<Vec<Option<Tcb>>>> {
        self.0
            .try_lock()
            .expect("NIC or reentrant input held TCP lock")
    }
}
static TCP_CONNECTIONS: Connections = Connections(Mutex::new(None));
static WIRE: Mutex<Vec<(bool, u32, u8, Vec<u8>)>> = Mutex::new(Vec::new());
static SERIAL: Mutex<()> = Mutex::new(());
mod send {
    use super::*;
    fn emit(v6: bool, seq: u32, flags: u8, data: &[u8]) -> bool {
        drop(TCP_CONNECTIONS.lock());
        WIRE.lock().unwrap().push((v6, seq, flags, data.to_vec()));
        true
    }
    pub fn send_segment(
        _: types::Ipv4Addr,
        _: u16,
        _: types::Ipv4Addr,
        _: u16,
        seq: u32,
        _: u32,
        flags: u8,
        _: u16,
        data: &[u8],
    ) -> bool {
        emit(false, seq, flags, data)
    }
    pub fn send_segment_v6(
        _: types::Ipv6Addr,
        _: u16,
        _: types::Ipv6Addr,
        _: u16,
        seq: u32,
        _: u32,
        flags: u8,
        _: u16,
        data: &[u8],
    ) -> bool {
        emit(true, seq, flags, data)
    }
}

fn setup(wnd: u32) -> MutexGuard<'static, ()> {
    let guard = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    CLOCK.store(0, Ordering::Relaxed);
    let mut t = Tcb::new(types::Ipv4Addr::ZERO, 1, types::Ipv4Addr::ZERO, 2);
    t.state = TcpState::Established;
    t.snd_wnd = wnd;
    *TCP_CONNECTIONS.lock() = Some(vec![Some(t)]);
    WIRE.lock().unwrap().clear();
    assert!(stream::configure(0, 42, Default::default()));
    guard
}
fn mutate(f: impl FnOnce(&mut Tcb)) {
    f(TCP_CONNECTIONS.lock().as_mut().unwrap()[0]
        .as_mut()
        .unwrap());
}
fn ack(next: u32) {
    mutate(|t| stream::acknowledge(t, next, arch::hal::timer_current_ticks()));
    stream::pump(0, 42);
}
fn put(data: &[u8]) {
    assert_eq!(stream::write(0, 42, data, 0), Ok(data.len()));
}
fn sent() -> Vec<Vec<u8>> {
    WIRE.lock().unwrap().iter().map(|s| s.3.clone()).collect()
}

#[test]
fn nagle_coalesces_until_ack_and_nodelay_flushes_now() {
    let _g = setup(4096);
    put(b"a");
    put(b"b");
    put(b"c");
    assert_eq!(sent(), [b"a"]);
    ack(1);
    assert_eq!(sent()[1], b"bc");
    put(b"d");
    assert_eq!(sent().len(), 2);
    assert!(stream::configure(0, 42, stream::Options { no_delay: true }));
    stream::pump(0, 42);
    put(b"e");
    assert_eq!(sent()[2..], [b"d", b"e"]);
    assert!(stream::configure(0, 42, Default::default()));
    put(b"f");
    assert_eq!(sent().len(), 4);
    ack(5);
    assert_eq!(sent()[4], b"f");
}

#[test]
fn full_mss_passes_and_partial_ack_keeps_untransmitted_tail() {
    let _g = setup(8192);
    mutate(|t| {
        t.snd_una = u32::MAX - 2;
        t.snd_nxt = t.snd_una;
    });
    put(b"abc");
    put(&[7; MSS]);
    put(b"def");
    assert_eq!(sent().len(), 2);
    ack(u32::MAX);
    assert_eq!(sent().len(), 2);
    mutate(|t| assert_eq!(t.send_buf.len(), MSS + 4));
    ack(0);
    assert_eq!(sent()[2], b"def");
    ack(50000);
    mutate(|t| assert_eq!(t.send_buf.len(), MSS + 3));
}

#[test]
fn zero_window_probe_and_reopening_respect_flow_control() {
    let _g = setup(0);
    assert!(stream::configure(0, 42, stream::Options { no_delay: true }));
    put(b"abcd");
    assert!(sent().is_empty());
    CLOCK.store(RETRANSMIT_TICKS, Ordering::Relaxed);
    stream::pump(0, 42);
    stream::pump(0, 42);
    assert_eq!(sent(), [b"a"]);
    mutate(|t| t.snd_wnd = 2);
    ack(1);
    assert_eq!(sent()[1], b"bc");
    ack(3);
    assert_eq!(sent()[2], b"d");
}

#[test]
fn bounded_partial_writes_timeout_and_slot_reuse() {
    let _g = setup(0);
    assert_eq!(
        stream::write(0, 42, &vec![1; MAX_SEND_BUF + 1], 0),
        Ok(MAX_SEND_BUF)
    );
    assert_eq!(stream::writable(0, 42), Ok(false));
    assert_eq!(
        stream::write(0, 42, b"x", 0),
        Err(stream::SendError::WouldBlock)
    );
    assert_eq!(
        stream::write(0, 42, b"x", 7),
        Err(stream::SendError::WouldBlock)
    );
    assert_eq!(CLOCK.load(Ordering::Relaxed), 7);
    assert_eq!(
        stream::write(0, 43, b"z", 0),
        Err(stream::SendError::Closed)
    );
    assert!(!stream::configure(0, 43, Default::default()));
    mutate(|t| assert_eq!(t.send_buf.len(), MAX_SEND_BUF));
}

#[test]
fn shutdown_forces_short_tail_and_defers_fin_until_ack() {
    let _g = setup(100);
    put(b"a");
    put(b"b");
    assert!(stream::shutdown(0, 42));
    assert_eq!(sent(), [b"a", b"b"]);
    assert_eq!(
        stream::write(0, 42, b"c", 0),
        Err(stream::SendError::Closed)
    );
    ack(1);
    assert_eq!(sent().len(), 2);
    ack(2);
    let wire = WIRE.lock().unwrap();
    assert_eq!(wire[2], (false, 2, FIN | ACK, vec![]));
}

#[test]
fn ipv6_payload_mtu_and_wrapped_deque_are_preserved() {
    let _g = setup(8192);
    mutate(|t| {
        t.is_ipv6 = true;
        t.send_buf.reserve(2048);
        let prefix = t.send_buf.capacity() - 16;
        t.send_buf.resize(prefix + 1, 0x55);
        t.send_buf.drain(..prefix);
    });
    let bytes: Vec<_> = (0..2900).map(|i| i as u8).collect();
    put(&bytes);
    assert!(WIRE
        .lock()
        .unwrap()
        .iter()
        .all(|(ipv6, _, _, data)| *ipv6 && data.len() <= 1440));
    assert_eq!(sent().concat(), [&[0x55], bytes.as_slice()].concat());
}
