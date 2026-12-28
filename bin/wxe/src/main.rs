//! wxe command line entry point.

#![no_std]
#![no_main]
#[cfg(not(target_arch = "aarch64"))]
mod licensing;
#[cfg(not(target_arch = "aarch64"))] mod package;
#[cfg(not(target_arch = "aarch64"))] mod tasks;
use anyos_std::process;

anyos_std::entry!(main);
#[cfg(not(target_arch = "aarch64"))]
fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut args_buf);
    if raw == "--license-pipe" {
        licensing::serve();
        return;
    }
    if raw == "--task-session" {
        tasks::session(false);
        return;
    }
    if raw.split_ascii_whitespace().next() == Some("schtasks") {
        process::exit(tasks::command(raw["schtasks".len()..].trim()));
    }
    // Finder passes the entire absolute pathname after argv[0]. Do not
    // split filenames containing spaces into Windows command arguments.
    if raw.starts_with('/') {
        if package::accepts(raw) {
            return package::show(raw);
        }
        if let Err(message) = libwxecore::cli::open_document(raw) {
            libwxecore::cli::show_error(message);
            process::exit(1);
        }
        return;
    }
    if raw == "--prepare-system" && process::getuid() == 0 {
        licensing::move_old_stores();
    }
    libwxecore::run_cli(raw);
    if raw == "--prepare-system" {
        tasks::session(true);
    }
}

#[cfg(target_arch = "aarch64")]
fn main() {
    let mut buffer = [0; process::ARGS_MAX];
    libwxecore::run_cli(process::args(&mut buffer));
}
