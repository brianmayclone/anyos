//! Entry point of the applications made from the Windows start menu. The
//! loader sets the working directory to the bundle, even after it was moved.
#![no_std]
#![no_main]

use anyos_std::{format, fs, process};

anyos_std::entry!(main);

fn main() {
    let info = fs::read_to_string("Info.conf").unwrap_or_default();
    // The path is checked again by `wxe`, which finds the shortcut itself.
    let Some(link) = info.lines().find_map(|line| line.strip_prefix("wxe_link=")) else {
        process::exit(1);
    };
    let tid = process::spawn("/System/bin/wxe", &format!("wxe link {link}"));
    if tid == 0 || tid == u32::MAX {
        process::exit(1);
    }
    process::exit(process::waitpid(tid));
}
