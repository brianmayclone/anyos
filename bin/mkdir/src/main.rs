#![no_std]
#![no_main]

use anyos_std::{args, file_ops, process};

anyos_std::entry!(main);

const HELP: &str = "mkdir - Create folders

Usage: mkdir [-p] [--] FOLDER...

Options:
  -p             Create missing parents, and accept a folder that exists
  --             What follows is a name, also if it begins with -";

fn main() -> u32 {
    let mut buf = [0u8; process::ARGS_MAX];
    let raw = process::args(&mut buf);
    if raw.trim() == "--help" {
        anyos_std::println!("{}", HELP);
        return 0;
    }
    let (options, folders) = match args::options_and_files(raw, b"p") {
        Ok(parsed) => parsed,
        Err(error) => {
            anyos_std::eprintln!("mkdir: {}", error);
            return 2;
        }
    };
    if folders.is_empty() {
        anyos_std::eprintln!("Usage: mkdir [-p] FOLDER...");
        return 2;
    }
    let mut status = 0;
    for folder in &folders {
        if let Err(error) = file_ops::make_folder(folder, options.contains(&b'p')) {
            anyos_std::eprintln!("mkdir: {}", error);
            status = 1;
        }
    }
    status
}
