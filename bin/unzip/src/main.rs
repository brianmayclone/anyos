#![no_std]
#![no_main]

use anyos_std::{String, Vec};

anyos_std::entry!(main);

fn usage() {
    anyos_std::println!("Usage: unzip [-l] [-d dir] archive.zip");
    anyos_std::println!("  -l       List contents only");
    anyos_std::println!("  -d dir   Extract to directory");
}

fn help() {
    anyos_std::println!("unzip - Extract ZIP archives\n");
    usage();
}

fn method_name(method: u32) -> &'static str {
    match method {
        0 => "Stored",
        8 => "Deflate",
        _ => "Unknown",
    }
}

fn main() {
    if !libzip_client::init() {
        anyos_std::println!("unzip: failed to load libzip.so");
        anyos_std::process::exit(1);
    }

    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    // Names of files can hold quotes, only `tokenize` resolves those.
    let (mut list_only, mut dest_dir, mut files) = (false, String::from("."), Vec::new());
    let mut words = anyos_std::args::tokenize(raw).into_iter();
    while let Some(word) = words.next() {
        match word.as_str() {
            "-l" => list_only = true,
            "-d" => match words.next() {
                Some(folder) => dest_dir = folder,
                None => return usage(),
            },
            "--" => files.extend(words.by_ref()),
            "--help" => return help(),
            other if other.len() > 2 && other.starts_with("-d") => dest_dir = String::from(&other[2..]),
            other if other.starts_with("--") => {}
            // Options of other systems such as -o and -q change nothing here.
            other if other.len() > 1 && other.starts_with('-') => list_only |= other.contains('l'),
            _ => files.push(word),
        }
    }
    let Some(archive_path) = files.first() else { return usage() };

    let reader = match libzip_client::ZipReader::open(archive_path) {
        Some(r) => r,
        None => {
            anyos_std::println!("unzip: cannot open '{}'", archive_path);
            anyos_std::process::exit(1);
        }
    };

    let count = reader.entry_count();

    if list_only {
        anyos_std::println!("Archive: {}", archive_path);
        anyos_std::println!("  Length   Method    Compr  Name");
        anyos_std::println!("--------  --------  -----  ----");

        let mut total_size: u32 = 0;
        for i in 0..count {
            let name = reader.entry_name(i);
            let size = reader.entry_size(i);
            let compressed = reader.entry_compressed_size(i);
            let method = reader.entry_method(i);

            let ratio = if size > 0 {
                100 - ((compressed as u64 * 100) / size as u64) as u32
            } else {
                0
            };

            anyos_std::println!(
                "{:>8}  {:>8}  {:>4}%  {}",
                size,
                method_name(method),
                ratio,
                name
            );
            total_size += size;
        }

        anyos_std::println!("--------                    ----");
        anyos_std::println!("{:>8}                    {} files", total_size, count);
        return;
    }

    // Extract
    anyos_std::println!("Archive: {}", archive_path);

    let unpacker = libzip_client::unpack::Unpacker::new(&dest_dir);
    let mut extracted = 0u32;
    let mut errors = 0u32;

    for i in 0..count {
        let name = reader.entry_name(i);
        let done = if reader.entry_is_dir(i) {
            anyos_std::println!("   creating: {}", name);
            unpacker.folder(&name)
        } else {
            anyos_std::println!("  inflating: {}", name);
            unpacker.file(&name, |path| reader.extract_to_file(i, path)).map(|()| extracted += 1)
        };
        if let Err(why) = done {
            anyos_std::println!("unzip: '{}' was not extracted: {}", name, why);
            errors += 1;
        }
    }

    if errors > 0 {
        anyos_std::println!("unzip: {} files extracted, {} errors", extracted, errors);
        anyos_std::process::exit(1);
    }
}
