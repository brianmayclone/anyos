#![no_std]
#![no_main]

//! Build with tests/compat/guest_probe.py's build_probe. Run on two fresh
//! offline snapshots of the same desktop, replacing only open on the second.

use anyos_std::{fs, process};

anyos_std::entry!(main);

fn check(args: &str, expected: u32) -> bool {
    let tid = process::spawn("/System/bin/open", args);
    if matches!(tid, 0 | u32::MAX) {
        anyos_std::println!("Could not start {}", args);
        return false;
    }
    let status = process::waitpid(tid);
    anyos_std::println!("{} returned {}, expected {}", args, status, expected);
    status == expected
}

fn main() -> u32 {
    let file = "/tmp/open2509.unknown2509";
    let app = "/tmp/open2509.app";
    if fs::stat(file, &mut [0; 7]) == 0 || fs::stat(app, &mut [0; 7]) == 0 {
        anyos_std::println!("Expected a clean snapshot");
        return 1;
    }
    let mut ok = check("open /tmp/open2509.unknown2509", 1);
    // Under /Applications a missing bundle can be a valid deregistration.
    ok &= check("open --refresh /tmp/open2509.app", 1);
    if fs::write_bytes(file, b"unassociated file").is_err() {
        anyos_std::println!("Could not create test file");
        return 1;
    }
    ok &= check("open /tmp/open2509.unknown2509", 1);
    fs::unlink(file);
    ok &= check("open --help", 0);
    ok &= check("open /tmp", 0);
    ok &= check("open --folder /tmp", 0);
    if ok {
        anyos_std::println!("OPEN_EXIT_OK");
        0
    } else {
        1
    }
}
