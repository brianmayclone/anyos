//! Debug server: lets GDB control programs through its remote protocol.
#![no_std]
#![no_main]

mod link;
mod registers;
mod server;
mod target;

use anyos_std::{debug, println, process, String, Vec};
use link::Listener;
use target::Target;

anyos_std::entry!(main);

const USAGE: &str = "dbgserver - Let GDB control a program

Usage: dbgserver CONNECTION PROGRAM [ARGUMENTS]
       dbgserver CONNECTION --linux NAME PROGRAM [ARGUMENTS]
       dbgserver CONNECTION --attach ID

  --socket PATH   Wait at a socket in the Linux environment
  --sibling-socket PATH
                  The same, also for debuggers that the parent process has
                  started and not only for those that descend from dbgserver
  --port NUMBER   Wait on the network. Everyone who can reach the port
                  controls the program, so use it only in trusted networks.
  --linux NAME    Debug the Linux program NAME that PROGRAM starts
  --attach ID     Debug a program that already runs";

fn main() {
    let mut buf = [0u8; 1024];
    let mut rest = process::args(&mut buf).trim();
    let mut listener = None;
    let mut linux = None;
    let mut attach = None;
    while let Some((option, tail)) = rest.split_once(' ').filter(|o| o.0.starts_with("--")) {
        let (value, tail) = tail.trim_start().split_once(' ').unwrap_or((tail.trim(), ""));
        match option {
            "--socket" => listener = Listener::socket(value, false),
            "--sibling-socket" => listener = Listener::socket(value, true),
            "--port" => listener = value.parse().ok().and_then(Listener::port),
            "--linux" => linux = Some(value),
            "--attach" => attach = value.parse().ok(),
            _ => return usage(),
        }
        if option != "--linux" && option != "--attach" && listener.is_none() {
            return fail("Cannot wait at this address.");
        }
        rest = tail.trim_start();
    }
    let Some(listener) = listener else { return usage() };
    let target = match attach {
        Some(id) => match debug::attach(id) {
            Some(leader) => Target::attached(leader),
            None => return fail("This program does not run, or you may not debug it."),
        },
        None if rest.is_empty() => return usage(),
        None => match launch(rest, linux) {
            Ok(target) => target,
            Err(text) => return fail(text),
        },
    };
    println!("Waiting for the debugger");
    let Some(link) = listener.accept(|| target.alive()) else {
        target.kill();
        return fail("The program ended before a debugger came.");
    };
    drop(listener);
    process::exit(server::run(link, target));
}

fn launch(command: &str, linux: Option<&str>) -> Result<Target, &'static str> {
    let (path, args) = command.split_once(' ').unwrap_or((command, ""));
    if !debug::await_program(linux.unwrap_or(""), linux.is_some()) {
        return Err("You may not debug programs.");
    }
    // Programs expect their own name first.
    let mut line = String::from(path);
    if !args.is_empty() {
        line.push(' ');
        line.push_str(args);
    }
    let child = process::spawn_here(path, &line);
    if child == u32::MAX {
        return Err("The program cannot be started.");
    }
    loop {
        if let Some(leader) = debug::awaited() {
            return Ok(Target::launched(leader, child));
        }
        if process::try_waitpid(child) != process::STILL_RUNNING {
            return Err("The program ended before it could be stopped.");
        }
        process::sleep(5);
    }
}

fn usage() {
    println!("{}", USAGE);
    process::exit(2);
}

fn fail(text: &str) {
    println!("{}", text);
    process::exit(1);
}

/// Lower-case hex digits of the bytes, in order.
fn hex(data: &[u8], out: &mut String) {
    for b in data {
        for n in [b >> 4, b & 15] {
            out.push(char::from_digit(n as u32, 16).unwrap());
        }
    }
}

fn unhex(text: &[u8]) -> Option<Vec<u8>> {
    let digit = |c: u8| (c as char).to_digit(16).map(|d| d as u8);
    text.chunks(2).map(|c| Some(digit(c[0])? << 4 | digit(*c.get(1)?)?)).collect()
}
