//! `mxe run PROGRAM [ARGUMENT...]` starts a macOS program in this terminal.
#![no_std]
#![no_main]

use anyos_std::{env, format, fs, println, process, String, Vec};

anyos_std::entry!(main);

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

fn main() {
    let mut buf = [0u8; 512];
    // The tokenizer returns one char for each byte of the command line.
    let words: Vec<String> = anyos_std::args::tokenize(process::args(&mut buf))
        .iter()
        .map(|w| String::from_utf8_lossy(&w.chars().map(|c| c as u8).collect::<Vec<u8>>()).into_owned())
        .collect();
    let words: Vec<&str> = words.iter().map(|w| w.as_str()).collect();
    let ["run", program, ..] = words[..] else {
        println!("Usage: mxe run PROGRAM [ARGUMENT...]");
        process::exit(2)
    };
    let mut stat = [0u32; 7];
    for (path, message) in [(HOST, "the macOS runtime is not installed"), (program, "no such file")] {
        if fs::stat(path, &mut stat) != 0 {
            println!("mxe: {}: {}", path, message);
            process::exit(127)
        }
    }
    let env = environment();
    let env: Vec<&str> = env.iter().map(|e| e.as_str()).collect();
    let tid = process::mxe_spawn(&words[1..], &env);
    if tid == 0 || tid == u32::MAX {
        println!("mxe: cannot start {}", program);
        process::exit(126)
    }
    process::exit(process::waitpid(tid));
}
