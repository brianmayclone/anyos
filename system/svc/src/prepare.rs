//! Gets the parts that run Windows programs ready after a start.
//!
//! This happens once the services are up. Loading this big program takes
//! longer than everything else before the sign-in screen, so nothing that a
//! user waits for may depend on it.

use anyos_std::{println, process};

/// The first start of such a program does the same work if this did not happen.
pub fn run() {
    // Android must not find libraries of an earlier release.
    let tid = process::spawn("/System/bin/sysupdate", "sysupdate retire");
    if tid != 0 && tid != u32::MAX && process::waitpid(tid) != 0 {
        println!("svc: files of an earlier release are still there");
    }
    // Drivers of graphics cards start once the desktop is there: it moves to
    // them, and back if they show nothing. Without such a package this ends at
    // once. Windows programs learn below which driver runs.
    let tid = process::spawn("/System/bin/driverctl", "driverctl graphics-start");
    if tid != 0 && tid != u32::MAX {
        process::waitpid(tid);
    }
    // Custom layouts and failed updates still use the normal launch path.
    spawn("/System/bin/wxe", "wxe --prepare-system", "WXE");
}

fn spawn(path: &str, args: &str, name: &str) {
    let tid = process::spawn(path, args);
    if tid == 0 || tid == u32::MAX || !process::detach(tid) {
        println!("svc: {} preparation deferred to first launch", name);
    }
}
