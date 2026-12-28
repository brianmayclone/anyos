// SPDX-License-Identifier: MIT
//! Run as root only in a disposable guest with an empty printer setting.
//! The test uses a loopback sink and clears the setting on success.
#![no_std]
#![no_main]
anyos_std::entry!(main);
use anyos_std::{net, printing, println, process, sys};
use printing::State;
fn job(id: u32) -> State {
    printing::jobs()
        .unwrap()
        .iter()
        .find(|j| j.id == id)
        .unwrap()
        .state
}
fn spool() {
    let listener = net::tcp_listen_local(19100, 2);
    assert_ne!(listener, u32::MAX);
    assert!(printing::printer().unwrap().is_empty());
    printing::configure("socket://127.0.0.1:19100").unwrap();
    let data = "Offline test\n".repeat(8192);
    process::sleep(3093);
    let start = sys::uptime_ms();
    let id = printing::submit_text(&data).unwrap();
    let end = sys::uptime_ms();
    assert_eq!(job(id), State::Held);
    println!("UPLOAD {} {}", data.len(), end.wrapping_sub(start));
    printing::cancel(id).unwrap();
    for _ in 0..2 {
        let id = printing::submit_text("Offline test\n").unwrap();
        assert_eq!(job(id), State::Held);
        let start = sys::uptime_ms();
        printing::release(id).unwrap();
        let mut head = [0; 256];
        let (sock, _, _) = net::tcp_accept(listener);
        assert_ne!(sock, u32::MAX);
        loop {
            let n = net::tcp_recv(sock, &mut head) as usize;
            if n > 0 && n <= head.len() {
                assert!(head.starts_with(b"%!PS"));
                break;
            }
            assert!(sys::uptime_ms().wrapping_sub(start) < 5000);
            process::sleep(2);
        }
        let delivered = sys::uptime_ms();
        while job(id) != State::Sent {
            assert!(sys::uptime_ms().wrapping_sub(start) < 5000);
            process::sleep(2);
        }
        println!(
            "SPOOL {} {}",
            delivered.wrapping_sub(start),
            sys::uptime_ms().wrapping_sub(delivered)
        );
        net::tcp_close(sock);
        printing::cancel(id).unwrap();
    }
    net::tcp_close(listener);
    printing::configure("").unwrap();
}
fn main() {
    spool();
    println!("PASS spool");
}
