//! CPU class is an optional placement hint, never a constraint.
use core::sync::atomic::{AtomicU64, Ordering};

static FAST: AtomicU64 = AtomicU64::new(0);
static EFFICIENT: AtomicU64 = AtomicU64::new(0);

#[cfg(all(target_arch = "x86_64", not(test)))]
pub(super) fn detect(cpu: usize) {
    use crate::arch::x86::cpuid::{cpuid, vendor};
    let class = match &vendor()[..12] {
        b"GenuineIntel" if cpuid(0, 0).0 >= 0x1a && cpuid(7, 0).3 & (1 << 15) != 0 => {
            match cpuid(0x1a, 0).0 >> 24 {
                0x40 => &FAST,
                0x20 => &EFFICIENT,
                _ => return,
            }
        }
        b"AuthenticAMD" if cpuid(0x80000000, 0).0 >= 0x80000026 => {
            let (flags, kind, _, _) = cpuid(0x80000026, 0);
            if flags & (1 << 30) == 0 {
                return;
            }
            match kind >> 28 {
                0 => &FAST,
                1 | 2 => &EFFICIENT,
                _ => return,
            }
        }
        _ => return,
    };
    class.fetch_or(1 << cpu, Ordering::Relaxed);
}

pub(super) fn preferred(batch: bool, interactive: bool) -> u64 {
    if !batch && !interactive {
        return 0;
    }
    let fast = FAST.load(Ordering::Relaxed);
    let efficient = EFFICIENT.load(Ordering::Relaxed);
    if fast == 0 || efficient == 0 {
        0
    } else if batch {
        efficient
    } else {
        fast
    }
}

/// A free slower core beats a busy faster one. On ties, class precedes
/// NUMA distance. Keeping forbidden CPUs at MAX avoids score overflow.
pub(super) fn score(cpu: usize, allowed: u64, preferred: u64, load: usize) -> usize {
    if allowed & (1 << cpu) == 0 {
        return usize::MAX;
    }
    2 * load + usize::from(preferred != 0 && preferred & (1 << cpu) == 0)
}
