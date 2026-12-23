//! Runs a Linux program that uses the driver under test. Its output goes to
//! the kernel log, one line at a time and marked with `[program] `.
use super::services;
use crate::{
    fs::{file::FileFlags, vfs},
    ipc::pipe,
    task::{
        loader::{self, SpawnStdio},
        scheduler,
    },
};
use alloc::{string::String, vec::Vec};

const FILE: &str = "/System/bin/driver-program";
const LINE: usize = 1000;
const RUNNING: u32 = u32::MAX - 1;

/// Returns when the program has ended, or was ended because `stop` says so.
pub(super) fn run(program: &[u8], arguments: &str, stop: fn() -> bool) {
    if let Err(error) = store(program) {
        crate::serial_println!("Program: cannot be stored, {:?}", error);
        return;
    }
    let output = pipe::create("driver-program");
    let stdio = SpawnStdio { stdout_pipe: output, ..SpawnStdio::NONE };
    match loader::load_and_run_linux_with_args_stdio(FILE, "driver-program", arguments, stdio) {
        Ok(id) => follow(id, output, stop),
        Err(why) => crate::serial_println!("Program: cannot be started, {}", why),
    }
    pipe::close(output);
}

/// Called for every Linux program before it runs.
pub fn created(path: &str, space: u64) {
    if path == FILE {
        super::host::program_starts(space);
    }
}

fn store(program: &[u8]) -> Result<(), crate::fs::vfs::FsError> {
    let flags = FileFlags { write: true, create: true, truncate: true, ..FileFlags::READ_ONLY };
    let file = vfs::open(FILE, flags)?;
    let mut rest = program;
    let mut result = Ok(());
    while !rest.is_empty() && result.is_ok() {
        match vfs::write(file, &rest[..rest.len().min(64 << 10)]) {
            Ok(0) => result = Err(vfs::FsError::NoSpace),
            Ok(n) => rest = &rest[n..],
            Err(error) => result = Err(error),
        }
    }
    vfs::close(file).and(result)
}

fn follow(id: u32, output: u32, stop: fn() -> bool) {
    let mut line = Vec::new();
    let mut ended = false;
    loop {
        // Asked before the last output is read, so that none is lost.
        let code = scheduler::try_waitpid(id);
        let mut bytes = [0; 512];
        loop {
            let n = pipe::read(output, &mut bytes) as usize;
            if n == 0 || n > bytes.len() {
                break;
            }
            bytes[..n].iter().for_each(|&b| put(&mut line, b));
        }
        if code < u32::MAX - 2 || code == u32::MAX {
            if !line.is_empty() {
                put(&mut line, b'\n');
            }
            return match scheduler::linux_exit_info(code) {
                _ if ended => crate::serial_println!("Program: was stopped"),
                // How the kernel ends a thread after a fault.
                (1, code @ 129..=159) if super::host::program_failed() => {
                    crate::serial_println!("Program: ended by signal {}", code - 128)
                }
                (1, code) => crate::serial_println!("Program: ended with code {}", code),
                (_, signal) => crate::serial_println!("Program: ended by signal {}", signal),
            };
        }
        if !ended && stop() {
            ended = true;
            scheduler::kill_thread(id);
        }
        services::ak_sleep_us(if code == RUNNING { 10_000 } else { 50_000 });
    }
}

fn put(line: &mut Vec<u8>, byte: u8) {
    if byte != b'\n' {
        line.push(byte);
    }
    if byte == b'\n' || line.len() >= LINE {
        crate::serial_println!("[program] {}", String::from_utf8_lossy(line));
        line.clear();
    }
}
