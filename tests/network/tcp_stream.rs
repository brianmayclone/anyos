//! Exercise the real anyOS transmit queue without a NIC or wall-clock delays.
//! The recording transport controls exactly when the peer ACKs each segment.
#![allow(dead_code)]
extern crate alloc;
use std::sync::{
    atomic::{AtomicU32, AtomicU64, Ordering},
    Mutex, MutexGuard,
};
#[path = "../../kernel/src/task/launch.rs"]
pub mod launch;
#[path = "../../kernel/src/net/checksum.rs"]
pub mod checksum;
#[path = "../../kernel/src/net/tcp/sack.rs"]
mod sack;
#[path = "../../kernel/src/net/tcp/stream.rs"]
mod stream;
#[path = "../../kernel/src/net/tcp/tcb.rs"]
mod tcb;
#[path = "../../kernel/src/net/types.rs"]
pub mod types;
use tcb::*;

/// Nobody sleeps in these tests.
mod ipc {
    pub mod watch {
        pub enum Source {
            Tcp(#[allow(dead_code)] u32),
        }
        pub fn notify(_: Source) {}
    }
}
static CLOCK: AtomicU32 = AtomicU32::new(0);
mod arch {
    pub mod hal {
        pub fn timer_frequency_hz() -> u64 {
            1000
        }
        pub fn timer_current_ticks() -> u32 {
            crate::CLOCK.load(crate::Ordering::Relaxed)
        }
    }
}
mod task {
    pub use crate::launch;
    pub mod linux_identity {
        pub fn takes_connection(listener: u16, opener: u16) -> bool {
            listener == opener
        }
    }
    pub mod scheduler {
        pub fn process_leader_tid() -> u32 {
            1
        }
        pub fn current_thread_uid() -> u16 {
            0
        }
        pub fn try_wake_thread(_: u32) -> bool {
            true
        }
    }
}
mod util {
    pub fn is_seq_gt(a: u32, b: u32) -> bool {
        (a.wrapping_sub(b) as i32) > 0
    }
    pub fn is_seq_gte(a: u32, b: u32) -> bool {
        a == b || is_seq_gt(a, b)
    }
    pub fn is_seq_lte(a: u32, b: u32) -> bool {
        a == b || !is_seq_gt(a, b)
    }
    pub fn remove_slot_hash(_: &crate::net::namespace::NetworkNamespace, _: &[Option<crate::Tcb>], _: usize) {}
}
mod net {
    pub mod namespace {
        pub struct NetworkNamespace {
            pub(crate) tcp: &'static crate::Connections,
            pub(crate) retransmits: crate::AtomicU64,
        }
        pub fn current() -> &'static NetworkNamespace {
            static INITIAL: NetworkNamespace = NetworkNamespace { tcp: &crate::TCP_CONNECTIONS, retransmits: crate::AtomicU64::new(0) };
            &INITIAL
        }
    }
    pub use crate::{checksum, types};
    pub mod large {
        pub const MOST: usize = 65535 - 60;
        /// The recording transport has no adapter that cuts bursts.
        pub fn supported(_: &super::namespace::NetworkNamespace) -> bool {
            false
        }
    }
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
    pub fn send_burst(
        _: &crate::net::namespace::NetworkNamespace,
        _: (types::IpAddr, u16, types::IpAddr, u16),
        _: u32,
        _: u32,
        _: u16,
        _: &[u8],
        _: usize,
    ) -> bool {
        unreachable!("only for adapters that cut bursts")
    }
    pub fn checksum_and_send(
        _: &crate::net::namespace::NetworkNamespace,
        _: types::Ipv4Addr,
        _: types::Ipv4Addr,
        segment: &mut [u8],
        flags: u8,
    ) -> bool {
        emit(false, u32::from_be_bytes(segment[4..8].try_into().unwrap()), flags, &[])
    }
    pub fn checksum_and_send_v6(
        _: &crate::net::namespace::NetworkNamespace,
        _: types::Ipv6Addr,
        _: types::Ipv6Addr,
        segment: &mut [u8],
        flags: u8,
    ) -> bool {
        emit(true, u32::from_be_bytes(segment[4..8].try_into().unwrap()), flags, &[])
    }
    pub fn send_segment(
        _: &crate::net::namespace::NetworkNamespace,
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
        _: &crate::net::namespace::NetworkNamespace,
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
fn listener_skips_half_open_reset_and_already_accepted_children() {
    let mut child = Tcb::new(types::Ipv4Addr::ZERO, 1, types::Ipv4Addr::ZERO, 2);
    child.parent_listener = Some(42);
    child.state = TcpState::SynReceived;
    assert!(!child.pending_accept(42, false));
    child.state = TcpState::Established;
    assert!(child.pending_accept(42, false));
    assert!(!child.pending_accept(43, false));
    assert!(!child.pending_accept(42, true));
    child.accepted = true;
    assert!(!child.pending_accept(42, false));
    child.accepted = false;
    child.state = TcpState::CloseWait;
    assert!(child.pending_accept(42, false));
    child.reset_received = true;
    child.state = TcpState::Closed;
    assert!(!child.pending_accept(42, false));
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
    assert!(stream::configure(
        0,
        42,
        stream::Options {
            no_delay: true,
            ..Default::default()
        }
    ));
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
    assert!(stream::configure(
        0,
        42,
        stream::Options {
            no_delay: true,
            ..Default::default()
        }
    ));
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
fn closed_writer_waits_for_peer_fin_but_a_live_half_close_never_expires() {
    let _g = setup(4096);
    mutate(|t| {
        let start = u32::MAX - 300;
        t.state = TcpState::FinWait2;
        t.owner_tid = 123;
        assert!(!t.close_expired(start.wrapping_add(120_000), 1000));
        t.detach_after_fin_ack(start);
        assert_eq!(t.owner_tid, 0);
        assert_eq!(t.recv_buf.capacity(), 0);
        assert!(!t.close_expired(start.wrapping_add(59_999), 1000));
        assert!(t.close_expired(start.wrapping_add(60_000), 1000));
        assert!(t.close_expired(start.wrapping_add(6_000), 100));
        t.state = TcpState::TimeWait;
        t.time_wait_start = start.wrapping_add(59_999);
        assert!(!t.close_expired(t.time_wait_start.wrapping_add(1), 1000));
        assert!(t.close_expired(t.time_wait_start.wrapping_add(TIME_WAIT_TICKS), 1000));
        t.detached_at = None;
        assert!(!t.close_expired(t.time_wait_start.wrapping_add(TIME_WAIT_TICKS), 1000));
    });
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

fn tick(time: u32) {
    CLOCK.store(time, Ordering::Relaxed);
    stream::tick(net::namespace::current(), 0, 42);
}

#[test]
fn keepalive_interval_activity_and_expiry() {
    let _g = setup(4096);
    let options = stream::Options {
        keepalive: true,
        ..Default::default()
    };
    assert!(stream::configure(0, 42, options));
    tick(7_199_999);
    assert!(sent().is_empty());
    tick(7_200_000);
    assert_eq!(WIRE.lock().unwrap()[0], (false, u32::MAX, ACK, vec![]));
    tick(7_274_999);
    assert_eq!(sent().len(), 1);
    tick(7_275_000);
    assert_eq!(sent().len(), 2);
    mutate(|t| stream::peer_activity(t, 7_275_000));
    tick(7_350_000);
    assert_eq!(sent().len(), 2);
    for n in 0..9 {
        tick(14_475_000 + 75_000 * n);
    }
    assert_eq!(sent().len(), 11);
    assert!(!stream::timed_out(0, 42, false));
    tick(14_475_000 + 75_000 * 9);
    assert!(stream::timed_out(0, 42, false));
    assert_eq!(WIRE.lock().unwrap().last().unwrap().2, RST | ACK);
}

#[test]
fn configured_keepalive_controls_real_probe_schedule() {
    let _g = setup(4096);
    let options = stream::Options {
        keep_idle_secs: 3,
        keep_interval_secs: 2,
        keep_count: 2,
        ..Default::default()
    };
    assert!(stream::configure(0, 42, options));
    tick(5000);
    assert!(sent().is_empty());
    assert!(stream::configure(0, 42, stream::Options { keepalive: true, ..options }));
    tick(7999);
    assert!(sent().is_empty());
    tick(8000);
    assert_eq!(WIRE.lock().unwrap()[0], (false, u32::MAX, ACK, vec![]));
    tick(9999);
    assert_eq!(sent().len(), 1);
    tick(10000);
    assert_eq!(sent().len(), 2);
    tick(11999);
    assert!(!stream::timed_out(0, 42, false));
    tick(12000);
    assert!(stream::timed_out(0, 42, false));
    assert_eq!(WIRE.lock().unwrap().last().unwrap().2, RST | ACK);
}

#[test]
fn timeout_counts_outstanding_progress_not_idle_time_or_duplicate_acks() {
    let _g = setup(0);
    let options = stream::Options {
        user_timeout_ms: 100,
        ..Default::default()
    };
    assert!(stream::configure(0, 42, options));
    tick(5000);
    assert!(!stream::timed_out(0, 42, false));
    put(b"held");
    tick(5099);
    mutate(|t| stream::peer_activity(t, 5099));
    assert!(!stream::timed_out(0, 42, false));
    tick(5100);
    assert!(stream::timed_out(0, 42, false));
    assert!(stream::timed_out(0, 42, true));
    assert!(!stream::timed_out(0, 42, true));
    mutate(|t| {
        assert_eq!(t.state, TcpState::Closed);
        assert!(t.send_buf.is_empty())
    });
}

#[test]
fn partial_ack_restarts_deadline_across_tick_rollover() {
    let _g = setup(100);
    tick(u32::MAX - 100);
    assert!(stream::configure(
        0,
        42,
        stream::Options {
            user_timeout_ms: 200,
            ..Default::default()
        }
    ));
    put(b"abcd");
    tick(10);
    ack(2);
    tick(209);
    assert!(!stream::timed_out(0, 42, false));
    tick(210);
    assert!(stream::timed_out(0, 42, false));
}

#[test]
fn keepalive_disabled_and_user_timeout_never_probe_healthy_idle_socket() {
    let _g = setup(100);
    assert!(stream::configure(
        0,
        42,
        stream::Options {
            keepalive: true,
            user_timeout_ms: 50,
            ..Default::default()
        }
    ));
    tick(5_000_000);
    assert!(sent().is_empty());
    assert!(stream::configure(0, 42, Default::default()));
    tick(30_000_000);
    assert!(sent().is_empty());
    assert!(!stream::timed_out(0, 42, false));
}

#[test]
fn burst_coalescing_and_nodelay_preserve_the_same_stream() {
    for no_delay in [false, true] {
        let _guard = setup(4096);
        assert!(stream::configure(
            0,
            42,
            stream::Options {
                no_delay,
                ..Default::default()
            }
        ));
        let bytes: Vec<u8> = (0..512).map(|i| i as u8).collect();
        for byte in &bytes {
            put(core::slice::from_ref(byte));
        }
        assert_eq!(sent().len(), if no_delay { 512 } else { 1 });
        ack(1);
        assert_eq!(sent().len(), if no_delay { 512 } else { 2 });
        assert_eq!(sent().concat(), bytes);
        ack(512);
        mutate(|t| assert!(t.send_buf.is_empty()));
    }
}

#[test]
fn ipv4_loopback_bursts_obey_window_and_preserve_the_tail() {
    let _guard = setup((LOOPBACK_PAYLOAD + 100) as u32);
    mutate(|t| t.remote_ip = types::Ipv4Addr([127, 0, 0, 1]));
    let data: Vec<_> = (0..2 * LOOPBACK_PAYLOAD).map(|i| (i % 251) as u8).collect();
    put(&data);
    assert_eq!(sent().iter().map(Vec::len).collect::<Vec<_>>(), [LOOPBACK_PAYLOAD, 100]);
    assert_eq!(sent().concat(), data[..LOOPBACK_PAYLOAD + 100]);
    ack((LOOPBACK_PAYLOAD + 100) as u32);
    assert_eq!(sent().concat(), data);
    ack(data.len() as u32);
    mutate(|t| assert!(t.send_buf.is_empty()));
}

#[test]
fn non_loopback_and_ipv6_keep_physical_segment_sizes() {
    for ipv6 in [false, true] {
        let _guard = setup(65535);
        mutate(|t| {
            t.remote_ip = types::Ipv4Addr([if ipv6 { 127 } else { 10 }, 0, 0, 1]);
            t.is_ipv6 = ipv6;
        });
        put(&[7; 4 * MSS]);
        assert_eq!(sent()[0].len(), if ipv6 { MSS_V6 } else { MSS });
        assert_eq!(sent().concat(), [7; 4 * MSS]);
    }
}

#[test]
fn tcp_checksum_matches_word_sum_for_unaligned_and_odd_payloads() {
    let data: Vec<_> = (0..65540).map(|i| (i * 17 + 1) as u8).collect();
    for offset in 0..4 {
        for len in (0..128).chain([1459, 1460, 1461, LOOPBACK_PAYLOAD, 65535]) {
            let bytes = &data[offset..offset + len];
            for pseudo in [0u32, 0xffff, 0x1fffe, u32::MAX] {
                let mut sum = u64::from(pseudo);
                for pair in bytes.chunks(2) {
                    sum += (u64::from(pair[0]) << 8) | u64::from(*pair.get(1).unwrap_or(&0));
                }
                while sum > 65535 {
                    sum = (sum >> 16) + (sum & 65535);
                }
                assert_eq!(tcp_checksum(pseudo, bytes), !(sum as u16));
            }
        }
    }
}
