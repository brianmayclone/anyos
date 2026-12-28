//! Debug server: lets GDB control programs through its remote protocol.
#![no_std]
#![no_main]

mod server;
mod target;

use anyos_std::{debug, println, process};
use libgdbremote::link::Listener;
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
  --port NUMBER   Wait at this port of 127.0.0.1. Only programs of the same
                  user on this computer can connect. GDB in the Linux
                  environment needs --sibling-socket if you are root.
  --linux NAME    Debug the Linux program NAME that PROGRAM starts
  --attach ID     Debug a program that already runs";

fn main() {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let mut rest = process::args(&mut buf).trim();
    let mut listener = None;
    let mut port = None;
    let mut linux = None;
    let mut attach = None;
    while let Some((option, tail)) = rest.split_once(' ').filter(|o| o.0.starts_with("--")) {
        let (value, tail) = tail.trim_start().split_once(' ').unwrap_or((tail.trim(), ""));
        match option {
            "--socket" => listener = Listener::socket(value, false),
            "--sibling-socket" => listener = Listener::socket(value, true),
            "--port" => {
                port = Some(value);
                listener = value.parse().ok().and_then(Listener::port);
            }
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
        None => match debug::launch(rest, linux) {
            Ok((leader, child)) => Target::launched(leader, child),
            Err(text) => return fail(text),
        },
    };
    match port {
        Some(port) => {
            println!("Waiting for the debugger at 127.0.0.1:{}", port);
            println!("Other computers cannot connect. For GDB in the Linux environment");
            println!("use --sibling-socket.");
        }
        None => println!("Waiting for the debugger"),
    }
    let Some(link) = listener.accept(|| target.alive()) else {
        target.kill();
        return fail("The program ended before a debugger came.");
    };
    drop(listener);
    process::exit(server::run(link, target));
}

fn usage() {
    println!("{}", USAGE);
    process::exit(2);
}

fn fail(text: &str) {
    println!("{}", text);
    process::exit(1);
}
