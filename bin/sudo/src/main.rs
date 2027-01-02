#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::shell;
use alloc::format;
use anyos_std::authorization::{run_as_admin, Refused, NOT_ALLOWED};
use anyos_std::{args, env, eprintln, println, process};

fn main() -> u32 {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    // The command goes on as it was typed, with its options and quotes.
    let raw = process::args(&mut args_buf).trim();
    if raw == "--help" {
        println!("sudo - Execute command as root\n\nUsage: sudo COMMAND [ARGS...]");
        return 0;
    }
    let words = args::tokenize(raw);
    let Some(cmd) = words.first().filter(|cmd| !cmd.is_empty()) else {
        eprintln!("usage: sudo <command> [args...]");
        return 1;
    };
    if cmd.starts_with('-') {
        eprintln!("sudo: unknown option {}", cmd);
        return 1;
    }

    // Resolve the executable path via $PATH.
    let mut cwd_buf = [0u8; 256];
    let cwd_len = env::get("PWD", &mut cwd_buf);
    let cwd = if cwd_len != u32::MAX && cwd_len > 0 {
        core::str::from_utf8(&cwd_buf[..cwd_len as usize]).unwrap_or("/")
    } else {
        "/"
    };
    let program = shell::resolve_cmd_path(cmd, cwd);

    let rest = raw[command_end(raw)..].trim_start();
    let tid = if process::getuid() == 0 {
        // The command uses the terminal or the pipes of this program.
        process::spawn_here(&program, raw)
    } else {
        // Somebody at the computer reads the command and agrees with the
        // password of an administrator. No password is typed here.
        let name = if program.contains(' ') { format!("\"{program}\"") } else { program.clone() };
        match run_as_admin("/System/bin/sudo", format!("sudo {name} {rest}").trim_end()) {
            Ok(tid) => tid,
            Err(reason) => {
                eprintln!("sudo: {}", refusal(reason));
                return NOT_ALLOWED;
            }
        }
    };
    if tid == 0 || tid >= process::STOPPED {
        eprintln!("sudo: {}: command not found", cmd);
        return 127;
    }
    loop {
        let code = process::try_waitpid(tid);
        if code != process::STILL_RUNNING && code != process::STOPPED {
            return code;
        }
        process::sleep(10);
    }
}

/// Where the first word ends, which may be in quotes
fn command_end(raw: &str) -> usize {
    match raw.chars().next() {
        Some(quote @ ('"' | '\'')) => raw[1..].find(quote).map_or(raw.len(), |n| n + 2),
        _ => raw.find(char::is_whitespace).unwrap_or(raw.len()),
    }
}

fn refusal(reason: Refused) -> &'static str {
    match reason {
        Refused::Denied | Refused::Expired => "not allowed. Somebody at this computer has to agree in the window that opens",
        Refused::Busy => "another question is open, answer it first",
        Refused::Later => "too many wrong passwords, try again later",
        Refused::OpenPlace => "only programs in /System and /Applications can run as root",
        Refused::Failed => "the command did not start",
    }
}
