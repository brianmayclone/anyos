// SPDX-License-Identifier: MIT
#![no_std]
#![no_main]
use anyos_std::{debug, println, process};
use core::sync::atomic::{AtomicBool, Ordering};
anyos_std::entry!(main);

static ARMED: AtomicBool = AtomicBool::new(false);
core::arch::global_asm!(".global breakpoint_site", "breakpoint_site:", "int3", "ret",);
extern "C" {
    fn breakpoint_site();
}

fn child() {
    while !ARMED.load(Ordering::Acquire) {
        process::sleep(5);
    }
    unsafe { breakpoint_site() }
    println!("DEBUG_FAIL continued");
}

fn main() {
    let child = process::Thread::spawn(child, "breakpoint").unwrap();
    let tid = child.tid();
    process::sleep(20);
    if !debug::attach(tid) {
        println!("DEBUG_FAIL attach");
        process::exit(1);
    }
    ARMED.store(true, Ordering::Release);
    if !debug::resume(tid) {
        println!("DEBUG_FAIL resume");
        process::exit(2);
    }
    for _ in 0..200 {
        let mut event = debug::DebugEvent::default();
        if debug::wait_event(tid, &mut event) == debug::EVENT_BREAKPOINT {
            let expected = breakpoint_site as *const () as u64;
            println!(
                "DEBUG_BREAKPOINT addr={:#x} expected={:#x}",
                event.addr, expected
            );
            // Exit the whole test process, including its suspended worker.
            process::exit(
                if event.addr == expected && event.event_type == debug::EVENT_BREAKPOINT {
                    0
                } else {
                    3
                },
            );
        }
        process::sleep(10);
    }
    println!("DEBUG_FAIL timeout");
    process::exit(4);
}
