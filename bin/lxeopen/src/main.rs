//! The window for a Linux package or program that a user opens as a file, see
//! `docs/file-types.md`. `lxe /PATH` starts it.
#![no_std]
#![no_main]

use anyos_std::process;

mod task;
mod window;

anyos_std::entry!(main);

fn main() {
    let mut buf = [0u8; process::ARGS_MAX];
    // One whole path, spaces included
    let raw = process::args(&mut buf);
    if !raw.starts_with('/') && raw != window::UNSEEN {
        anyos_std::println!("Usage: lxeopen /PATH");
        process::exit(1);
    }
    window::show(raw);
}
