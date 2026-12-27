//! Command line of MXE. See `USAGE`.
//!
//! An installed bundle contains a copy of this program named `Launch`. Its
//! only task is to call `mxe launch` for the folder it lies in, so that copies
//! need no update.
#![no_std]
#![no_main]

use anyos_std::{env, format, fs, println, process, String, Vec};

mod crash;
mod desktop;
mod dock;
mod get;
mod handover;
mod install;
mod keys;
mod microphone;
mod shared;
mod unpacked;
mod window;

anyos_std::entry!(main);

const USAGE: &str = "Usage: mxe COMMAND
  run PROGRAM [ARGUMENT...]    start a macOS program in this terminal
  open APPLICATION [FILE...]   start an installed application
  install FILE                 install the applications of a .dmg, .pkg, .zip or .tbz file
  info FILE                    show what such a file contains
  catalog                      show the programs that anyOS can download
  get NAME                     download and install a program of the catalog
  uninstall APPLICATION        remove an installed application
  list                         show installed applications";
const HOST: &str = "/System/mxe/bin/mxe-host";

fn variable(name: &str) -> Option<String> {
    let mut buf = [0u8; 256];
    let len = env::get(name, &mut buf) as usize;
    let text = core::str::from_utf8(buf.get(..len)?).ok()?;
    (!text.is_empty()).then(|| text.into())
}

/// The usual country of a language, as macOS programs expect both.
fn locale(language: &str) -> String {
    if language.contains('_') {
        return language.into();
    }
    let country = match language {
        "" | "en" => return "en_US".into(),
        "cs" => "CZ", "da" => "DK", "el" => "GR", "ja" => "JP", "ko" => "KR", "sv" => "SE", "uk" => "UA", "zh" => "CN",
        _ => return format!("{}_{}", language, language.to_uppercase()),
    };
    format!("{}_{}", language, country)
}

/// The environment that a macOS shell would give to a program.
fn environment() -> Vec<String> {
    let mut name = [0u8; 64];
    let len = process::getusername(process::getuid(), &mut name) as usize;
    let user = name.get(..len).and_then(|n| core::str::from_utf8(n).ok()).unwrap_or("root").trim_end_matches('\0');
    // The home folder of root is `/`. macOS programs need another one: settings of
    // a user and those of all users would be the same files in `/Library`.
    let home = variable("HOME").filter(|h| h != "/").unwrap_or_else(|| format!("/Users/{}", user));
    if fs::stat(&home, &mut [0u32; 7]) != 0 {
        fs::mkdir(&home);
    }
    // Every home folder of macOS has these. Many programs make only their own
    // folder in them and give up when that fails.
    for folder in ["Library", "Library/Application Support", "Library/Caches", "Library/Preferences", "Library/Logs"] {
        let folder = format!("{}/{}", home, folder);
        if fs::stat(&folder, &mut [0u32; 7]) != 0 {
            fs::mkdir(&folder);
        }
    }
    let mut list = Vec::from([
        format!("HOME={}", home),
        format!("USER={}", user),
        format!("LOGNAME={}", user),
        "SHELL=/bin/sh".into(),
        "PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin".into(),
        "TMPDIR=/tmp/".into(),
        format!("LANG={}.UTF-8", locale(anyos_std::i18n::lang())),
    ]);
    list.push(format!("TERM={}", variable("TERM").unwrap_or_else(|| "xterm-256color".into())));
    if variable("MXE_METAL").is_none() {
        // As long as Metal draws with the processor, Qt is faster without the detour.
        list.push("QT_QUICK_BACKEND=software".into());
    }
    for name in ["MXE_ARCH", "MXE_DEBUG", "MXE_METAL", "MXE_PROFILE", "MXE_ROOT", "MXE_TOLERANT", "NO_COLOR"] {
        if let Some(value) = variable(name) {
            list.push(format!("{}={}", name, value));
        }
    }
    // The rule is for the C functions, the name for everything that knows all zones.
    let zone = anyos_std::timezone::system_line();
    let mut columns = zone.split('\t');
    if let Some(tz) = variable("TZ") {
        list.push(format!("TZ={}", tz));
    } else if let (Some(name), Some(rule)) = (columns.next(), columns.next()) {
        list.push(format!("TZ={}", rule));
        list.push(format!("MXE_ZONE={}", name));
    }
    list
}

fn run(words: &[&str]) -> u32 {
    let mut stat = [0u32; 7];
    for (path, message) in [(HOST, "the macOS runtime is not installed"), (words[0], "no such file")] {
        if fs::stat(path, &mut stat) != 0 {
            println!("mxe: {}: {}", path, message);
            return 127;
        }
    }
    let mut env = environment();
    let (listener, name) = desktop::listen().unzip();
    if let Some(name) = name {
        env.push(format!("MXE_DISPLAY={}", name));
    }
    let home: String = env.iter().find_map(|e| e.strip_prefix("HOME=")).unwrap_or("/").into();
    let report = crash::Report::of(words[0], &home);
    if let Some(report) = &report {
        env.push(format!("MXE_REPORT={}", report.path()));
    }
    let env: Vec<&str> = env.iter().map(|e| e.as_str()).collect();
    let tid = process::mxe_spawn(words, &env);
    if tid == 0 || tid == u32::MAX {
        println!("mxe: cannot start {}", words[0]);
        return 126;
    }
    let status = desktop::serve(tid, words[0], listener, &home);
    if let Some(report) = report {
        report.show(status);
    }
    status
}

