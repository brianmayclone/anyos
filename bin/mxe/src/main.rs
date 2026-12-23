//! Command line of MXE. See `USAGE`.
//!
//! An installed bundle contains a copy of this program named `Launch`. Its
//! only task is to call `mxe open` for the folder it lies in, so that copies
//! need no update.
#![no_std]
#![no_main]

use anyos_std::{env, format, fs, println, process, String, Vec};

mod install;

anyos_std::entry!(main);

const USAGE: &str = "Usage: mxe COMMAND
  run PROGRAM [ARGUMENT...]    start a macOS program in this terminal
  open APPLICATION [FILE...]   start an installed application
  install IMAGE.dmg            install the applications of a disk image
  info IMAGE.dmg               show what a disk image contains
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
fn environment() -> Vec<String> {
    let mut name = [0u8; 64];
    let len = process::getusername(process::getuid(), &mut name) as usize;
    let user = name.get(..len).and_then(|n| core::str::from_utf8(n).ok()).unwrap_or("root").trim_end_matches('\0');
    let home = variable("HOME").unwrap_or_else(|| if process::getuid() == 0 { "/".into() } else { format!("/Users/{}", user) });
    let mut list = Vec::from([
        format!("HOME={}", home),
        format!("USER={}", user),
        format!("LOGNAME={}", user),
        "PATH=/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin".into(),
        "TMPDIR=/tmp/".into(),
        "LANG=en_US.UTF-8".into(),
    ]);
    list.push(format!("TERM={}", variable("TERM").unwrap_or_else(|| "xterm-256color".into())));
    for name in ["MXE_DEBUG", "MXE_ROOT", "NO_COLOR"] {
        if let Some(value) = variable(name) {
            list.push(format!("{}={}", name, value));
        }
    }
    list
}

fn run(words: &[&str]) -> ! {
    let mut stat = [0u32; 7];
    for (path, message) in [(HOST, "the macOS runtime is not installed"), (words[0], "no such file")] {
        if fs::stat(path, &mut stat) != 0 {
            println!("mxe: {}: {}", path, message);
            process::exit(127)
        }
    }
    let env = environment();
    let env: Vec<&str> = env.iter().map(|e| e.as_str()).collect();
    let tid = process::mxe_spawn(words, &env);
    if tid == 0 || tid == u32::MAX {
        println!("mxe: cannot start {}", words[0]);
        process::exit(126)
    }
    process::exit(process::waitpid(tid))
}

/// `Launch` inside a bundle. The loader has made the bundle the working folder.
fn launch() -> ! {
    let mut dir = [0u8; 256];
    let len = fs::getcwd(&mut dir) as usize;
    let dir = dir.get(..len).and_then(|d| core::str::from_utf8(d).ok()).unwrap_or("").trim_end_matches('\0');
    let mut buf = [0u8; 512];
    let args = format!("mxe open \"{}\" {}", dir, process::args(&mut buf));
    let tid = process::spawn_here("/System/bin/mxe", &args);
    process::exit(if tid == 0 || tid == u32::MAX { 126 } else { process::waitpid(tid) })
}

fn main() {
    let mut buf = [0u8; 512];
    let len = process::getargs(&mut buf);
    let name = core::str::from_utf8(&buf[..len]).unwrap_or("");
    let name = match name.strip_prefix('"') {
        Some(rest) => rest.split('"').next(),
        None => name.split(' ').next(),
    };
    if name.is_some_and(|n| n.rsplit('/').next() == Some("Launch")) {
        launch()
    }
    // The tokenizer returns one char for each byte of the command line.
    let words: Vec<String> = anyos_std::args::tokenize(process::args(&mut buf))
        .iter()
        .map(|w| String::from_utf8_lossy(&w.chars().map(|c| c as u8).collect::<Vec<u8>>()).into_owned())
        .collect();
    let words: Vec<&str> = words.iter().map(|w| w.as_str()).collect();
    let result = match words[..] {
        ["run", _, ..] => run(&words[1..]),
        ["open", app, ..] => install::program(app).map(|program| {
            let mut args = Vec::from([program.as_str()]);
            args.extend_from_slice(&words[2..]);
            run(&args)
        }),
        ["install", image] => install::install(image),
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
