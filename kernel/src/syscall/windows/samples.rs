//! Where Windows programs compute, for the verbose log. The timer notes the
//! 64 KiB block of the interrupted instruction and the report adds the blocks
//! up per module. No address inside a module is kept. Inside the kernel it
//! notes the place, for `tests/compat/kernel_samples.py`. Everything below can run
//! in an interrupt except the report, so it uses no lock and no memory.
use super::WXE_PROCESSES;
use alloc::{string::String, vec::Vec};
use core::fmt::Write;
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering::Relaxed};

const PLACES: usize = 16384;
const PROBES: usize = 16;
const BLOCK: u32 = 16;
const MODULES: usize = 24;
const PROCESSES: usize = 3;
/// Block of samples taken inside the kernel. Programs cannot map block 0.
const KERNEL: u64 = 0;
/// Kernel places are 64 bytes apart.
const PLACE: u32 = 6;
const HIGHER_HALF: u64 = 0xffff_ffff_8000_0000;
const KERNEL_PLACES: usize = 400;

static KEYS: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];
static COUNTS: [AtomicU32; PLACES] = [const { AtomicU32::new(0) }; PLACES];
static KERNEL_KEYS: [AtomicU64; PLACES] = [const { AtomicU64::new(0) }; PLACES];
static KERNEL_COUNTS: [AtomicU32; PLACES] = [const { AtomicU32::new(0) }; PLACES];

/// Whether to measure. Once the verbose log was on, measuring goes on while
/// it is switched off, so that writing messages need not disturb a run.
pub(super) fn active() -> bool {
    static STARTED: AtomicBool = AtomicBool::new(false);
    if crate::drivers::serial::is_verbose() {
        STARTED.store(true, Relaxed);
        return true;
    }
    STARTED.load(Relaxed)
}

/// Page directories are page-aligned and lie below 2^44, user blocks below 2^31.
fn key(pd: u64, block: u64) -> u64 {
    (pd >> 12 & 0xffff_ffff) << 31 | block & 0x7fff_ffff
}

fn count(keys: &[AtomicU64], counts: &[AtomicU32], key: u64) {
    let first = (key.wrapping_mul(0x9e37_79b9_7f4a_7c15) >> 40) as usize;
    for i in 0..PROBES {
        let at = (first + i) % keys.len();
        let found = keys[at].load(Relaxed);
        if found == key || found == 0 && match keys[at].compare_exchange(0, key, Relaxed, Relaxed) {
            Ok(_) => true,
            Err(other) => other == key,
        } {
            counts[at].fetch_add(1, Relaxed);
            return;
        }
    }
}

/// Called by the timer on each processor that runs a user process.
pub(crate) fn tick(user: bool, rip: u64) {
    if active() {
        let pd = crate::memory::virtual_mem::current_cr3() & 0x000f_ffff_ffff_f000;
        count(&KEYS, &COUNTS, key(pd, if user { rip >> BLOCK } else { KERNEL }));
        if !user {
            count(&KERNEL_KEYS, &KERNEL_COUNTS, key(pd, rip.wrapping_sub(HIGHER_HALF) >> PLACE));
        }
    }
}

/// Samples of one process as (block, count).
fn of(pd: u64, keys: &[AtomicU64], counts: &[AtomicU32]) -> Vec<(u64, u32)> {
    keys.iter().zip(counts).filter_map(|(k, n)| {
        let k = k.load(Relaxed);
        (k != 0 && k >> 31 == key(pd, 0) >> 31).then(|| (k & 0x7fff_ffff, n.load(Relaxed)))
    }).collect()
}

/// Sums per module, largest first. `modules` holds (base, size, name).
fn sums<'a>(samples: &[(u64, u32)], modules: &[(u64, u64, &'a str)]) -> Vec<(&'a str, u32)> {
    let mut sums: Vec<(&str, u32)> = Vec::new();
    for &(block, n) in samples {
        let at = block << BLOCK;
        let name = if block == KERNEL { "kernel" } else {
            modules.iter().find(|m| at + (1 << BLOCK) > m.0 && at < m.0 + m.1).map_or("generated code", |m| m.2)
        };
        match sums.iter_mut().find(|s| s.0 == name) {
            Some(sum) => sum.1 += n,
            None => sums.push((name, n)),
        }
    }
    sums.sort_unstable_by_key(|s| core::cmp::Reverse(s.1));
    sums
}

