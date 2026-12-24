//! Records what a program spends its time on.
//!
//! The file grows while the program runs, so it can be used whenever the
//! recording ends. It starts with `HEAD`. Then come blocks, each with its kind
//! and size as 32-bit numbers:
//!
//! 1. samples, as `anyos_std::debug::record_samples` gives them
//! 2. totals of system calls so far, the last block counts
//! 3. mapped program files, the last block counts
//! 4. time in milliseconds and memory in KiB, both with 32 bits
//! 5. number and name of each system call, for programs of anyOS itself
//! 8. system calls one by one, `anyos_std::debug::CallSpan`
//! 9. calls that had not returned, the last block counts
//! 10. number and name of each thread, one line each, the last one counts
#![no_std]
#![no_main]

use anyos_std::{debug, fs, println, process, sys, vec, String, Vec};

anyos_std::entry!(main);

const HEAD: &[u8] = b"anyOSprofile 1\n\0";
const SAMPLES: u32 = 1;
const TOTALS: u32 = 2;
const FILES: u32 = 3;
const MEMORY: u32 = 4;
const NAMES: u32 = 5;
const CALLS: u32 = 8;
const OPEN_CALLS: u32 = 9;
const THREADS: u32 = 10;

/// Milliseconds between two looks at the memory.
const LOOK: u32 = 10;
/// Looks between two at the recording.
const ROUND: u32 = 5;
/// Rounds between two looks at the files and system calls.
const SELDOM: u32 = 10;
const LARGEST: usize = 64 * 1024 * 1024;

const USAGE: &str = "profiler - Record what a program spends its time on

Usage: profiler FILE PROGRAM [ARGUMENTS]
       profiler FILE --linux NAME PROGRAM [ARGUMENTS]

  FILE            Where to write the recording
  --linux NAME    Record the Linux program NAME that PROGRAM starts";

struct Recording {
    fd: u32,
    size: usize,
    leader: u32,
    native: bool,
    start: u32,
    buffer: Vec<u8>,
    files: Vec<u8>,
    threads: Vec<(u32, String)>,
    /// The calls that had not returned at the last look.
    open: Vec<u8>,
}

impl Recording {
    fn block(&mut self, kind: u32, data: &[u8]) -> bool {
        let head = [kind.to_le_bytes(), (data.len() as u32).to_le_bytes()].concat();
        self.size += head.len() + data.len();
        [&head, data].iter().all(|part| write(self.fd, part))
    }

    fn name(&mut self, tid: u32, name: &str) {
        match self.threads.iter_mut().find(|(known, _)| *known == tid) {
            Some((_, known)) => *known = String::from(name),
            None => self.threads.push((tid, String::from(name))),
        }
    }

    /// Memory comes and goes between two rounds.
    fn memory(&mut self) -> bool {
        let mut info = debug::ThreadInfoEx::default();
        if !debug::thread_info_ex(self.leader, &mut info) || info.user_pages == 0 {
            return true;
        }
        let memory = [sys::uptime_ms().wrapping_sub(self.start), info.user_pages.saturating_mul(4)];
        self.block(MEMORY, &memory.map(u32::to_le_bytes).concat())
    }

