#![no_std]
#![no_main]

use anyos_std::{args, file_ops, process};

anyos_std::entry!(main);

const HELP: &str = "rm - Remove files

Usage: rm [-rf] [--] FILE...

Options:
  -r, -R         Remove folders and everything in them
  -f             Do not complain about files that do not exist
  --no-preserve-root
                 As the first option: also remove the folders of the system
  --             What follows is a file, also if it begins with -";

fn main() -> u32 {
    let mut buf = [0u8; process::ARGS_MAX];
    let raw = process::args(&mut buf);
    if raw.trim() == "--help" {
        anyos_std::println!("{}", HELP);
        return 0;
    }
    let (raw, system_too) = match raw.trim_start().strip_prefix("--no-preserve-root ") {
        Some(rest) => (rest, true),
        None => (raw, false),
    };
    let (options, files) = match args::options_and_files(raw, b"rRf") {
        Ok(parsed) => parsed,
        Err(error) => {
            anyos_std::eprintln!("rm: {}", error);
            return 2;
        }
    };
    let force = options.contains(&b'f');
    if files.is_empty() {
        if !force {
            anyos_std::eprintln!("Usage: rm [-rf] [--] FILE...");
        }
        return !force as u32;
    }
    let folders = options.iter().any(|option| matches!(option, b'r' | b'R'));
    let mut status = 0;
    for file in &files {
        if force && !file_ops::exists(file) {
            continue;
        }
        if !system_too && file_ops::is_system_folder(file) {
            anyos_std::eprintln!("rm: refusing to remove the system folder '{}'", file);
            status = 1;
            continue;
        }
        if let Err(error) = file_ops::remove(file, folders) {
            anyos_std::eprintln!("rm: {}", error);
            status = 1;
        }
    }
    status
}
