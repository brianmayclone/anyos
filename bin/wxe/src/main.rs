//! wxe command line entry point.

#![no_std]
#![no_main]

mod licensing;
mod tasks;
use anyos_std::process;

anyos_std::entry!(main);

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
        if let Err(message) = libwxecore::cli::open_document(raw) {
            anyos_std::println!("wxe: {}", message);
            // Reuse the native WXE dialog host. The CLI has no owner window.
            let args = anyos_std::format!("wxeui 48 3 WXE{}", message);
            let tid = process::spawn("/System/bin/wxeui", &args);
            if tid != 0 && tid != u32::MAX {
                process::waitpid(tid);
            }
            process::exit(1);
        }
        return;
    }
    libwxecore::run_cli(raw);
    if raw == "--prepare-system" {
        tasks::session(true);
    }
}
