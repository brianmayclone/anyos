//! What Windows programs learn about an x86-64 processor, and who keeps the
//! time in shared_data.rs up to date.
use super::shared_data;
use crate::arch::{hal, x86::cpuid};
use core::sync::atomic::{AtomicU64, AtomicUsize, Ordering};

/// IMAGE_FILE_MACHINE_AMD64. Windows says so to programs with 32 bit, too.
pub(super) const MACHINE: u16 = 0x8664;
/// PROCESSOR_ARCHITECTURE_AMD64
pub(super) const ARCHITECTURE: u16 = 9;

/// Part of every x86-64 processor: CMPXCHG8B, MMX, SSE, RDTSC, PAE and SSE2.
/// The kernel ends a program that asks for it with INT 29h (PF_FASTFAIL).
const ALWAYS: [usize; 7] = [2, 3, 6, 8, 9, 10, 23];

/// Only what the kernel also saves for each thread or has switched on.
pub(super) fn features() -> impl Iterator<Item = usize> {
    let (_, _, ecx, _) = cpuid::cpuid(1, 0);
    let ebx7 = if cpuid::cpuid(0, 0).0 >= 7 { cpuid::cpuid(7, 0).1 } else { 0 };
    let extended = if cpuid::cpuid(0x8000_0000, 0).0 >= 0x8000_0001 { cpuid::cpuid(0x8000_0001, 0).3 } else { 0 };
    let state = if cpuid::HAS_XSAVE.load(Ordering::Acquire) { cpuid::user_xstate_mask() } else { 0 };
    let saves = |mask| state & mask == mask;
    let bit = |register: u32, bit: u32| register >> bit & 1 != 0;
    let avx = saves(cpuid::USER_XSTATE_MASK) && bit(ecx, 28);
    let optional = [
        (12, crate::memory::virtual_mem::page_nx_flag() != 0), // PF_NX_ENABLED
        (13, bit(ecx, 0)),                                     // SSE3
        (14, bit(ecx, 13)),                                    // CMPXCHG16B
        (17, bit(ecx, 27)),                                    // XSAVE
        (28, bit(ecx, 30)),                                    // RDRAND
        (32, bit(extended, 27)),                               // RDTSCP
        (36, bit(ecx, 9)),                                     // SSSE3
        (37, bit(ecx, 19)),                                    // SSE4.1
        (38, bit(ecx, 20)),                                    // SSE4.2
        (39, avx),
        (40, avx && bit(ebx7, 5)),                                      // AVX2
        (41, avx && saves(cpuid::AVX512_XSTATE_MASK) && bit(ebx7, 16)), // AVX512F
        (42, bit(ebx7, 9)),                                             // ERMS
    ];
    ALWAYS.into_iter().chain(optional.into_iter().filter(|entry| entry.1).map(|entry| entry.0))
}

/// Time of the last update, or that one is on its way.
struct Turn(AtomicU64);

impl Turn {
    const WRITING: u64 = u64::MAX;
    const DISTANCE_NS: u64 = 1_000_000;

    /// Whether the caller updates now. It has to call `done`. Whoever loses
    /// goes on without waiting.
    fn take(&self, now: u64) -> bool {
        let last = self.0.load(Ordering::Relaxed);
        last != Self::WRITING
            && now.saturating_sub(last) >= Self::DISTANCE_NS
            && self.0.compare_exchange(last, Self::WRITING, Ordering::Acquire, Ordering::Relaxed).is_ok()
    }

    fn done(&self, now: u64) {
        self.0.store(now, Ordering::Release);
    }
}

static TURN: Turn = Turn(AtomicU64::new(0));
/// Windows programs that run. Without any, nobody reads the time.
static PROGRAMS: AtomicUsize = AtomicUsize::new(0);

/// Tell how many Windows programs run now. The caller holds their table, so
/// the numbers arrive in order. The page is up to date when this returns.
pub(super) fn set_programs(count: usize) {
    PROGRAMS.store(count, Ordering::Release);
    let saved = hal::save_and_disable_interrupts();
    refresh_shared_data();
    hal::restore_interrupt_state(saved);
}

/// Every processor calls this from its timer, as an idle one has no timer or
/// a slow one, and before it leaves its idle state for a thread. Interrupts
/// are disabled, so nothing comes between `take` and `done`.
#[inline]
pub(crate) fn refresh_shared_data() {
    if PROGRAMS.load(Ordering::Relaxed) == 0 {
        return;
    }
    let now = hal::timer_elapsed_ns();
    if TURN.take(now) {
        shared_data::tick();
        TURN.done(now);
    }
}

/// The page itself, as if a program were there to read it
#[cfg(feature = "kunit")]
pub(crate) fn test_page(ctx: &mut crate::kunit::TestContext) {
    set_programs(1);
    shared_data::test(ctx);
    set_programs(0);
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    let turn = Turn(AtomicU64::new(0));
    let ms = Turn::DISTANCE_NS;
    ctx.expect_true(!turn.take(ms - 1) && turn.take(ms), "a millisecond between two updates");
    ctx.expect_true(!turn.take(ms) && !turn.take(9 * ms), "one writer at a time");
    turn.done(ms);
    ctx.expect_true(!turn.take(ms / 2) && !turn.take(2 * ms - 1) && turn.take(2 * ms), "then the next one");

    let has = |feature| features().any(|f| f == feature);
    let state = if cpuid::HAS_XSAVE.load(Ordering::Acquire) { cpuid::user_xstate_mask() } else { 0 };
    ctx.expect_true(!has(39) || state & 6 == 6, "AVX only with its registers saved");
    ctx.expect_true(!has(41) || state & cpuid::AVX512_XSTATE_MASK == cpuid::AVX512_XSTATE_MASK, "AVX-512 as well");
    ctx.expect_true(!has(7), "no 3DNow!");

    const ROUNDS: u64 = 1000;
    let saved = hal::save_and_disable_interrupts();
    while !TURN.take(hal::timer_elapsed_ns()) {
        core::hint::spin_loop();
    }
    let start = hal::timer_elapsed_ns();
    for _ in 0..ROUNDS {
        shared_data::tick();
    }
    let end = hal::timer_elapsed_ns();
    TURN.done(end);
    let programs = PROGRAMS.load(Ordering::Relaxed);
    let mut skipped = [0; 2];
    for (count, spent) in skipped.iter_mut().enumerate() {
        PROGRAMS.store(count, Ordering::Relaxed);
        let start = hal::timer_elapsed_ns();
        for _ in 0..ROUNDS {
            refresh_shared_data();
        }
        *spent = hal::timer_elapsed_ns() - start;
    }
    PROGRAMS.store(programs, Ordering::Relaxed);
    hal::restore_interrupt_state(saved);
    crate::serial_println!("  shared data: {} ns to update, {} ns when nothing is due, {} ns per 1000 without programs",
        (end - start) / ROUNDS, skipped[1] / ROUNDS, skipped[0] * 1000 / ROUNDS);
    ctx.expect_true((end - start) / ROUNDS < 20_000, "cheap enough for the timer");
}
