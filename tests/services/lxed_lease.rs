// SPDX-License-Identifier: MIT
//! Guest probe for an otherwise idle LXE runtime. Run in a disposable VM.
#![no_std]
#![no_main]
anyos_std::entry!(main);
use anyos_std::{ipc, println, process, sys};
fn lease() {
    let tid = process::getpid();
    let reply = ipc::pipe_create(&alloc::format!("lxed-{}", tid));
    let pipe = ipc::pipe_open("lxed");
    assert!(!matches!(reply, 0 | u32::MAX) && !matches!(pipe, 0 | u32::MAX));
    for (command, expected) in [
        ("BEGIN_RUN", "active_runs=1\t"),
        ("STATUS", "active_runs=1\t"),
        ("END_RUN", "active_runs=0\t"),
    ] {
        process::sleep(3051);
        let line = alloc::format!("{}\t{}\n", tid, command);
        let start = sys::uptime_ms();
        assert_eq!(ipc::pipe_write(pipe, line.as_bytes()), line.len() as u32);
        let mut buf = [0; 1024];
        loop {
            let n = ipc::pipe_read(reply, &mut buf) as usize;
            if n > 0 {
                let elapsed = sys::uptime_ms().wrapping_sub(start);
                let text = core::str::from_utf8(&buf[..n]).unwrap();
                println!("LEASE {} {} {}", command, elapsed, text.contains(expected));
                assert!(text.starts_with("OK\t") && text.contains(expected));
                break;
            }
            assert!(sys::uptime_ms().wrapping_sub(start) < 5000);
            process::sleep(2);
        }
    }
    ipc::pipe_close(reply);
}
fn main() {
    lease();
    println!("PASS lease");
}