    /// False if the file cannot grow any more.
    fn round(&mut self, all: bool, ended: bool) -> bool {
        let mut buffer = core::mem::take(&mut self.buffer);
        let mut good = true;
        if let Some(n @ 1..) = debug::record_samples(self.leader, &mut buffer) {
            good &= self.block(SAMPLES, &buffer[..n]);
        }
        if let Some(n @ 1..) = debug::record_calls(self.leader, false, &mut buffer) {
            good &= self.block(CALLS, &buffer[..n]);
        }
        // Threads may be short-lived and get their name after their start.
        if !ended {
            for (tid, _) in debug::threads(self.leader) {
                let mut info = debug::ThreadInfoEx::default();
                if debug::thread_info_ex(tid, &mut info) {
                    let name = info.name.split(|b| *b < b' ').next().unwrap_or(&[]);
                    self.name(tid, &String::from_utf8_lossy(name));
                }
            }
            if let Some(n) = debug::record_calls(self.leader, true, &mut buffer) {
                self.open = buffer[..n].to_vec();
            }
        }
        // The threads of an ended program are gone, those before it are known.
        if all {
            let open = core::mem::take(&mut self.open);
            good &= self.block(OPEN_CALLS, &open);
            self.open = open;
            if let Some(n) = debug::record_ended(self.leader, &mut buffer) {
                for line in String::from_utf8_lossy(&buffer[..n]).lines() {
                    if let Some((Ok(tid), name)) = line.split_once(' ').map(|(tid, name)| (tid.parse(), name)) {
                        self.name(tid, name);
                    }
                }
            }
            let threads: String = self.threads.iter().map(|(tid, name)| anyos_std::format!("{tid} {name}\n")).collect();
            good &= self.block(THREADS, threads.as_bytes());
            if let Some(n) = debug::record_totals(self.leader, &mut buffer) {
                good &= self.block(TOTALS, &buffer[..n]);
            }
            if self.native {
                if let Some(n @ 1..) = debug::record_names(self.leader, &mut buffer) {
                    good &= self.block(NAMES, &buffer[..n]);
                }
            }
            if let Some(n @ 1..) = debug::record_files(self.leader, &mut buffer) {
                if self.files != buffer[..n] {
                    self.files = buffer[..n].to_vec();
                    good &= self.block(FILES, &buffer[..n]);
                }
            }
        }
        self.buffer = buffer;
        good && self.size < LARGEST
    }
}

fn write(fd: u32, mut data: &[u8]) -> bool {
    while !data.is_empty() {
        match fs::write(fd, data) {
            0 | u32::MAX => return false,
            n => data = &data[(n as usize).min(data.len())..],
        }
    }
    true
}

fn main() {
    let mut buf = [0u8; anyos_std::process::ARGS_MAX];
    let Some((file, mut command)) = process::args(&mut buf).trim().split_once(' ') else {
        println!("{}", USAGE);
        process::exit(2);
    };
    let mut linux = None;
    if let Some((name, tail)) = command.trim_start().strip_prefix("--linux ").and_then(|c| c.trim_start().split_once(' ')) {
        linux = Some(name);
        command = tail;
    }
    let fd = fs::open(file, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    if fd == u32::MAX || !write(fd, HEAD) {
        fail("The recording cannot be written.");
    }
    let (leader, child) = match debug::launch(command.trim_start(), linux) {
        Ok(started) => started,
        Err(text) => fail(text),
    };
    if !debug::set_recording(leader, true) {
        debug::detach(leader);
        fail("There is not enough memory for a recording.");
    }
    let start = sys::uptime_ms();
    let mut recording = Recording { fd, size: 0, leader, native: linux.is_none(), start, buffer: vec![0; 1024 * 1024], files: Vec::new(), threads: Vec::new(), open: Vec::new() };
    let (mut look, mut round) = (0, 0);
    loop {
        let mut event = debug::DebugEvent::default();
        let kind = debug::wait_event(leader, &mut event, LOOK);
        let ended = matches!(kind, debug::EVENT_EXIT | u32::MAX);
        if kind != 0 && !ended {
            // Nothing is debugged here. The program gets its own faults.
            debug::resume(event.tid, 0);
        }
        let mut good = recording.memory();
        look += 1;
        if good && !ended && look != 1 && look % ROUND != 0 {
            continue;
        }
        round += 1;
        // The first files are known soon, for short programs.
        good &= recording.round(ended || round == 1 || round % SELDOM == 0, ended);
        if ended {
            break;
        }
        if !good {
            println!("The recording ends here, the file is full. The program runs on.");
            break;
        }
    }
    debug::detach(leader);
    fs::close(fd);
    process::exit(process::waitpid(child));
}

fn fail(text: &str) -> ! {
    println!("{}", text);
    process::exit(1);
}
