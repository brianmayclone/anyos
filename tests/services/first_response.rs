// SPDX-License-Identifier: MIT
//! Guest probe for #2532. Times are milliseconds, including client polling.
#![no_std]
#![no_main]
anyos_std::entry!(main);
use anyos_std::{ipc, printing, process, sys};
fn main() {
    let mut keys = libkeyring::Keyring::connect().ok().unwrap();
    let tid = process::getpid();
    let reply = ipc::pipe_create(&alloc::format!("lxed-{}", tid));
    let pipe = ipc::pipe_open("lxed");
    assert!(!matches!(reply, 0 | u32::MAX) && !matches!(pipe, 0 | u32::MAX));
    let line = alloc::format!("{}\tPING\n", tid);
    for pause in [3101, 3247, 3453, 3689, 3797, 3911, 4013, 4127, 4271, 4441] {
        process::sleep(pause);
        for round in 0..2 {
            let start = sys::uptime_ms();
            assert!(keys.state().is_ok());
            let k = sys::uptime_ms();
            assert_eq!(ipc::pipe_write(pipe, line.as_bytes()), line.len() as u32);
            let mut buf = [0; 64];
            loop {
                let n = ipc::pipe_read(reply, &mut buf);
                if n > 0 {
                    assert!(n == 8 && &buf[..8] == b"OK\tpong\n");
                    break;
                }
                assert!(sys::uptime_ms().wrapping_sub(k) < 2000);
                process::sleep(20);
            }
            let l = sys::uptime_ms();
            assert!(printing::printer().is_ok());
            let end = sys::uptime_ms();
            anyos_std::println!(
                "LATENCY {} {} {} {} {}",
                pause,
                round,
                k.wrapping_sub(start),
                l.wrapping_sub(k),
                end.wrapping_sub(l)
            );
        }
    }
    ipc::pipe_close(reply);
    anyos_std::println!("PASS latency");
}
