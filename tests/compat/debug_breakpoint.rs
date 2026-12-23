// SPDX-License-Identifier: MIT
//! Debugs a second instance of itself, which runs into a breakpoint of its own.
#![no_std]
#![no_main]
use anyos_std::{debug, println, process};
anyos_std::entry!(main);

core::arch::global_asm!(".global breakpoint_site", "breakpoint_site:", "int3", "ret",);
extern "C" {
    fn breakpoint_site();
}

fn fail(text: &str, code: u32) -> ! {
    println!("DEBUG_FAIL {}", text);
    process::exit(code)
}

fn main() {
    let mut buf = [0u8; 256];
    if process::args(&mut buf).contains("child") {
        unsafe { breakpoint_site() }
        fail("continued", 5);
    }
    if !debug::await_program("debugbp", false) {
        fail("not allowed", 1);
    }
    if process::spawn_here("/System/bin/debugbp", "debugbp child") == u32::MAX {
        fail("start", 1);
    }
    let mut child = None;
    for _ in 0..400 {
        child = debug::awaited();
        if child.is_some() {
            break;
        }
        process::sleep(5);
    }
    let Some(tid) = child else { fail("not caught", 2) };
    for _ in 0..100 {
        let mut event = debug::DebugEvent::default();
        match debug::wait_event(tid, &mut event, 100) {
            0 => {}
            debug::EVENT_TRAP => {
                let expected = breakpoint_site as *const () as u64;
                println!("DEBUG_BREAKPOINT addr={:#x} expected={:#x}", event.addr, expected);
                debug::detach(tid);
                process::kill(tid);
                process::exit(if event.addr == expected { 0 } else { 3 });
            }
            debug::EVENT_EXIT | u32::MAX => fail("ended", 4),
            // The stop before the first instruction.
            _ => {
                debug::resume(tid, 0);
            }
        }
    }
    fail("timeout", 4);
}
