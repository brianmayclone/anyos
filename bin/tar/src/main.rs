#![no_std]
#![no_main]

use alloc::format;
use alloc::string::String;

mod options;

anyos_std::entry!(main);

fn usage() {
    anyos_std::println!("Usage: tar [-c|-x|-t] [-z] [-f archive] [files...]");
    anyos_std::println!("  -c  Create archive");
    anyos_std::println!("  -x  Extract archive");
    anyos_std::println!("  -t  List archive contents");
    anyos_std::println!("  -z  Filter through gzip (.tar.gz)");
    anyos_std::println!("  -f  Archive file (required)");
    anyos_std::println!("  -C  Folder to work in");
}

/// Ensure all parent directories for a path exist.
fn ensure_parent_dirs(path: &str) {
    let bytes = path.as_bytes();
    let mut pos = 0;
    while pos < bytes.len() {
        if bytes[pos] == b'/' && pos > 0 {
            let dir = &path[..pos];
            anyos_std::fs::mkdir(dir);
        }
        pos += 1;
    }
}

use libzip_client::names::stored;

/// Add a file to the tar writer.
fn add_file(writer: &libzip_client::TarWriter, path: &str, archive_name: &str) -> bool {
    match anyos_std::fs::read_to_vec(path) {
        Ok(data) => {
            if writer.add_file(archive_name, &data) {
                anyos_std::println!("a {}", archive_name);
                return true;
            } else {
                anyos_std::println!("tar: error adding '{}'", archive_name);
            }
        }
        Err(_) => {
            anyos_std::println!("tar: cannot read '{}'", path);
        }
    }
    false
}

/// Add a directory recursively.
fn add_dir_recursive(writer: &libzip_client::TarWriter, path: &str, name: &str) -> bool {
    // The current folder has no entry of its own.
    let prefix = if name.is_empty() { String::new() } else { format!("{}/", name) };
    let mut ok = true;
    if !prefix.is_empty() {
        ok = writer.add_dir(&prefix);
        anyos_std::println!("a {}", prefix);
    }
    let Ok(entries) = anyos_std::fs::read_dir(path) else {
        anyos_std::println!("tar: cannot read '{}'", path);
        return false;
    };
    for entry in entries {
        let child = format!("{}/{}", path.trim_end_matches('/'), entry.name);
        let stored = format!("{}{}", prefix, entry.name);
        ok &= if entry.is_dir() {
            add_dir_recursive(writer, &child, &stored)
        } else {
            add_file(writer, &child, &stored)
        };
    }
    ok
}

fn main() {
    if !libzip_client::init() {
        anyos_std::println!("tar: failed to load libzip.so");
        return;
    }

    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = &*options::with_dash(anyos_std::process::args(&mut args_buf));
    let args = anyos_std::args::parse(raw, b"fC");

    if raw.contains("--help") {
        anyos_std::println!("tar - Archive files\n\nUsage: tar -c|-x|-t [-z] -f ARCHIVE [FILE...]\n\nOptions:\n  -c             Create archive\n  -x             Extract archive\n  -t             List archive contents\n  -z             Use gzip compression\n  -f FILE        Archive filename\n  -C FOLDER      Work in this folder");
        return;
    }

    let create = args.has(b'c');
    let extract = args.has(b'x');
    let list = args.has(b't');
    let gzip = args.has(b'z');
    let archive = args.opt(b'f');

    if !create && !extract && !list {
        usage();
        return;
    }

    let archive_path = match archive {
        Some(p) => p,
        None => {
            anyos_std::println!("tar: -f archive required");
            return;
        }
    };

    // The archive's own path does not refer to the folder.
    let mut absolute = String::from(archive_path);
    if let Some(folder) = args.opt(b'C') {
        let mut buf = [0u8; 257];
        let len = anyos_std::fs::getcwd(&mut buf) as usize;
        let here = buf.get(..len).and_then(|b| core::str::from_utf8(b).ok()).unwrap_or("/");
        if !archive_path.starts_with('/') {
            absolute = format!("{}/{}", here.trim_end_matches('\0').trim_end_matches('/'), archive_path);
        }
        if anyos_std::fs::chdir(folder) != 0 {
            anyos_std::println!("tar: cannot open folder '{}'", folder);
            anyos_std::process::exit(1);
        }
    }
    let archive_path = absolute.as_str();

    if create {
        // Create archive
        let writer = match libzip_client::TarWriter::new() {
            Some(w) => w,
            None => {
                anyos_std::println!("tar: failed to create archive");
                return;
            }
        };

        let mut ok = true;
        for i in 0..args.pos_count {
            let path = args.positional[i];

            // Check if it's a directory
            let mut stat_buf = [0u32; 7];
            if anyos_std::fs::stat(path, &mut stat_buf) == 0 && stat_buf[0] == 1 {
                ok &= add_dir_recursive(&writer, path, stored(path));
            } else {
                ok &= add_file(&writer, path, stored(path));
            }
        }

        if writer.write_to_file(archive_path, gzip) {
            anyos_std::println!("tar: created '{}'", archive_path);
        } else {
            anyos_std::println!("tar: failed to write '{}'", archive_path);
            ok = false;
        }
        if !ok {
            anyos_std::process::exit(1);
        }
    } else {
        // List or extract — open archive
        let reader = match libzip_client::TarReader::open(archive_path) {
            Some(r) => r,
            None => {
                anyos_std::println!("tar: cannot open '{}'", archive_path);
                anyos_std::process::exit(1);
            }
        };

        let count = reader.entry_count();

        if list {
            for i in 0..count {
                let name = reader.entry_name(i);
                let size = reader.entry_size(i);
                let is_dir = reader.entry_is_dir(i);
                if is_dir {
                    anyos_std::println!("drwxr-xr-x  0 {}", name);
                } else {
                    anyos_std::println!("-rw-r--r--  {} {}", size, name);
                }
            }
        } else {
            // Extract
            let mut extracted = 0u32;
            let mut errors = 0u32;

            for i in 0..count {
                let name = reader.entry_name(i);
                let is_dir = reader.entry_is_dir(i);

                if is_dir {
                    anyos_std::println!("x {}", name);
                    ensure_parent_dirs(&name);
                    anyos_std::fs::mkdir(&name);
                } else {
                    anyos_std::println!("x {}", name);
                    ensure_parent_dirs(&name);
                    if reader.extract_to_file(i, &name) {
                        extracted += 1;
                    } else {
                        anyos_std::println!("tar: error extracting '{}'", name);
                        errors += 1;
                    }
                }
            }

            if errors > 0 {
                anyos_std::println!("tar: {} extracted, {} errors", extracted, errors);
                anyos_std::process::exit(1);
            }
        }
    }
}
