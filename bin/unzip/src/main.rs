#![no_std]
#![no_main]

anyos_std::entry!(main);

fn usage() {
    anyos_std::println!("Usage: unzip [-l] [-d dir] archive.zip");
    anyos_std::println!("  -l       List contents only");
    anyos_std::println!("  -d dir   Extract to directory");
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
        return;
    }

    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"d");

    if raw.contains("--help") {
        anyos_std::println!("unzip - Extract ZIP archives\n\nUsage: unzip ARCHIVE\n\nOptions:\n  -l             List archive contents\n  -d DIR         Extract to directory");
        return;
    }

    if args.pos_count < 1 {
        usage();
        return;
    }

    let list_only = args.has(b'l');
    let dest_dir = args.opt(b'd').unwrap_or(".");
    let archive_path = args.positional[0];

    let reader = match libzip_client::ZipReader::open(archive_path) {
        Some(r) => r,
        None => {
            anyos_std::println!("unzip: cannot open '{}'", archive_path);
            return;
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

    let unpacker = libzip_client::unpack::Unpacker::new(dest_dir);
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
