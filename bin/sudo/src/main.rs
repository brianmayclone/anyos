#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::shell;
use anyos_std::{env, println, process, users};

fn main() -> u32 {
    let mut args_buf = [0u8; 256];
    let raw = process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");

    if raw.contains("--help") {
        anyos_std::println!("sudo - Execute command as root\n\nUsage: sudo COMMAND [ARGS...]");
        return 0;
    }

    if args.pos_count == 0 {
        println!("usage: sudo <command> [args...]");
        return 1;
    }

    let Some(password) = users::read_password("[sudo] password for root: ") else {
        return 1;
    };
    if !process::authenticate("root", &password) {
        println!("sudo: authentication failed");
        return 1;
    }

    // Elevate this process to root for the duration of the command.
    process::set_identity(0);

    // Rebuild the full command string from the positional arguments.
    let cmd = args.positional[0];
    let mut full_args = anyos_std::String::from(cmd);
    for i in 1..args.pos_count {
        full_args.push(' ');
        full_args.push_str(args.positional[i]);
    }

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
    let tid = process::spawn_here(&prog_path, &full_args);
    if tid == 0 || tid >= process::STOPPED {
        println!("sudo: {}: command not found", cmd);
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
