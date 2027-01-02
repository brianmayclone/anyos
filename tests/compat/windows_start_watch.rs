// SPDX-License-Identifier: MIT
//! Run a trusted test plan in a disposable offline guest. Each line in
//! /start-plan contains ID, timeout in seconds and WXE arguments, tab separated.
//! Only the direct WXE process is supervised. The host checks the screenshots.
#![no_std]
#![no_main]

use anyos_std::{format, fs, println, process, sys};

anyos_std::entry!(main);

fn run(id: &str, args: &str, limit: u32) {
    println!("STARTCHECK begin {id}");
    let tid = process::spawn_here("/System/bin/wxe", &format!("wxe {args}"));
    if tid == 0 || tid >= process::STOPPED {
        println!("STARTCHECK end {id} error");
        return;
    }
    let start = sys::uptime_ms();
    loop {
        match process::try_waitpid(tid) {
            process::STILL_RUNNING | process::STOPPED => {}
            u32::MAX => return println!("STARTCHECK end {id} error"),
            code => return println!("STARTCHECK end {id} {code}"),
        }
        if sys::uptime_ms().wrapping_sub(start) >= limit {
            process::kill(tid);
            let stop = sys::uptime_ms();
            while matches!(process::try_waitpid(tid), process::STILL_RUNNING | process::STOPPED) {
                if sys::uptime_ms().wrapping_sub(stop) > 5000 {
                    println!("STARTCHECK end {id} error");
                    process::exit(3);
                }
                process::sleep(100);
            }
            println!("STARTCHECK end {id} timeout");
            return;
        }
        process::sleep(100);
    }
}

fn main() {
    let Ok(plan) = fs::read_to_string("/start-plan") else {
        process::exit(1);
    };
    for line in plan.lines() {
        let mut fields = line.splitn(3, '\t');
        let id = fields.next().unwrap_or_default();
        let seconds = fields.next().and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
        let args = fields.next().unwrap_or_default();
        if id.is_empty()
            || id.len() > 64
            || !id.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
            || !(1..=3600).contains(&seconds)
            || args.is_empty()
            || args.contains(['\0', '\t', '\r'])
            || args.len() + 4 >= process::ARGS_MAX
        {
            process::exit(2);
        }
        run(id, args, seconds * 1000);
        process::sleep(1000);
    }
}
