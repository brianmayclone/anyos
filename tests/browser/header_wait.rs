//! rustc +stable --test tests/browser/header_wait.rs --edition 2021
//! Simulated time and sockets exercise Surf's HTTP and TLS receive paths.
//! The TLS shim calls the installed transport directly, without encryption.
#![allow(dead_code)]
extern crate alloc;
extern crate self as anyos_std;
extern crate self as libtls;
extern crate std as libstd;

use std::cell::Cell;
use std::sync::OnceLock;

#[path = "../../apps/surf/src/page_numbers.rs"]
mod page_numbers;
#[path = "../../apps/surf/src/tls.rs"]
mod tls;

#[derive(Debug, PartialEq)]
enum FetchError {
    Cancelled,
    Disconnected,
    NoResponse,
    Timeout,
}
const RECV_POLL_MS: u32 = 10;
const RECV_BUF_SIZE: usize = 32768;
const MAX_HEADER_SIZE: usize = 16384;
fn find_header_end(data: &[u8]) -> Option<usize> {
    data.windows(4)
        .position(|part| part == b"\r\n\r\n")
        .map(|n| n + 4)
}
#[path = "../../apps/surf/src/http/headers.rs"]
pub(crate) mod headers;
mod http {
    pub(crate) use super::headers;
}

thread_local! {
    static CLOCK: Cell<u32> = const { Cell::new(0) };
    static STOP: Cell<Option<u32>> = const { Cell::new(None) };
    static PARTIAL: Cell<bool> = const { Cell::new(false) };
}

mod sys {
    pub fn uptime_ms() -> u32 {
        super::CLOCK.get()
    }
    pub fn random(_: &mut [u8]) -> u32 {
        unreachable!()
    }
}
mod process {
    pub fn sleep(ms: u32) {
        super::CLOCK.set(super::CLOCK.get().wrapping_add(ms));
        if super::CLOCK.get() >= 125 {
            if let Some(page) = super::STOP.take() {
                super::page_numbers::PAGES.end(page);
            }
        }
    }
}
mod net {
    pub fn tcp_send(_: u32, _: &[u8]) -> u32 {
        unreachable!()
    }
    pub fn tcp_recv_available(sock: u32) -> u32 {
        match sock {
            1 if super::CLOCK.get() >= 25_000 => 4,
            2 if !super::PARTIAL.get() && super::CLOCK.get() >= 59_000 => 1,
            3 if !super::PARTIAL.get() => 1,
            4 => 0xFFFF_FFFE,
            _ => 0,
        }
    }
    pub fn tcp_recv(sock: u32, out: &mut [u8]) -> u32 {
        if sock == 1 {
            out[..4].copy_from_slice(b"\r\n\r\n");
            4
        } else {
            super::PARTIAL.set(true);
            out[0] = b'H';
            1
        }
    }
    pub fn tcp_wait_readable(_: &[u32], ms: u32) -> bool {
        super::process::sleep(ms);
        true
    }
}

type Receive = fn(u32, &mut [u8]) -> i32;
static TRANSPORT: OnceLock<Receive> = OnceLock::new();
fn set_transport(_: fn(u32, &[u8]) -> i32, receive: Receive, _: fn(u32), _: fn(&mut [u8]) -> u32) {
    TRANSPORT.set(receive).unwrap();
}
fn connect(fd: u32, _: &str) -> i32 {
    fd as i32
}
fn recv(fd: u32, buf: &mut [u8]) -> i32 {
    let read = TRANSPORT.get().unwrap();
    let n = read(fd, buf);
    // Model a TLS record that needs another transport read before it
    // produces any plaintext.
    if fd == 3 && n == 1 {
        read(fd, buf)
    } else {
        n
    }
}
const NO_DATA: i32 = -1000;
fn may_be_trusted(_: i32) -> bool {
    unreachable!()
}
fn send(_: u32, _: &[u8]) -> i32 {
    unreachable!()
}
fn recv_record(_: u32, _: &mut [u8]) -> i32 {
    unreachable!()
}
fn last_error(_: u32) -> i32 {
    unreachable!()
}
fn close(_: u32) {
    unreachable!()
}

#[test]
fn shared_deadline_for_plain_and_encrypted_header_reads() {
    // One callback registration for the entire simulated transport.
    tls::connect(1, "local.test");
    for encrypted in [false, true] {
        let read = |fd, page| {
            CLOCK.set(0);
            PARTIAL.set(false);
            headers::read(fd, encrypted.then_some(fd), page, 0)
        };
        assert_eq!(read(1, None).unwrap().1, 4);
        assert_eq!(CLOCK.get(), 25_000);
        assert_eq!(read(2, None), Err(FetchError::Timeout));
        assert!(PARTIAL.get());
        assert_eq!(CLOCK.get(), 60_000);
        let page = page_numbers::PAGES.follow(0);
        STOP.set(Some(page));
        assert_eq!(read(3, Some(page)), Err(FetchError::Cancelled));
        assert!((125..=175).contains(&CLOCK.get()));
        assert_eq!(read(4, None), Err(FetchError::Disconnected));
        assert_eq!(CLOCK.get(), 0);
    }
    // A body read on the same socket must no longer see the header deadline.
    assert_eq!(tls::recv(1, &mut [0; 8]), -1);
    assert_eq!(CLOCK.get(), 5_000);
}
