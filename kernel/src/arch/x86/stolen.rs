//! Time that the host of a virtual machine took from our processors. A wait of a driver
//! that is as long as this has nothing to do with the kernel. KVM keeps the number, see
//! "KVM-specific MSRs" in the documentation of Linux. Off until somebody measures.
use super::{cpuid::cpuid, pit, power::wrmsr, smp};
use crate::{memory::{address::VirtAddr, virtual_mem::virt_to_phys}, sync::spinlock::Spinlock};
use core::sync::atomic::{fence, AtomicU32, AtomicU64, AtomicU8, Ordering};

const STEAL_TIME: u32 = 0x4b56_4d03;
/// From this length on a gap is worth a line, in microseconds
const LONG_US: u64 = 3000;

/// What the host writes for one processor
#[repr(C, align(64))]
struct Account {
    nanoseconds: AtomicU64,
    /// Odd while the host writes
    version: AtomicU32,
    rest: [AtomicU32; 13],
}
static ACCOUNTS: [Account; smp::MAX_CPUS] = [const {
    Account { nanoseconds: AtomicU64::new(0), version: AtomicU32::new(0), rest: [const { AtomicU32::new(0) }; 13] }
}; smp::MAX_CPUS];

const OFF: u8 = 0;
const WANTED: u8 = 1;
const COUNTS: u8 = 2;
const NONE: u8 = 3;
static ON: AtomicU8 = AtomicU8::new(OFF);
static STATE: [AtomicU8; smp::MAX_CPUS] = [const { AtomicU8::new(WANTED) }; smp::MAX_CPUS];
/// Stolen so far, and the last tick, both in microseconds
static SEEN: [[AtomicU64; 2]; smp::MAX_CPUS] = [const { [const { AtomicU64::new(0) }; 2] }; smp::MAX_CPUS];
static SUM: AtomicU64 = AtomicU64::new(0);

/// Microseconds, processor, milliseconds since the start
type Gap = (u64, usize, u64);
/// The longest ones: stolen, and between two ticks of a processor
static LONGEST: Spinlock<[[Gap; 3]; 2]> = Spinlock::new([[(0, 0, 0); 3]; 2]);

pub(crate) fn measure() {
    ON.store(WANTED, Ordering::Release);
}

/// The features of KVM, which may stand behind those of another host that it imitates
fn kvm() -> Option<u32> {
    if cpuid(1, 0).2 & 1 << 31 == 0 {
        return None;
    }
    let leaf = (0x4000_0000..0x4001_0000u32).step_by(0x100).find(|leaf| {
        let (_, b, c, d) = cpuid(*leaf, 0);
        (b, c, d) == (0x4b4d_564b, 0x564b_4d56, 0x4d)
    })?;
    Some(cpuid(leaf + 1, 0).0)
}
fn begin(cpu: usize) -> u8 {
    const HAS_STEAL_TIME: u32 = 1 << 5;
    let place = virt_to_phys(VirtAddr::new(&raw const ACCOUNTS[cpu] as u64));
    match place.filter(|_| kvm().is_some_and(|features| features & HAS_STEAL_TIME != 0)) {
        Some(place) => {
            // SAFETY: the host has this register, and the place is ours for ever.
            unsafe { wrmsr(STEAL_TIME, place | 1) };
            COUNTS
        }
        None => NONE,
    }
}
fn stolen(cpu: usize) -> Option<u64> {
    let account = &ACCOUNTS[cpu];
    let before = account.version.load(Ordering::Acquire);
    let time = account.nanoseconds.load(Ordering::Relaxed);
    fence(Ordering::Acquire);
    (before & 1 == 0 && before == account.version.load(Ordering::Relaxed)).then_some(time / 1000)
}

/// From the timer of each processor
pub(super) fn tick() {
    if ON.load(Ordering::Acquire) == OFF {
        return;
    }
    let cpu = smp::current_cpu_id() as usize;
    if cpu >= smp::MAX_CPUS {
        return;
    }
    let now = pit::elapsed_100ns() / 10;
    let [before, last] = &SEEN[cpu];
    let last = last.swap(now, Ordering::Relaxed);
    if STATE[cpu].load(Ordering::Relaxed) == WANTED {
        STATE[cpu].store(begin(cpu), Ordering::Relaxed);
        before.store(stolen(cpu).unwrap_or(0), Ordering::Relaxed);
        return;
    }
    let gap = now.saturating_sub(last);
    let taken = match stolen(cpu) {
        Some(time) => time.saturating_sub(before.swap(time, Ordering::Relaxed)),
        None => 0,
    };
    SUM.fetch_add(taken, Ordering::Relaxed);
    if gap < LONG_US && taken < LONG_US {
        return;
    }
    // Somebody may be telling on this processor.
    let Some(mut all) = LONGEST.try_lock() else { return };
    for (list, us) in all.iter_mut().zip([taken, gap]) {
        if let Some(place) = list.iter().position(|one| us >= LONG_US && us > one.0) {
            list[place..].rotate_right(1);
            list[place] = (us, cpu, now / 1000);
        }
    }
}

/// One line about all since the last one
pub(crate) fn tell(when: &str) {
    let counts = STATE.iter().filter(|s| s.load(Ordering::Relaxed) == COUNTS).count();
    let sum = SUM.swap(0, Ordering::Relaxed);
    let [taken, gaps] = core::mem::replace(&mut *LONGEST.lock(), [[(0, 0, 0); 3]; 2]);
    crate::serial_println!(
        "Host {}: counts for {} processors, took {} us; longest (us, processor, over at ms) {:?}; longest without a tick, also idle {:?}",
        when, counts, sum, taken, gaps
    );
}
