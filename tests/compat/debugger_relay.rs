//! Lets the GDB of the host reach `dbgserver` in a disposable guest, which
//! waits only for programs on its own computer. Never part of an image.
#![no_std]
#![no_main]

use anyos_std::{net, println, process};
anyos_std::entry!(main);

const OUTSIDE: u16 = 2346;
const INSIDE: u16 = 2345;
const GONE: u32 = u32::MAX - 1;

/// False when one side has ended.
fn pass(from: u32, to: u32, idle: &mut bool) -> bool {
    let mut data = [0u8; 4096];
    match net::tcp_recv_available(from) {
        0 => return true,
        n if n >= GONE => return false,
        _ => {}
    }
    let n = net::tcp_recv(from, &mut data);
    if n == 0 || n >= GONE {
        return false;
    }
    *idle = false;
    let mut rest = &data[..n as usize];
    while !rest.is_empty() {
        let sent = net::tcp_send(to, rest);
        if sent >= GONE {
            return false;
        }
        if sent == 0 {
            process::sleep(1);
        }
        rest = &rest[sent as usize..];
    }
    true
}

fn main() {
    let listener = net::tcp_listen(OUTSIDE, 1);
    assert!(listener != u32::MAX);
    println!("RELAY_READY");
    loop {
        let (outside, ..) = net::tcp_accept_nowait(listener);
        if outside >= GONE {
            process::sleep(20);
            continue;
        }
        let inside = net::tcp_connect(&[127, 0, 0, 1], INSIDE, 3000);
        if inside < GONE {
            loop {
                let mut idle = true;
                if !pass(outside, inside, &mut idle) || !pass(inside, outside, &mut idle) {
                    break;
                }
                if idle {
                    process::sleep(1);
                }
            }
            net::tcp_close(inside);
        }
        net::tcp_close(outside);
    }
}
