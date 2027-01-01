#![no_std]
#![no_main]

anyos_std::entry!(main);

use anyos_std::format;
use anyos_std::{ipc, process, users};

fn main() -> u32 {
    let mut args_buf = [0u8; anyos_std::process::ARGS_MAX];
    let raw = process::args(&mut args_buf);
    let args = anyos_std::args::parse(raw, b"");

    if raw.contains("--help") {
        anyos_std::println!("su - Switch user\n\nUsage: su [USERNAME]");
        return 0;
    }

    // su [username]  — default target is root
    let username = if args.pos_count > 0 {
        args.positional[0]
    } else {
        "root"
    };

    let Some(password) = users::read_password(&format!("Password for {}: ", username)) else {
        return 1;
    };

    if !process::authenticate(username, &password) {
        anyos_std::println!("su: authentication failed");
        return 1;
    }

    // Resolve the UID that authenticate() just set.
    let uid = process::getuid();

    // Apply the new identity to this process so all future syscalls run as
    // the target user.
    process::set_identity(uid);

    // Resolve the canonical username for the new UID (may differ in casing).
    let mut name_buf = [0u8; 32];
    let nlen = process::getusername(uid, &mut name_buf);
    let resolved = if nlen != u32::MAX && nlen > 0 {
        core::str::from_utf8(&name_buf[..nlen as usize]).unwrap_or(username)
    } else {
        username
    };

    // Update environment variables so the shell (and its children) see the
    // correct identity.
    let home = if uid == 0 {
        anyos_std::user_dirs::home().unwrap_or_default()
    } else {
        format!("/Users/{}", resolved)
    };

    anyos_std::env::set("USER", resolved);
    anyos_std::env::set("LOGNAME", resolved);
    anyos_std::env::set("HOME", &home);
    anyos_std::env::set("PWD", &home);
    anyos_std::env::set("UID", &format!("{}", uid));

    // The shell edits its line itself. The terminal is back to normal when
    // this program ends.
    let shell = "/System/bin/sh";
    let args = match ipc::terminal_keys(true) {
        Some((columns, rows)) => format!("sh -t {} {}", columns, rows),
        None => anyos_std::String::from("sh"),
    };
    let tid = process::spawn_here(shell, &args);
    if tid == 0 || tid >= process::STOPPED {
        anyos_std::println!("su: could not start shell");
        return 1;
    }

    // Wait for the shell to exit.
    loop {
        let exit = process::try_waitpid(tid);
        if exit != process::STILL_RUNNING {
            return exit;
        }
        process::sleep(10);
    }
}
