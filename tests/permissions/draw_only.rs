// SPDX-License-Identifier: MIT
//! Guest probe: after `process::draw_only` a program keeps what it has open and
//! gets nothing else, also in a thread that ran before. Run it as an ordinary
//! user. With `free` it does the same without the call, so every line that
//! begins with "refused" has to fail then.
#![no_std]
#![no_main]
use anyos_std::{format, fs, ipc, net, println, process, String};
use core::sync::atomic::{AtomicU32, Ordering::SeqCst};
anyos_std::entry!(main);

/// The call and the format of its answer, from libgpu_abi.
const GPU_VIDEO: u32 = 522;
const VIDEO_VERSION: u64 = 1;
const INFO_BYTES: usize = 32;
const FILE: &str = "/System/bin/true";
static GO: AtomicU32 = AtomicU32::new(0);
static OPENED: AtomicU32 = AtomicU32::new(9);

fn opens() -> bool {
    let fd = fs::open(FILE, 0);
    if fd == u32::MAX {
        return false;
    }
    fs::close(fd);
    true
}

fn waits() {
    while GO.load(SeqCst) == 0 {
        process::sleep(5);
    }
    OPENED.store(opens() as u32, SeqCst);
}

/// All arguments are zero, except for the query of video adapters.
fn call(number: u32, buffer: u64, bytes: u64, version: u64) -> u32 {
    let result: u64;
    unsafe {
        core::arch::asm!("push rbx", "xor ebx, ebx", "syscall", "pop rbx", inlateout("rax") number as u64 => result,
            in("r10") 0u64, in("rdx") buffer, in("rsi") bytes, in("rdi") version, out("rcx") _, out("r11") _, options());
    }
    result as u32
}

fn main() {
    let mut buffer = [0u8; 256];
    let args = String::from(process::args(&mut buffer).trim());
    let words: anyos_std::Vec<&str> = args.split_whitespace().collect();
    let free = words.contains(&"free");
    // The first program owns memory whose number the second one knows.
    let Some(memory) = words.iter().find_map(|w| w.parse::<u32>().ok()) else {
        let memory = ipc::shm_create(4096);
        let child = process::spawn("/System/bin/draw-only", &format!("draw-only {} {}", memory, if free { "free" } else { "" }));
        println!("DRAW_ONLY ended {}", process::waitpid(child));
        ipc::shm_destroy(memory);
        return;
    };
    let mut failed = 0;
    let mut check = |name: &str, ok: bool| {
        println!("DRAW_ONLY {} {}", if ok { "ok" } else { "FAILED" }, name);
        failed += !ok as u32;
    };
    let path = format!("/tmp/draw-only-{}", process::getpid());
    let kept = fs::open(&path, fs::O_WRITE | fs::O_CREATE | fs::O_TRUNC);
    check("a file before", kept != u32::MAX && opens());
    let Ok(_before) = process::Thread::spawn(waits, "before") else { return println!("DRAW_ONLY no thread") };
    if !free {
        check("the kernel can do it", process::draw_only());
    }
    GO.store(1, SeqCst);
    let opened = || {
        // `join` is one of the refused calls.
        for _ in 0..200 {
            if OPENED.load(SeqCst) != 9 {
                break;
            }
            process::sleep(5);
        }
        OPENED.swap(9, SeqCst)
    };
    check("refused: a file in a thread from before", opened() == 0);
    let after = process::Thread::spawn(waits, "after");
    check("a new thread", after.is_ok());
    check("refused: a file in a new thread", opened() == 0);
    check("refused: a file", !opens());
    check("refused: memory of another program", matches!(ipc::shm_map(memory), 0 | u32::MAX));
    check("refused: new shared memory", matches!(ipc::shm_create(4096), 0 | u32::MAX));
    check("refused: a program", matches!(process::spawn("/System/bin/true", "true"), 0 | u32::MAX));
    check("refused: a listener", net::tcp_listen(45_454, 1) == u32::MAX);
    check("what is open", fs::write(kept, b"kept") == 4 && fs::close(kept) == 0);
    check("memory and time", anyos_std::vec![1u8; 9 << 20].iter().all(|b| *b == 1) && anyos_std::sys::uptime_ms() > 0);
    if !free {
        // Calls without an effect of their own even with zeros, and those that end this program.
        let kept = [1, 2, 3, 5, 6, 7, 8, 9, 14, 15, 246];
        let mut answered = 0;
        for number in (1..2048).chain([100_000, u32::MAX]) {
            if !kept.contains(&number) && call(number, 0, 0, 0) != u32::MAX {
                answered += 1;
                println!("DRAW_ONLY answers {}", number);
            }
        }
        // The rest of the list in `kernel/src/task/draw_only.rs`.
        check(&format!("refused: every other number, {} answer", answered), answered <= 32 - kept.len());
        check("no way back", process::draw_only());
    }
    // Asked with these arguments, the kernel used to answer before it looked at
    // the list. A computer without such an adapter refuses it anyway, so the
    // log has to say "DENIED: gpu_video". It has one line in a second.
    process::sleep(1500);
    let mut info = [0u8; INFO_BYTES];
    let answer = call(GPU_VIDEO, info.as_mut_ptr() as u64, INFO_BYTES as u64, VIDEO_VERSION);
    check("refused or missing: the video adapters", answer == u32::MAX);
    println!("DRAW_ONLY done failures={}", failed);
}
