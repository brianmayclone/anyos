//! Keep programs from steering what the processor runs ahead of time.
//!
//! The processor guesses where indirect jumps go, from jumps it has seen. A
//! program can train these guesses and read traces of what they touched in
//! the kernel or in another program (Spectre). Each measure needs support by
//! the processor or its microcode. Without it things stay as they were.
//!
//! Not covered: Meltdown and MDS on Intel processors before 2019, and the
//! kernel's jumps on processors without one of the lasting modes below.

use super::cpuid::cpuid;
use super::power::{rdmsr, wrmsr};
use super::smp::MAX_CPUS;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

const ARCH_CAPABILITIES: u32 = 0x10a;
const SPEC_CTRL: u32 = 0x48;
const PRED_CMD: u32 = 0x49;
const EFER: u32 = 0xc000_0080;
const AUTOMATIC_IBRS: u64 = 1 << 21;

/// The kernel ignores guesses that programs have trained, for good.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Shield {
    None,
    /// Switched on once in SPEC_CTRL
    Permanent,
    /// AMD since Zen 4, in EFER
    Automatic,
}

struct Leaves {
    /// Leaf 7
    edx7: u32,
    capabilities: u64,
    /// Leaf 0x80000008
    ebx_amd: u32,
    /// Leaf 0x80000021
    eax_amd: u32,
}

fn choose(l: &Leaves) -> (Shield, bool) {
    let shield = if l.edx7 & 1 << 26 != 0 && l.capabilities & 2 != 0 {
        Shield::Permanent
    } else if l.eax_amd & 1 << 8 != 0 {
        Shield::Automatic
    } else {
        Shield::None
    };
    (shield, l.edx7 & 1 << 26 != 0 || l.ebx_amd & 1 << 12 != 0)
}

fn read() -> Leaves {
    let edx7 = if cpuid(0, 0).0 >= 7 { cpuid(7, 0).3 } else { 0 };
    let extended = cpuid(0x8000_0000, 0).0;
    Leaves {
        edx7,
        capabilities: if edx7 & 1 << 29 != 0 { unsafe { rdmsr(ARCH_CAPABILITIES) } } else { 0 },
        ebx_amd: if extended >= 0x8000_0008 { cpuid(0x8000_0008, 0).1 } else { 0 },
        eax_amd: if extended >= 0x8000_0021 { cpuid(0x8000_0021, 0).0 } else { 0 },
    }
}

/// Every processor can forget its guesses.
static FORGETS: AtomicBool = AtomicBool::new(false);
static LAST: [AtomicU64; MAX_CPUS] = [const { AtomicU64::new(0) }; MAX_CPUS];

/// On every processor, when it starts and after sleep.
pub fn init_cpu(first: bool) {
    let (shield, forgets) = choose(&read());
    match shield {
        Shield::Permanent => unsafe { wrmsr(SPEC_CTRL, rdmsr(SPEC_CTRL) | 1) },
        Shield::Automatic => unsafe { wrmsr(EFER, rdmsr(EFER) | AUTOMATIC_IBRS) },
        Shield::None => {}
    }
    if first {
        FORGETS.store(forgets, Ordering::Release);
        crate::serial_println!("[OK] Speculation: kernel {:?}, forgets between programs: {}", shield, forgets);
    } else if !forgets {
        FORGETS.store(false, Ordering::Release);
    }
}

/// Programs of one user share a domain. One in a sandbox has its own, so that
/// it cannot influence the others.
pub fn domain(uid: u16, sandboxed: bool, page_directory: u64) -> u64 {
    if sandboxed { page_directory | 1 } else { u64::from(uid) << 1 | 1 << 63 }
}

/// Before a thread of `domain` runs here. Kernel threads have no domain, the
/// guesses of the program before them stay useful for its return.
pub fn enter(cpu: usize, domain: u64) {
    if domain == 0 || LAST[cpu].swap(domain, Ordering::Relaxed) == domain {
        return;
    }
    if FORGETS.load(Ordering::Relaxed) {
        unsafe { wrmsr(PRED_CMD, 1) };
    }
}

#[cfg(feature = "kunit")]
pub fn kunit_check() -> bool {
    let of = |edx7, capabilities, ebx_amd, eax_amd| choose(&Leaves { edx7, capabilities, ebx_amd, eax_amd });
    of(0, 0, 0, 0) == (Shield::None, false)
        && of(1 << 26, 0, 0, 0) == (Shield::None, true)
        && of(1 << 26 | 1 << 29, 2, 0, 0) == (Shield::Permanent, true)
        && of(0, 0, 1 << 12, 0) == (Shield::None, true)
        && of(0, 0, 1 << 12, 1 << 8) == (Shield::Automatic, true)
        && domain(1000, false, 0x5000) == domain(1000, false, 0x6000)
        && domain(1000, false, 0x5000) != domain(1001, false, 0x5000)
        && domain(1000, true, 0x5000) != domain(1000, true, 0x6000)
        && domain(0, false, 0) != 0
}
