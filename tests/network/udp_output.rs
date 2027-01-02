//! rustc --edition=2021 --test tests/network/udp_output.rs -o /tmp/udp_output && /tmp/udp_output
//! Exercise the real receive queue with verbose serial output and a model of IRQ masking.
#![allow(dead_code)]
extern crate alloc;
extern crate self as net;

use std::cell::Cell;
use types::{IpAddr, Ipv4Addr};

#[path = "../../kernel/src/net/checksum.rs"]
mod checksum;
#[path = "../../kernel/src/net/types.rs"]
mod types;
#[path = "../../kernel/src/net/udp_audience.rs"]
mod udp_audience;
#[path = "../../kernel/src/net/udp.rs"]
mod udp;

thread_local! {
    static IRQ: Cell<bool> = const { Cell::new(true) };
    static VERBOSE: Cell<bool> = const { Cell::new(false) };
    static IRQ_READS: Cell<usize> = const { Cell::new(0) };
    static LINES: Cell<usize> = const { Cell::new(0) };
    static NOTICES: Cell<usize> = const { Cell::new(0) };
}

#[macro_export]
macro_rules! serial_verbose_println {
    ($($arg:tt)*) => {{
        if $crate::drivers::serial::is_verbose() {
            $crate::serial_println!($($arg)*);
        }
    }};
}

mod drivers {
    pub mod serial {
        pub fn is_verbose() -> bool { crate::VERBOSE.get() }
    }
}

#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => {{
        assert!($crate::namespace::INITIAL.udp.0.try_lock().is_ok());
        let _ = format_args!($($arg)*);
        $crate::LINES.set($crate::LINES.get() + 1);
    }};
}

mod arch {
    pub mod hal {
        pub fn interrupts_enabled() -> bool {
            crate::IRQ_READS.set(crate::IRQ_READS.get() + 1);
            crate::IRQ.get()
        }
        pub fn timer_current_ticks() -> u32 { unreachable!() }
    }
}

mod task {
    pub mod scheduler {
        pub fn current_tid() -> u32 { 42 }
        pub fn current_thread_uid() -> u16 { 1 }
        pub fn listens_only_locally() -> bool { false }
    }
    pub mod linux_identity {
        pub fn takes_connection(a: u16, b: u16) -> bool { a == b }
    }
}

mod ipc {
    pub mod watch {
        pub enum Source { Udp(u16) }
        pub fn notify(Source::Udp(port): Source) {
            assert_eq!(port, 5000);
            assert!(crate::namespace::INITIAL.udp.0.try_lock().is_ok());
            crate::NOTICES.set(crate::NOTICES.get() + 1);
        }
    }
}

mod namespace {
    use std::{collections::BTreeMap, sync::{atomic::AtomicU32, Mutex, MutexGuard}};

    pub struct Table(pub Mutex<Option<BTreeMap<u16, crate::udp::PortConfig>>>);
    impl Table {
        pub fn lock(&self) -> MutexGuard<'_, Option<BTreeMap<u16, crate::udp::PortConfig>>> {
            self.0.try_lock().unwrap()
        }
    }
    pub struct NetworkNamespace {
        pub udp: Table,
        pub next_udp: AtomicU32,
    }
    impl NetworkNamespace {
        pub fn config(&self) -> crate::types::NetConfig { unreachable!() }
    }
    pub static INITIAL: NetworkNamespace = NetworkNamespace {
        udp: Table(Mutex::new(None)),
        next_udp: AtomicU32::new(0),
    };
    pub fn current() -> &'static NetworkNamespace { &INITIAL }
    pub fn for_each(f: impl Fn(&NetworkNamespace)) { f(current()) }
}

mod ipv4 {
    use crate::{namespace::NetworkNamespace, types::{Ipv4Addr, MacAddr}};
    pub const PROTO_UDP: u8 = 17;
    pub struct Ipv4Packet<'a> {
        pub src: Ipv4Addr,
        pub payload: &'a [u8],
    }
    pub fn send_ipv4_in(_: &NetworkNamespace, _: Ipv4Addr, _: u8, _: &[u8]) -> bool { unreachable!() }
    pub fn send_ipv4_raw_generation(_: Ipv4Addr, _: Ipv4Addr, _: MacAddr, _: u8, _: &[u8], _: u64) -> bool {
        unreachable!()
    }
}

mod ipv6 {
    use crate::{namespace::NetworkNamespace, types::Ipv6Addr};
    pub const PROTO_UDP: u8 = 17;
    pub struct Ipv6Packet<'a> {
        pub src: Ipv6Addr,
        pub dst: Ipv6Addr,
        pub interface: u32,
        pub payload: &'a [u8],
    }
    pub fn send_ipv6_hop(_: &NetworkNamespace, _: Ipv6Addr, _: u8, _: &[u8], _: u8) -> bool { unreachable!() }
}

fn poll() { unreachable!() }
fn wait_for_poll_progress() { unreachable!() }

#[test]
fn masked_receive_keeps_delivery_and_skips_serial_output() {
    udp::init();
    assert!(udp::bind(5000));
    let packet = ipv4::Ipv4Packet {
        src: Ipv4Addr([192, 0, 2, 1]),
        payload: &[0, 53, 0x13, 0x88, 0, 10, 0, 0, 7, 9],
    };
    let cases = [(false, true), (true, false), (true, true), (false, false)];
    for (n, (verbose, enabled)) in cases.into_iter().enumerate() {
        // An outer spinlock leaves interrupts masked across handle_udp.
        IRQ.set(enabled);
        VERBOSE.set(verbose);
        IRQ_READS.set(0);
        let before = LINES.get();
        udp::handle_udp(namespace::current(), &packet, false);
        assert_eq!(IRQ.get(), enabled);
        assert_eq!(NOTICES.get(), n + 1);
        assert_eq!(udp::readiness(5000), (true, (n + 1) as u64));
        let got = udp::recv(5000).unwrap();
        assert_eq!(got.src_ip, IpAddr::V4(packet.src));
        assert_eq!(got.src_port, 53);
        assert_eq!(got.data, [7, 9]);
        assert!(udp::recv(5000).is_none());
        assert_eq!(LINES.get() - before, usize::from(verbose && enabled), "verbose={verbose} IRQ enabled={enabled}");
        if !verbose {
            assert_eq!(IRQ_READS.get(), 0);
        }
    }
}
