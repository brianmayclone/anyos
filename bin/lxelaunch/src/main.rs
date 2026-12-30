//! Shared entry point copied into desktop bundles. The loader sets the working
//! directory to the bundle, even after it has moved or been renamed.
#![no_std]
#![no_main]

use anyos_std::{fs, process, String};

anyos_std::entry!(main);

fn main() {
    let info = fs::read_to_string("Info.conf").unwrap_or_default();
    let Some(id) = info
        .lines()
        .find_map(|line| line.strip_prefix("lxe_desktop="))
    else {
        process::exit(1);
    };
    if id.len() > 160 || !id.ends_with(".desktop") || id.contains(char::is_whitespace) {
        process::exit(1);
    }
    let mut args = String::from("lxe desktop-run ");
    args.push_str(id);
    // A file or an address from another program. lxe checks it.
    let mut given = [0u8; process::ARGS_MAX];
    let given = process::args(&mut given).trim();
    if given.starts_with('/') {
        // One whole path, spaces included. See desktop/documents.rs of liblxecore.
        args.push_str(" anyos-file:");
        for b in given.bytes() {
            if b.is_ascii_alphanumeric() || b"/._-".contains(&b) {
                args.push(b as char);
            } else {
                args.push('%');
                args.extend([b >> 4, b & 15].map(|digit| b"0123456789ABCDEF"[digit as usize] as char));
            }
        }
    } else if given.contains(':') && !given.contains(char::is_whitespace) {
        args.push(' ');
        args.push_str(given);
    }
    let tid = process::spawn("/System/bin/lxe", &args);
    if tid == u32::MAX {
        process::exit(1);
    }
    process::exit(process::waitpid(tid));
}
