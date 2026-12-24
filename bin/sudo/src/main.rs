#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::shell;
use anyos_std::{args, env, eprintln, println, process, users};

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

    let Some(password) = users::read_password("[sudo] password for root: ") else {
        return 1;
    };
    if !process::authenticate("root", &password) {
        eprintln!("sudo: authentication failed");
        return 1;
    }

    // Elevate this process to root for the duration of the command.
    process::set_identity(0);

    // Resolve the executable path via $PATH.
    let mut cwd_buf = [0u8; 256];
    let cwd_len = env::get("PWD", &mut cwd_buf);
    let cwd = if cwd_len != u32::MAX && cwd_len > 0 {
        core::str::from_utf8(&cwd_buf[..cwd_len as usize]).unwrap_or("/")
    } else {
        "/"
    };
    let prog_path = shell::resolve_cmd_path(cmd, cwd);

    // The command uses the terminal or the pipes of this program.
    let tid = process::spawn_here(&prog_path, raw);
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
