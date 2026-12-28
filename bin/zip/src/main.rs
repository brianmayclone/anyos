#![no_std]
#![no_main]

use alloc::format;
use alloc::string::String;

anyos_std::entry!(main);

fn usage() {
    anyos_std::println!("Usage: zip [-0] [-r] archive.zip file [file...]");
    anyos_std::println!("  -0  Store only (no compression)");
    anyos_std::println!("  -r  Recurse into directories");
}

/// Add a file to the writer.
fn add_file(writer: &libzip_client::ZipWriter, path: &str, archive_name: &str, compress: bool) -> bool {
    match anyos_std::fs::read_to_vec(path) {
        Ok(data) => {
            if writer.add_file(archive_name, &data, compress) {
                anyos_std::println!("  adding: {}", archive_name);
                return true;
            } else {
                anyos_std::println!("  error adding: {}", archive_name);
            }
        }
        Err(_) => {
            anyos_std::println!("zip: cannot read '{}'", path);
        }
    }
    false
}

/// Add a directory recursively.
fn add_dir_recursive(writer: &libzip_client::ZipWriter, path: &str, name: &str, compress: bool) -> bool {
    // The current folder has no entry of its own.
    let prefix = if name.is_empty() { String::new() } else { format!("{}/", name) };
    let mut ok = true;
    if !prefix.is_empty() {
        ok = writer.add_dir(&prefix);
        anyos_std::println!("  adding: {}", prefix);
    }
    let Ok(entries) = anyos_std::fs::read_dir(path) else {
        anyos_std::println!("zip: cannot read '{}'", path);
        return false;
    };
    for entry in entries {
        let child = format!("{}/{}", path.trim_end_matches('/'), entry.name);
        let stored = format!("{}{}", prefix, entry.name);
        ok &= if entry.is_dir() {
            add_dir_recursive(writer, &child, &stored, compress)
        } else {
            add_file(writer, &child, &stored, compress)
        };
    }
    ok
}

use libzip_client::names::stored;

fn main() {
    if !libzip_client::init() {
        anyos_std::println!("zip: failed to load libzip.so");
        return;
    }

    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");

    if raw.contains("--help") {
        anyos_std::println!("zip - Create ZIP archives\n\nUsage: zip ARCHIVE FILE...\n\nOptions:\n  -0             Store only (no compression)\n  -r             Recurse into directories");
        return;
    }

    if args.pos_count < 2 {
        usage();
        return;
    }

    let store_only = args.has(b'0');
    let recursive = args.has(b'r');
    let compress = !store_only;

    let archive_path = args.positional[0];

    let writer = match libzip_client::ZipWriter::new() {
        Some(w) => w,
        None => {
            anyos_std::println!("zip: failed to create archive");
            return;
        }
    };

    let mut ok = true;
    for i in 1..args.pos_count {
        let path = args.positional[i];

        // Check if it's a directory
        let mut stat_buf = [0u32; 7];
        if anyos_std::fs::stat(path, &mut stat_buf) == 0 && stat_buf[0] == 1 {
            // Directory
            if recursive {
                ok &= add_dir_recursive(&writer, path, stored(path), compress);
            } else {
                anyos_std::println!("zip: '{}' is a directory (use -r to recurse)", path);
            }
        } else {
            ok &= add_file(&writer, path, stored(path), compress);
        }
    }

    if writer.write_to_file(archive_path) {
        anyos_std::println!("zip: created '{}'", archive_path);
    } else {
        anyos_std::println!("zip: failed to write '{}'", archive_path);
        ok = false;
    }
    if !ok {
        anyos_std::process::exit(1);
    }
}