/// For `Launch` inside a bundle: the bundle and the files to open. The loader
/// makes the bundle the working folder. Without files the command line is empty,
/// otherwise it begins with the path of the bundle, with or without quotes.
fn launched(line: &str) -> Option<(String, String)> {
    let mut dir = [0u8; 256];
    let len = fs::getcwd(&mut dir) as usize;
    let dir = core::str::from_utf8(dir.get(..len)?).ok()?.trim_end_matches('\0');
    if !dir.ends_with(".app") {
        return None;
    }
    if line.is_empty() {
        return Some((dir.into(), String::new()));
    }
    let rest = match line.strip_prefix('"') {
        Some(quoted) => quoted.strip_prefix(dir)?.trim_start_matches("/Launch").strip_prefix('"')?,
        None => line.strip_prefix(dir)?.trim_start_matches("/Launch"),
    };
    (rest.is_empty() || rest.starts_with(' ')).then(|| (dir.into(), rest.trim().into()))
}

/// `launch "BUNDLE" /FILE`: the path is the rest of the line as it is, with its
/// spaces and quotation marks.
fn opened(line: &str) -> Option<(&str, &str)> {
    let (app, file) = line.strip_prefix("launch \"")?.split_once("\" ")?;
    let file = file.trim_start();
    file.starts_with('/').then_some((app, file))
}

/// Hands over to the installed `mxe`, so that copies need no update.
fn launch(dir: &str, files: &str) -> ! {
    let tid = process::spawn_here("/System/bin/mxe", &format!("mxe launch \"{}\" {}", dir, files));
    process::exit(if tid == 0 || tid == u32::MAX { 126 } else { process::waitpid(tid) })
}

/// The folder of the user.
fn home() -> String {
    environment().iter().find_map(|e| e.strip_prefix("HOME=")).unwrap_or("/").into()
}

/// Starts an installed application from the desktop, where nobody can read
/// what it prints. A document goes to the application that runs already.
fn start(app: &str, files: &[&str]) -> Result<u32, String> {
    let program = install::program(app)?;
    if let [file] = files {
        if file.starts_with('/') && handover::offer(&home(), program.split("/Contents/").next().unwrap_or(app), file) {
            return Ok(0);
        }
    }
    let mut args = Vec::from([program.as_str()]);
    args.extend_from_slice(files);
    let status = run(&args);
    if status != 0 {
        let bundle = app.trim_end_matches('/');
        let name = bundle.rsplit('/').next().unwrap_or(bundle).trim_end_matches(".app");
        println!("MXE_LAUNCH_FAILED {} {}", status, name);
        window::stopped(bundle, name);
    }
    Ok(status)
}

fn main() {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let len = process::getargs(&mut buf);
    if let Some((dir, files)) = launched(core::str::from_utf8(&buf[..len]).unwrap_or("")) {
        launch(&dir, &files)
    }
    // The Finder passes one whole path after argv[0], spaces included.
    let raw = process::args(&mut buf);
    if raw.starts_with('/') {
        // A bundle that MXE has installed starts, everything else is looked at.
        if install::program(raw).is_ok() {
            process::exit(start(raw, &[]).unwrap_or(1))
        }
        return window::show(raw);
    }
    if let Some((app, file)) = opened(raw) {
        match start(app, &[file]) {
            Ok(status) => process::exit(status),
            Err(message) => println!("mxe: {}", message),
        }
        process::exit(1)
    }
    let words = anyos_std::args::tokenize(raw);
    let words: Vec<&str> = words.iter().map(|w| w.as_str()).collect();
    let result = match words[..] {
        ["run", _, ..] => process::exit(run(&words[1..])),
        ["open", app, ..] => install::program(app).map(|program| {
            let mut args = Vec::from([program.as_str()]);
            args.extend_from_slice(&words[2..]);
            process::exit(run(&args))
        }),
        ["helper", name, program] => {
            desktop::help(name, program);
            Ok(())
        }
        ["launch", app, ..] => start(app, &words[2..]).map(|status| process::exit(status)),
        ["install", image] => install::install(image),
        ["catalog"] => get::list(),
        ["get", id] => get::get(id, false),
        ["get", "--progress", id] => get::get(id, true),
        ["info", image] => install::info(image),
        ["uninstall", app] => install::uninstall(app),
        ["list"] => install::list(),
        _ => {
            println!("{}", USAGE);
            process::exit(2)
        }
    };
    if let Err(message) = result {
        println!("mxe: {}", message);
        process::exit(1)
    }
}
