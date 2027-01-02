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
    // init allows 20 seconds for preparation, then an active driver has its own deadline.
    // The WXE warmup below stays detached.
    let tid = process::spawn("/System/bin/driverctl", "driverctl graphics-start");
    if tid != 0 && tid != u32::MAX {
        process::waitpid(tid);
    }
    // A new Wi-Fi driver has to make a connection, or the former one returns.
    spawn("/System/bin/sysupdate", "sysupdate wifi-trial resume", "Wi-Fi");
    // Custom layouts and failed updates still use the normal launch path.
    spawn("/System/bin/wxe", "wxe --prepare-system", "WXE");
}

fn spawn(path: &str, args: &str, name: &str) {
    let tid = process::spawn(path, args);
    if tid == 0 || tid == u32::MAX || !process::detach(tid) {
        println!("svc: {} preparation deferred to first launch", name);
    }
}
