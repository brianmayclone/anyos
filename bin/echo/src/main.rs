#![no_std]
#![no_main]

use anyos_std::{args, process};

anyos_std::entry!(main);

// The shell has already replaced variables, the text is printed as it is.
fn main() {
    let mut buf = [0u8; process::ARGS_MAX];
    let raw = process::args(&mut buf);
    if raw.trim() == "--help" {
        anyos_std::println!("echo - Print text to stdout\n\nUsage: echo [-n] [TEXT...]");
        return;
    }
    let words = args::tokenize(raw);
    match words.split_first() {
        Some((first, rest)) if first == "-n" => anyos_std::print!("{}", rest.join(" ")),
        _ => anyos_std::println!("{}", words.join(" ")),
    }
}
