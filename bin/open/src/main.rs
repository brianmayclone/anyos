#![no_std]
#![no_main]

use anyos_std::icons::MimeDb;
use anyos_std::{fs, process};

anyos_std::entry!(main);

fn main() {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = anyos_std::process::args(&mut args_buf);
    // For programs with windows: their user does not see what is printed.
    let (raw, choose) = match raw.strip_prefix("--choose ") {
        Some(rest) => (rest, true),
        None => (raw, false),
    };

    if raw.contains("--help") {
        anyos_std::println!("open - Open file or application\n\nUsage: open FILE|APP");
        return;
    }
    // The shell passes quotes on. Names with spaces also work without them.
    let words = anyos_std::args::tokenize(raw);
    let path = match words.as_slice() {
        [name] => name.as_str(),
        _ => raw.trim(),
    };

    if path.is_empty() {
        anyos_std::println!("Usage: open <file or application>");
        anyos_std::println!("  open Something.app       Launch an application");
        anyos_std::println!("  open file.txt            Open file with associated app");
        anyos_std::println!("  open /path/to/file       Open by full path");
        anyos_std::println!("  open folder              Show a folder in the Finder");
        anyos_std::println!("  open --choose FILE       Ask for an application if none is set");
        return;
    }

    // Check if it's a .app bundle (name ends with .app)
    if path.ends_with(".app") {
        launch_app(path);
        return;
    }

    // Stat the target to see what it is
    let mut stat_buf = [0u32; 7];
    let ret = fs::stat(path, &mut stat_buf);
    if ret != 0 {
        // Maybe it's a bare app name? Try /Applications/<name>.app
        let mut try_path = alloc::format!("/Applications/{}.app", path);
        if fs::stat(&try_path, &mut stat_buf) == 0 && stat_buf[0] == 1 {
            launch_app(&try_path);
            return;
        }
        // Also try as-is with .app suffix
        try_path = alloc::format!("{}.app", path);
        if fs::stat(&try_path, &mut stat_buf) == 0 && stat_buf[0] == 1 {
            launch_app(&try_path);
            return;
        }
        anyos_std::println!("open: {}: No such file or directory", path);
        return;
    }

    // Bundles have been started above.
    if stat_buf[0] == 1 {
        finder(&absolute(path));
        return;
    }

    // It's a regular file — look up by extension
    let ext = match path.rsplit('/').next().and_then(|name| name.rsplit_once('.')) {
        Some((_, ext)) => ext,
        None if choose => {
            finder(&alloc::format!("--choose {}", absolute(path)));
            return;
        }
        None => {
            anyos_std::println!(
                "open: {}: no file extension, cannot determine application",
                path
            );
            return;
        }
    };

    let db = MimeDb::load();
    match db.app_for_ext(ext) {
        Some(app_path) => {
            let args = alloc::format!("\"{}\" {}", app_path, path);
            // The session host shows the start in the Dock, also for Windows,
            // Android and macOS programs.
            let tid = process::launch_app(app_path, &args);
            if tid == u32::MAX {
                anyos_std::println!("open: failed to launch {} for {}", app_path, path);
            }
        }
        None if choose => finder(&alloc::format!("--choose {}", absolute(path))),
        None => {
            anyos_std::println!("open: no application associated with .{} files", ext);
        }
    }
}

fn absolute(path: &str) -> alloc::string::String {
    if path.starts_with('/') {
        return path.into();
    }
    let mut buf = [0u8; 512];
    let len = fs::getcwd(&mut buf) as usize;
    let folder = core::str::from_utf8(buf.get(..len).unwrap_or(&[])).unwrap_or("");
    alloc::format!("{}/{}", folder.trim_end_matches(['/', '\0']), path)
}

fn finder(args: &str) {
    process::launch_app("/Applications/Finder.app", &alloc::format!("Finder {}", args));
}

fn launch_app(path: &str) {
    let tid = process::launch_app(path, "");
    if tid == u32::MAX {
        anyos_std::println!("open: failed to launch {}", path);
    }
}
