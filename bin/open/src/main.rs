#![no_std]
#![no_main]

//! The one way to open a file for programs without a file manager. What
//! opens it is decided in `libopen`.

use alloc::{format, string::String};
use anyos_std::{fs, process};
use libopen::Opened;

anyos_std::entry!(main);

fn main() -> u32 {
    let mut args_buf = [0u8; process::ARGS_MAX];
    let mut raw = process::args(&mut args_buf).trim();
    // For programs with windows: their user does not see what is printed.
    let mut choose = false;
    let mut mime = "";
    loop {
        if let Some(rest) = raw.strip_prefix("--choose ") {
            choose = true;
            raw = rest.trim_start();
        } else if let Some((kind, rest)) = raw.strip_prefix("--type ").and_then(|rest| rest.trim_start().split_once(' ')) {
            mime = kind;
            raw = rest.trim_start();
        } else {
            break;
        }
    }
    // The caller has seen a folder there. It only gets shown, whatever is
    // behind the name by now.
    if let Some(folder) = raw.strip_prefix("--folder ") {
        return finder(&absolute(folder.trim_start()));
    }
    // For installers that are not written in Rust
    if let Some(app) = raw.strip_prefix("--refresh ") {
        if !libopen::registry::refresh(&absolute(app.trim())) {
            anyos_std::println!("open: {}: the file types could not be read", app);
            return 1;
        }
        return 0;
    }
    // Web pages go to the browser of the user. The address is not printed,
    // it can belong to a sign-in.
    let plain = raw.trim_matches(|quote| matches!(quote, '"' | '\''));
    if let Some(address) = raw.strip_prefix("--address ").or(libopen::address::is_web(plain).then_some(plain)) {
        return match libopen::web::open(address) {
            Opened::Failed(reason) => {
                anyos_std::println!("open: {}", reason);
                1
            }
            _ => 0,
        };
    }
    if raw.is_empty() || raw == "--help" {
        anyos_std::println!("Usage: open [--choose] [--type TYPE/SUBTYPE] FILE|FOLDER|APP");
        anyos_std::println!("  open Something.app       Launch an application");
        anyos_std::println!("  open file.txt            Open file with associated app");
        anyos_std::println!("  open folder              Show a folder in the Finder");
        anyos_std::println!("  open --choose FILE       Show messages and questions in windows");
        anyos_std::println!("  open --type image/png F  Say what the file is, if its name does not");
        anyos_std::println!("  open --refresh APP       Read again which files an application opens");
        anyos_std::println!("  open https://...         Open a web page in the browser that the user chose");
        anyos_std::println!("  open --address URL       The same, also for addresses of other kinds");
        return 0;
    }

    // The shell passes quotes on. Names with spaces also work without them.
    let words = anyos_std::args::tokenize(raw);
    let mut path = absolute(match words.as_slice() {
        [name] if !choose => name.as_str(),
        _ => raw,
    });
    if !exists(&path) && !raw.contains('/') {
        // The bare name of an application
        let name = raw.strip_suffix(".app").unwrap_or(raw);
        let app = format!("/Applications/{name}.app");
        if exists(&app) {
            path = app;
        }
    }

    let result = libopen::open_as(&path, mime);
    let result = match result {
        Opened::Started | Opened::Folder(_) => result,
        // The Finder decides the same again and shows it.
        _ if choose && exists(&path) => {
            let kind = if mime.is_empty() { String::new() } else { format!("--type {mime} ") };
            return finder(&format!("--choose {kind}{path}"));
        }
        Opened::Ask => libopen::start_program(&path),
        other => other,
    };
    match result {
        Opened::Started => 0,
        Opened::Folder(folder) => finder(&folder),
        Opened::Choose => {
            anyos_std::println!("open: {}: no application is set for this type", path);
            1
        }
        Opened::Failed(reason) => {
            anyos_std::println!("open: {}: {}", path, reason);
            1
        }
        Opened::Ask => 1,
    }
}

fn exists(path: &str) -> bool {
    fs::stat(path, &mut [0; 7]) == 0
}

fn absolute(path: &str) -> String {
    if path.starts_with('/') {
        return path.into();
    }
    let mut buf = [0u8; 512];
    let len = fs::getcwd(&mut buf) as usize;
    let folder = core::str::from_utf8(buf.get(..len).unwrap_or(&[])).unwrap_or("");
    format!("{}/{}", folder.trim_end_matches(['/', '\0']), path)
}

fn finder(args: &str) -> u32 {
    let tid = process::launch_app("/Applications/Finder.app", &format!("Finder {args}"));
    // As in libopen, LAUNCH_ASKING is a pending handoff.
    u32::from(matches!(tid, 0 | u32::MAX))
}
