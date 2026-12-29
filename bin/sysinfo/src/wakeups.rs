//! What keeps the processors from resting, measured over one second.
use alloc::{collections::BTreeMap, format, string::String, vec::Vec};
use anyos_std::{println, sys, wakeups::{Cpu, Wakeups}};



/// Threads and interrupts that are worth a line
const MOST: usize = 5;

pub fn print() {
    let Some(before) = Wakeups::read() else {
        println!("\nWhat keeps the processors from resting: not available to this program");
        return;
    };
    anyos_std::process::sleep(1000);
    let Some(now) = Wakeups::read() else { return };
    let ms = now.ms.saturating_sub(before.ms).max(1);
    let rate = |new: u64, old: u64| new.saturating_sub(old) * 1000 / ms;

    println!("\nFirmware events (per second, since start)");
    println!("  interrupts {}, {}", rate(now.firmware_interrupts, before.firmware_interrupts), now.firmware_interrupts);
    println!("  without a known source {}, {}", rate(now.unclaimed, before.unclaimed), now.unclaimed);
    println!("  rounds of the power worker {}, {}", rate(now.worker_rounds, before.worker_rounds), now.worker_rounds);
    for s in &now.sources {
        let old = before.sources.iter().find(|o| o.number == s.number).map_or(0, |o| o.count);
        println!("  {} {}, {}", source(s.number, s.kind), rate(s.count, old), s.count);
    }
    if now.queries != 0 {
        println!(
            "  controller asked {}, {}: {} answers without a number, {} missing",
            rate(now.queries, before.queries), now.queries, now.empty_answers, now.missing_answers
        );
        let last: Vec<String> = now.answers.iter().map(|a| format!("{:#04x} at {}.{} s", a.number, a.ms / 1000, a.ms % 1000 / 100)).collect();
        println!("  last answers: {}", last.join(", "));
    }

    println!("\nEnds of idle time per second");
    for (i, (cpu, old)) in now.cpus.iter().zip(&before.cpus).enumerate() {
        let part = |state: usize| {
            cpu.idle_us[state].saturating_sub(old.idle_us[state]) / 10 / ms
        };
        let deep: u64 = (1..cpu.idle_us.len()).map(part).sum();
        println!("  CPU {i}: light idle {}%, deep idle {}%{}: {}", part(0).min(100), deep.min(100), why(i, cpu, deep, &now), ends(cpu, old, &now, rate));
    }

    let names = names();
    let old: BTreeMap<u32, u64> = before.threads.iter().map(|t| (t.tid, t.count)).collect();
    let mut threads: Vec<(u64, u32, u32)> = now.threads.iter()
        .map(|t| (rate(t.count, old.get(&t.tid).copied().unwrap_or(0)), t.tid, t.cpu))
        .filter(|(starts, ..)| *starts != 0)
        .collect();
    threads.sort_by(|a, b| b.cmp(a));
    println!("\nThreads that end idle time most often, per second");
    for (starts, tid, cpu) in threads.iter().take(2 * MOST) {
        let mark = if *tid == now.worker { " (serves the firmware)" } else { "" };
        println!("  {starts} {tid} {}{mark}, last on CPU {cpu}", names.get(tid).map_or("ended", |n| n.as_str()));
    }
}

fn source(number: u16, kind: u8) -> String {
    match (number, kind) {
        (256, _) => String::from("power button"),
        (257, _) => String::from("sleep button"),
        (n, 1) => format!("event {n:#04x} (method _L{n:02X})"),
        (n, 2) => format!("event {n:#04x} (method _E{n:02X})"),
        (n, 3) => format!("event {n:#04x} (embedded controller)"),
        (n, _) => format!("event {n:#04x}"),
    }
}

/// Why a CPU does not use the deeper state
fn why(number: usize, cpu: &Cpu, deep: u64, all: &Wakeups) -> &'static str {
    match () {
        _ if all.deep_state == 0 => " (no deeper state on this processor)",
        _ if number == 0 => " (keeps the clock)",
        _ if deep == 0 && !cpu.resting => " (never 3 ms without work)",
        _ => "",
    }
}

fn ends(cpu: &Cpu, old: &Cpu, all: &Wakeups, rate: impl Fn(u64, u64) -> u64) -> String {
    let mut most: Vec<(u64, usize)> = cpu.wakes.iter().zip(&old.wakes).enumerate()
        .map(|(i, (new, old))| (rate(*new, *old), i))
        .filter(|(n, _)| *n != 0)
        .collect();
    most.sort_by(|a, b| b.cmp(a));
    let list: Vec<String> = most.iter().take(MOST)
        .map(|&(n, i)| format!("{} {n}", interrupt(i, i + 1 == cpu.wakes.len(), all)))
        .collect();
    if list.is_empty() { String::from("none") } else { list.join(", ") }
}

fn interrupt(number: usize, last: bool, all: &Wakeups) -> String {
    let name = match number {
        _ if last => "no interrupt",
        0 => "old timer",
        1 => "keyboard",
        9 => "firmware (9)",
        12 => "pointer",
        16 => "timer",
        20 => "memory call",
        21 => "halt call",
        22 => "call from another CPU",
        _ => return match all.owner(number) {
            Some(o) => format!("{:02x}:{:02x}.{} {:04x}:{:04x} ({number})", o.bus, o.device, o.function, o.vendor_id, o.device_id),
            None => format!("interrupt {number}"),
        },
    };
    String::from(name)
}

fn names() -> BTreeMap<u32, String> {
    let records = sys::threads().unwrap_or_default();
    records.chunks_exact(sys::THREAD_RECORD).map(|r| {
        let name = &r[8..32];
        let name = &name[..name.iter().position(|b| *b == 0).unwrap_or(name.len())];
        (u32::from_le_bytes(r[..4].try_into().unwrap()), String::from_utf8_lossy(name).into_owned())
    }).collect()
}
