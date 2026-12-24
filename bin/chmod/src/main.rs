#![no_std]
#![no_main]

use anyos_std::{args, eprintln, fs, posix, println, process};

anyos_std::entry!(main);

fn main() -> u32 {
    let mut args_buf = [0u8; process::ARGS_MAX];
    let words = args::tokenize(process::args(&mut args_buf));
    if words.iter().any(|w| w == "--help") {
        println!("chmod - Change file permissions\n\nUsage: chmod MODE PATH...\n\nMODE is octal as in 644 or 755, or anyOS bits as in 0xF11:\nowner, group and others with read 1, modify 2, delete 4, create 8.");
        return 0;
    }
    let Some((word, paths)) = words.split_first().filter(|(_, paths)| !paths.is_empty()) else {
        eprintln!("usage: chmod MODE PATH...");
        return 1;
    };
    let mut result = 0;
    for path in paths {
        let mut info = [0u32; 7];
        if fs::stat(path, &mut info) != 0 {
            eprintln!("chmod: cannot access '{}'", path);
            result = 1;
            continue;
        }
        let directory = info[0] == 1;
        let Some(mode) = posix::parse(word, directory) else {
            eprintln!("chmod: invalid mode '{}'", word);
            return 1;
        };
        if fs::chmod(path, mode) != 0 {
            eprintln!("chmod: cannot change '{}'", path);
            result = 1;
            continue;
        }
        let look = posix::text(posix::shown(mode, directory));
        println!("{} {}", core::str::from_utf8(&look).unwrap_or(""), path);
    }
    result
}
