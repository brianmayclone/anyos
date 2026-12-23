//! Finder launcher. A bundle only names the package to open.
//! The system CLI validates the caller's own installation on every launch.
#![no_std]
#![no_main]

use anyos_std::{fs, process};
anyos_std::entry!(main);

fn main() {
    let mut stat = [0; 7];
    if fs::lstat("Info.conf", &mut stat) != 0 || stat[0] != 0 || stat[2] & 1 != 0 || stat[1] > 1024
    {
        process::exit(1)
    }
    let info = fs::read_to_string("Info.conf").unwrap_or_default();
    let id = info.lines().find_map(|line| line.strip_prefix("axe_package=")).unwrap_or("");
    // Only a package name reaches the command line.
    let part = |s: &str| {
        s.as_bytes().first().is_some_and(u8::is_ascii_alphabetic)
            && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
    };
    if id.len() > 220 || !id.contains('.') || !id.split('.').all(part) {
        process::exit(1)
    }
    let command = anyos_std::format!("axe open {id}");
    let tid = process::spawn("/System/bin/axe", &command);
    if tid == 0 || tid == u32::MAX {
        process::exit(1)
    }
    process::exit(process::waitpid(tid));
}
