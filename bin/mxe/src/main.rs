//! Command line of MXE. See `USAGE`.
//!
//! An installed bundle contains a copy of this program named `Launch`. Its
//! only task is to call `mxe launch` for the folder it lies in, so that copies
//! need no update.
#![no_std]
#![no_main]

use anyos_std::{env, format, fs, println, process, String, Vec};

mod code_key;
mod crash;
mod desktop;
mod dock;
mod get;
mod handover;
mod install;
mod keys;
mod microphone;
mod private;
mod secrets;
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

/// The environment that a macOS shell would give to a program.
fn environment() -> Result<Vec<String>, String> {
    let mut name = [0u8; 64];
    let len = process::getusername(process::getuid(), &mut name) as usize;
    let user = name.get(..len).and_then(|n| core::str::from_utf8(n).ok()).unwrap_or("root").trim_end_matches('\0');
    let home = private::home(variable("HOME"), user);
    // Before the program makes them with other rights.
    anyos_std::user_dirs::ensure();
    private::prepare(&home)?;
    let mut list = Vec::from([
        format!("HOME={}", home),
        format!("USER={}", user),
        format!("LOGNAME={}", user),
        "SHELL=/bin/sh".into(),
        "PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin".into(),
        "TMPDIR=/tmp/".into(),
        format!("LANG={}.UTF-8", libmxecore::language::locale(anyos_std::i18n::lang())),
    ]);
    list.push(format!("TERM={}", variable("TERM").unwrap_or_else(|| "xterm-256color".into())));
    for name in ["MXE_ARCH", "MXE_DEBUG", "MXE_GL_CARD", "MXE_METAL", "MXE_PROFILE", "MXE_ROOT", "MXE_TOLERANT", "NO_COLOR"] {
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
    Ok(list)
}

/// The status of the program. An error if it was not started, because its
/// settings would not be safe.
fn run(words: &[&str], script: Option<(&str, usize)>) -> Result<u32, String> {
    let mut stat = [0u32; 7];
    for (path, message) in [(HOST, "the macOS runtime is not installed"), (words[0], "no such file")] {
        if fs::stat(path, &mut stat) != 0 {
            println!("mxe: {}: {}", path, message);
            return Ok(127);
        }
    }
    anyos_std::i18n::init(); // before the environment, which names the language
    let mut env = environment()?;
    // A script may restart its interpreter with different options. Only the
    // final arguments supplied by the caller are document candidates.
    if let Some((bundle, documents)) = script {
        env.push(format!("MXE_SCRIPT_DOCUMENTS={documents}:{bundle}/Contents/"));
    }
    let (listener, name) = desktop::listen().unzip();
    let mut keys = None;
    if let Some(name) = name {
        env.push(format!("MXE_DISPLAY={}", name));
        if let Some((listener, name)) = code_key::Keys::listen(words[0]) {
            keys = Some(listener);
            env.push(format!("MXE_CODE={}", name));
        }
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
        return Ok(126);
    }
    let status = desktop::serve(tid, words[0], listener, keys, &home);
    if let Some(report) = report {
        report.show(status);
    }
    Ok(status)
}

/// The same for the command line.
fn run_here(words: &[&str]) -> ! {
    process::exit(run(words, None).unwrap_or_else(|message| {
        println!("mxe: {}", message);
        126
    }))
}

/// For `Launch` inside a bundle: the bundle and the files to open. The loader
/// makes the bundle the working folder. Without files the command line is empty,
/// otherwise it begins with the path of the bundle, with or without quotes.
fn launched(line: &str) -> Option<(String, String)> {
    let mut dir = [0u8; 512];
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
    if tid == 0 || tid == u32::MAX {
        // Launch runs with the bundle's permissions. Without System access
        // it cannot even start the installed MXE that normally reports errors.
        const CAP_PROCESS: u32 = 1 << 5;
        let name = dir.rsplit('/').next().unwrap_or(dir).trim_end_matches(".app");
        let reason = if process::get_capabilities() & CAP_PROCESS == 0 {
            "This app needs System access to start macOS programs. Check its permissions in Settings under Apps."
        } else {
            "The background process could not start."
        };
        println!("MXE_LAUNCH_REFUSED {} tid={}", name, process::getpid());
        window::refused(dir, name, reason);
        process::exit(126);
    }
    process::exit(process::waitpid(tid))
}

/// The folder of the user.
fn home() -> Result<String, String> {
    Ok(environment()?.iter().find_map(|e| e.strip_prefix("HOME=")).unwrap_or("/").into())
}

/// Starts an installed application from the desktop, where nobody can read
/// what it prints. A document goes to the application that runs already.
fn start(app: &str, files: &[&str]) -> u32 {
    let bundle = app.trim_end_matches('/');
    let name = bundle.rsplit('/').next().unwrap_or(bundle).trim_end_matches(".app");
    match open(app, files) {
        Ok(0) => 0,
        Ok(status) => {
            println!("MXE_LAUNCH_FAILED {} {}", status, name);
            window::stopped(bundle, name);
            status
        }
        Err(message) => {
            println!("mxe: {}", message);
            println!("MXE_LAUNCH_REFUSED {}", name);
            window::refused(bundle, name, &message);
            1
        }
    }
}

fn open(app: &str, files: &[&str]) -> Result<u32, String> {
    let program = install::program(app)?;
    if let [file] = files {
        if file.starts_with('/') && handover::offer(&home()?, program.split("/Contents/").next().unwrap_or(app), file) {
            return Ok(0);
        }
    }
    run_bundle(&program, files)
}

fn run_bundle(program: &str, files: &[&str]) -> Result<u32, String> {
    use libdmg::Source;
    let mut head = [0; 4096];
    let image = install::Image::open(program)?;
    let len = image.len().min(head.len() as u64) as usize;
    image.read_at(0, &mut head[..len]).map_err(|e| format!("{}", e))?;
    drop(image);
    let args = libmxecore::arguments(&head[..len], program, files).map_err(|e| format!("{}", e))?;
    let script = program.split_once("/Contents/")
        .filter(|_| head[..len].starts_with(b"#!"))
        .map(|(bundle, _)| (bundle, files.len()));
    run(&args.iter().map(String::as_str).collect::<Vec<_>>(), script)
}

/// Only the authorization request can report a declined change. Do not
/// infer it from error text supplied by an image or application.
fn application_approval() -> Result<anyos_std::authorization::Approval, String> {
    use anyos_std::authorization::{Action, NOT_APPROVED};
    match Action::Applications.request() {
        Err(NOT_APPROVED) => {
            println!("mxe: {}", NOT_APPROVED);
            process::exit(libmxecore::NOT_APPROVED)
        }
        result => result.map_err(String::from),
    }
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
            process::exit(start(raw, &[]))
        }
        return window::show(raw);
    }
    if let Some((app, file)) = opened(raw) {
        process::exit(start(app, &[file]))
    }
    let words = anyos_std::args::tokenize(raw);
    let words: Vec<&str> = words.iter().map(|w| w.as_str()).collect();
    let result = match words[..] {
        ["run", _, ..] => run_here(&words[1..]),
        ["open", app, ..] => install::program(app)
            .and_then(|program| run_bundle(&program, &words[2..]))
            .map(|status| process::exit(status)),
        ["helper", name, program] => {
            desktop::help(name, program);
            Ok(())
        }
        ["launch", app, ..] => process::exit(start(app, &words[2..])),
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
