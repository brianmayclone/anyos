#![no_std]
#![no_main]

use anyos_std::{args, file_ops, process};

anyos_std::entry!(main);

const HELP: &str = "cp - Copy files

Usage: cp [-r] [--] SOURCE TARGET
       cp [-r] [--] SOURCE... FOLDER

Options:
  -r, -R         Copy folders and everything in them
  --             What follows is a file, also if it begins with -";

fn main() -> u32 {
    let mut buf = [0u8; process::ARGS_MAX];
    let raw = process::args(&mut buf);
    if raw.trim() == "--help" {
        anyos_std::println!("{}", HELP);
        return 0;
    }
    let (options, files) = match args::options_and_files(raw, b"rRf") {
        Ok(parsed) => parsed,
        Err(error) => {
            anyos_std::eprintln!("cp: {}", error);
            return 2;
        }
    };
    let [sources @ .., target] = files.as_slice() else {
        anyos_std::eprintln!("Usage: cp SOURCE... TARGET");
        return 2;
    };
    if sources.is_empty() {
        anyos_std::eprintln!("Usage: cp SOURCE... TARGET");
        return 2;
    }
    if sources.len() > 1 && !file_ops::is_folder(target) {
        anyos_std::eprintln!("cp: '{}' is not a folder", target);
        return 1;
    }
    let folders = options.iter().any(|option| matches!(option, b'r' | b'R'));
    let mut status = 0;
    for source in sources {
        if let Err(error) = file_ops::copy(source, target, folders) {
            anyos_std::eprintln!("cp: {}", error);
            status = 1;
        }
    }
    status
}