fn line(name: &str, pd: u64, samples: &[(u64, u32)], modules: &[(u64, u64, &str)]) -> String {
    let mut line = String::new();
    let total: u32 = samples.iter().map(|s| s.1).sum();
    let _ = write!(line, "wxe samples: {name} {pd:#x} total={total}");
    for (module, n) in sums(samples, modules).into_iter().take(MODULES) {
        let _ = write!(line, " {module}={n}");
    }
    line
}

/// Name the processes that computed most and the modules they did it in.
pub(super) fn report() {
    report_where(|_, total| total != 0);
}

fn report_where(wanted: impl Fn(u64, u32) -> bool) {
    let mut lines = Vec::new();
    if let Some(table) = WXE_PROCESSES.try_lock() {
        for process in table.iter() {
            let samples = of(process.pd, &KEYS, &COUNTS);
            let total: u32 = samples.iter().map(|s| s.1).sum();
            if !wanted(process.pd, total) {
                continue;
            }
            let modules: Vec<_> = process.modules.iter().map(|m| (m.base, u64::from(m.size), m.name.as_str())).collect();
            let name = process.modules.first().map_or("?", |m| m.name.as_str());
            lines.push((total, process.pd, line(name, process.pd, &samples, &modules)));
        }
    }
    lines.sort_unstable_by_key(|l| core::cmp::Reverse(l.0));
    for (at, (_, pd, line)) in lines.into_iter().take(PROCESSES).enumerate() {
        crate::serial_println!("{}", line);
        if at == 0 {
            let mut places = of(pd, &KERNEL_KEYS, &KERNEL_COUNTS);
            places.sort_unstable_by_key(|p| core::cmp::Reverse(p.1));
            let mut line = String::new();
            for (place, n) in places.into_iter().take(KERNEL_PLACES) {
                let _ = write!(line, " {:x}={n}", place << PLACE);
            }
            crate::serial_println!("wxe kernel samples: {pd:#x}{}", line);
            super::frees::report(pd);
        }
    }
}

/// The last word on a process that computed for a second or more. Then its
/// samples go, as its page directory gets a new owner. A gap in the table may
/// give a block a second place, which the sums add up as well.
pub(super) fn ended(pd: u64) {
    if !active() {
        return;
    }
    if crate::drivers::serial::is_verbose() {
        report_where(|p, total| p == pd && total >= 1000);
    }
    super::frees::ended(pd);
    for (k, n) in KEYS.iter().zip(&COUNTS).chain(KERNEL_KEYS.iter().zip(&KERNEL_COUNTS)) {
        let found = k.load(Relaxed);
        if found != 0 && found >> 31 == key(pd, 0) >> 31 {
            n.store(0, Relaxed);
            k.store(0, Relaxed);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_add_up_per_module() {
        let modules = [(0x1_8000_0000, 0x2_0000, "a.dll"), (0x7ff0_0000_1000, 0x1000, "b.dll")];
        let samples = [(0x1_8000, 3), (0x1_8001, 4), (0x1_8002, 5), (0x7ff0_0000, 2), (KERNEL, 1)];
        assert_eq!(sums(&samples, &modules), [("a.dll", 7), ("generated code", 5), ("b.dll", 2), ("kernel", 1)]);
    }

    #[test]
    fn a_full_table_drops_samples_and_equal_ones_share_a_place() {
        let keys = [const { AtomicU64::new(0) }; 4];
        let counts = [const { AtomicU32::new(0) }; 4];
        for block in 0..9 {
            count(&keys, &counts, key(0x5000, block));
            count(&keys, &counts, key(0x5000, block));
        }
        assert!(counts.iter().all(|n| n.load(Relaxed) == 2));
        assert_ne!(key(0x5000, 1), key(0x6000, 1));
    }
}
