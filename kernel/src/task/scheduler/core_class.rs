//! CPU class is an optional placement hint, never a constraint. So is the
//! knowledge which CPUs are threads of one core and share its units.
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering};

/// Number of the core of each CPU plus one, 0 unknown
static CORE: [AtomicU32; super::MAX_CPUS] = [const { AtomicU32::new(0) }; super::MAX_CPUS];
/// The other threads of its core
static SIBLINGS: [AtomicU64; super::MAX_CPUS] = [const { AtomicU64::new(0) }; super::MAX_CPUS];

#[cfg(all(target_arch = "x86_64", not(test)))]
fn core_number() -> Option<u32> {
    use crate::arch::x86::cpuid::{cpuid, vendor};
    if cpuid(0, 0).0 >= 0x0b {
        let (shift, count, kind, id) = cpuid(0x0b, 0);
        if count & 0xffff != 0 && kind >> 8 & 255 == 1 {
            return Some(id >> (shift & 31));
        }
    }
    if &vendor()[..12] == b"AuthenticAMD" && cpuid(0x8000_0000, 0).0 >= 0x8000_001e
        && cpuid(0x8000_0001, 0).2 & 1 << 22 != 0
    {
        let (id, core, node, _) = cpuid(0x8000_001e, 0);
        let threads = (core >> 8 & 255) + 1;
        return Some((node & 255) << 16 | id / threads);
    }
    None
}

/// Every CPU says once which core it belongs to.
pub(super) fn join(cpu: usize, core: u32) {
    CORE[cpu].store(core + 1, Ordering::SeqCst);
    for other in (0..super::MAX_CPUS.min(64)).filter(|o| *o != cpu) {
        if CORE[other].load(Ordering::SeqCst) == core + 1 {
            SIBLINGS[other].fetch_or(1 << cpu, Ordering::Relaxed);
            SIBLINGS[cpu].fetch_or(1 << other, Ordering::Relaxed);
        }
    }
}

#[inline]
pub(super) fn siblings(cpu: usize) -> u64 {
    SIBLINGS[cpu].load(Ordering::Relaxed)
}

static FAST: AtomicU64 = AtomicU64::new(0);
static EFFICIENT: AtomicU64 = AtomicU64::new(0);

#[cfg(all(target_arch = "x86_64", not(test)))]
pub(super) fn detect(cpu: usize) {
    use crate::arch::x86::cpuid::{cpuid, vendor};
    if let Some(core) = core_number() {
        join(cpu, core);
    }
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
