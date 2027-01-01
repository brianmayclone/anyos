// SPDX-License-Identifier: MIT
//! `live_start ORDER`: hand an order to the kernel and start that driver in the
//! running system. For test drivers without a signature, which `driverctl`
//! refuses. `live_start alone ORDER` stops the compositor meanwhile, which then
//! cannot follow. `live_start card ORDER` goes the way of `driverctl` instead,
//! with its rule and its record, `live_start yes ORDER` stores a yes first.
//! `live_start stop ORDER` ends the driver of that card, once it has started.
//! `live_start stop now ORDER` does not wait for that.
//! `live_start two ORDER ORDER` starts two cards at the same time, as with `yes`, and
//! `live_start end ORDER ORDER` stops two at the same time.
//! `live_start quick ORDER` starts the driver and asks for a stop 1.5 seconds later, whatever
//! the driver does then.
//! `live_start after SECONDS stop ORDER` waits before that, for a program that hangs and
//! takes the keyboard with it.
#![no_std]
#![no_main]
use anyos_std::{debug, fs, println, process, sys, Vec};
use libdevices::{cards, display};

anyos_std::entry!(main);

/// Stop every process of the compositor. There is more than one.
fn stop_compositor() -> Vec<u32> {
    let all = sys::threads().unwrap_or_default();
    let named = all.chunks_exact(sys::THREAD_RECORD).filter(|t| t[8..].starts_with(b"compositor\0"));
    // Only the first thread of a process can be taken, the others are refused.
    let taken: Vec<u32> =
        named.filter_map(|t| debug::attach(u32::from_le_bytes([t[0], t[1], t[2], t[3]]))).collect();
    for &tid in &taken {
        // It stops at its next way out of the kernel.
        let mut event = debug::DebugEvent::default();
        let kind = debug::wait_event(tid, &mut event, 5000);
        println!("stopped {}: event {}, {:?}", tid, kind, debug::threads(tid));
    }
    taken
}

/// Like `driverctl`, only without the signature that a test driver does not have
fn as_driverctl(order: &str, at: [u8; 3], yes: bool) -> ! {
    let hex = |text: &str| u16::from_str_radix(text, 16).unwrap_or(0);
    let words: Vec<&str> = order.split_ascii_whitespace().collect();
    let [_, id, board, revision, digest, ..] = words[..] else { process::exit(2) };
    let pair = |text: &str| text.split_once(':').map_or([0; 2], |(a, b)| [hex(a), hex(b)]);
    let ([vendor, device], [subsystem, maker]) = (pair(id), pair(board));
    let card = libinf::Hardware {
        usb: false, vendor, device, subsystem: Some([maker, subsystem]), revision: hex(revision),
    };
    let mut sum = [0; 32];
    for (i, byte) in sum.iter_mut().enumerate() {
        *byte = digest.get(2 * i..2 * i + 2).map_or(0, hex) as u8;
    }
    if yes && !cards::answer(at, [vendor, device], sum, display::Answer::Yes) {
        process::exit(3);
    }
    println!("usable: {}", sys::windows_display_usable(at));
    println!("attempt: {:?}", display::attempt(at, &card, sum));
    println!("status: {:?}", sys::windows_driver_status(at));
    process::exit(0)
}

fn main() {
    let mut buf = [0u8; process::ARGS_MAX];
    let line = process::args(&mut buf).trim();
    let line = match line.strip_prefix("after ").and_then(|rest| rest.split_once(' ')) {
        Some((seconds, rest)) => {
            let Ok(seconds) = seconds.parse::<u32>() else { process::exit(2) };
            (0..seconds).for_each(|_| process::sleep(1000));
            rest
        }
        None => line,
    };
    if let Some((what @ ("two" | "end"), rest)) = line.split_once(' ') {
        let start = what == "two";
        let what = if start { "yes" } else { "stop" };
        let mut all = Vec::new();
        for order in rest.split(' ') {
            all.push(process::spawn("/System/bin/live_start", &anyos_std::format!("live_start {what} {order}")));
            // Both starts write the same file for the kernel.
            if start {
                process::sleep(1000);
            }
        }
        for tid in all {
            process::waitpid(tid);
        }
        process::exit(0);
    }
    let (line, card) = match line.split_once(' ') {
        Some(("card", rest)) => (rest, Some(false)),
        Some(("yes", rest)) => (rest, Some(true)),
        _ => (line, None),
    };
    let (line, stop) = line.strip_prefix("stop ").map_or((line, false), |rest| (rest, true));
    let (line, now) = line.strip_prefix("now ").map_or((line, false), |rest| (rest, true));
    let (line, quick) = line.strip_prefix("quick ").map_or((line, false), |rest| (rest, true));
    let (path, alone) = line.strip_prefix("alone ").map_or((line, false), |rest| (rest, true));
    let Ok(order) = fs::read_to_string(path) else { process::exit(2) };
    // `bb:dd.f` in hexadecimal digits
    let part = |r: core::ops::Range<usize>| order.get(r).and_then(|t| u8::from_str_radix(t, 16).ok());
    let (Some(bus), Some(slot), Some(function)) = (part(0..2), part(3..5), part(6..7)) else { process::exit(2) };
    if stop {
        // After its start a driver is still tested, or already stops its card itself. Older
        // kernels cut it off if somebody asks for a stop meanwhile.
        for _ in 0..if now { 0 } else { 225 } {
            let status = sys::windows_driver_status([bus, slot, function]);
            if status.is_none_or(|[_, text]| text != "starting") {
                break;
            }
            process::sleep(200);
        }
        let stopped = sys::stop_windows_display([bus, slot, function]);
        println!("stopped: {}", stopped);
        process::exit(!stopped as u32);
    }
    if let Some(yes) = card {
        as_driverctl(&order, [bus, slot, function], yes);
    }
    if fs::write_bytes("/System/Drivers/nt.display", order.as_bytes()).is_err() {
        process::exit(3);
    }
    let stopped = if alone { stop_compositor() } else { Vec::new() };
    if alone && stopped.is_empty() {
        process::exit(4);
    }
    let result = sys::start_windows_driver([bus, slot, function]);
    for tid in stopped {
        debug::detach(tid);
    }
    println!("live start: {}", result);
    if quick {
        process::sleep(1500);
        println!("stopped: {}", sys::stop_windows_display([bus, slot, function]));
    }
    println!("status: {:?}", sys::windows_driver_status([bus, slot, function]));
    process::exit((result != 0) as u32);
}
