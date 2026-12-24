//! IRQ-safe spinlock with automatic interrupt disable/restore.
//!
//! Disables interrupts before acquiring the lock and restores the previous
//! interrupt state on drop, preventing deadlocks from IRQ handlers trying
//! to acquire an already-held lock on a single-core system.

use core::cell::UnsafeCell;
use core::ops::{Deref, DerefMut};
use core::sync::atomic::{AtomicU32, Ordering};

/// No CPU owns this lock.
const NO_OWNER: u32 = u32::MAX;

/// First contention warning, measured in PAUSE instructions.
const SPIN_TIMEOUT: u64 = 10_000_000;

// ── Lock-free UART helpers (bypass ALL software locks) ──────────────────

/// Write one byte directly to the UART, polling for ready.
#[inline(never)]
fn diag_putc(c: u8) {
    #[cfg(target_arch = "x86_64")]
    unsafe {
        // A stalled UART must not turn a transient wait into a permanent
        // lockup, especially when a nested caller has interrupts disabled.
        for _ in 0..1024 {
            if crate::arch::x86::port::inb(0x3FD) & 0x20 != 0 {
                crate::arch::x86::port::outb(0x3F8, c);
                break;
            }
            core::hint::spin_loop();
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        crate::arch::arm64::serial::write_byte(c);
    }
}

fn diag_puts(s: &[u8]) {
    for &c in s {
        if c == b'\n' {
            diag_putc(b'\r');
        }
        diag_putc(c);
    }
}

fn diag_hex(mut n: u64) {
    diag_puts(b"0x");
    if n == 0 {
        diag_putc(b'0');
        return;
    }
    let mut buf = [0u8; 16];
    let mut i = 0usize;
    while n > 0 {
        let d = (n & 0xF) as u8;
        buf[i] = if d < 10 { b'0' + d } else { b'a' + d - 10 };
        n >>= 4;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        diag_putc(buf[i]);
    }
}

fn diag_dec(mut n: u32) {
    if n == 0 {
        diag_putc(b'0');
        return;
    }
    let mut buf = [0u8; 10];
    let mut i = 0usize;
    while n > 0 {
        buf[i] = b'0' + (n % 10) as u8;
        n /= 10;
        i += 1;
    }
    while i > 0 {
        i -= 1;
        diag_putc(buf[i]);
    }
}

/// The timeout counts PAUSE instructions. Their duration varies with CPU
/// and virtualisation, so report the observed wall time separately.
struct SpinWait {
    pauses: u64,
    next_report: u64,
    owner: u32,
    owner_changes: u32,
}

impl SpinWait {
    fn new(owner: u32) -> Self {
        Self { pauses: 0, next_report: SPIN_TIMEOUT, owner, owner_changes: 0 }
    }

    fn observe(&mut self, pauses: u32, owner: u32) -> bool {
        if owner != NO_OWNER && owner != self.owner {
            if self.owner != NO_OWNER {
                self.owner_changes = self.owner_changes.saturating_add(1);
            }
            self.owner = owner;
        }
        self.pauses = self.pauses.saturating_add(pauses as u64);
        if self.pauses < self.next_report || self.next_report == u64::MAX {
            return false;
        }
        // Keep the first warning threshold. A persistent wait gets periodic
        // progress diagnostics, with exponential spacing to bound UART load.
        self.next_report = self.next_report.saturating_mul(2);
        true
    }
}

#[cold]
fn report_wait(addr: u64, owner: u32, changes: u32, started: u32, irq_enabled: bool) {
    let elapsed = crate::arch::hal::timer_current_ticks().wrapping_sub(started);
    let me = cpu_id();
    crate::drivers::serial::emergency_message(|| {
        diag_puts(b"\n!!! SPIN TIMEOUT lock=");
        diag_hex(addr);
        diag_puts(b" cpu=");
        diag_dec(me);
        diag_puts(b" owner=");
        if owner == NO_OWNER {
            diag_puts(b"NONE");
        } else {
            diag_dec(owner);
            // For non-scheduler locks this is only the last recorded phase.
            diag_puts(b" last_sched=");
            diag_puts(crate::sched_diag::name(crate::sched_diag::get(owner as usize)));
        }
        diag_puts(b" wait_ms=");
        diag_dec(elapsed);
        diag_puts(b" owner_changes=");
        diag_dec(changes);
        diag_puts(b" irq_on_entry=");
        diag_dec(irq_enabled as u32);
        diag_putc(b'\n');
    });
}

/// A failed acquisition holds no lock. If the caller had interrupts enabled,
/// keep them enabled while polling so the waiter can service TLB IPIs and
/// timer interrupts. Callers inside IRQs or other spinlocks keep IF clear.
#[inline(never)]
fn lock_contended(owner: &AtomicU32, addr: u64, was_enabled: bool) {
    let started = crate::arch::hal::timer_current_ticks();
    let mut wait = SpinWait::new(read_owner(owner));
    loop {
        if was_enabled {
            sti();
        }
        let mut backoff = 1u32;
        while owner.load(Ordering::Relaxed) != 0 {
            // A VMA lock holder can synchronously invalidate this CPU's
            // translations. IRQ-off callers cannot take its normal IPI.
            #[cfg(target_arch = "x86_64")]
            if !was_enabled {
                crate::arch::x86::smp::poll_tlb_shootdown();
            }
            for _ in 0..backoff {
                core::hint::spin_loop();
            }
            let holder = read_owner(owner);
            if wait.observe(backoff, holder) && owner.load(Ordering::Relaxed) != 0 {
                report_wait(addr, holder, wait.owner_changes, started, was_enabled);
            }
            backoff = (backoff * 2).min(64);
        }
        // A timer may have migrated us during the wait. Read the CPU
        // again with interrupts disabled immediately before the CAS.
        if was_enabled {
            cli();
        }
        if owner.compare_exchange_weak(0, cpu_id() + 1, Ordering::Acquire, Ordering::Relaxed).is_ok() {
            return;
        }
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn kunit_spin_wait_progress() -> bool {
    let mut wait = SpinWait::new(1);
    let first = SPIN_TIMEOUT as u32;
    !wait.observe(first - 1, 1)
        && wait.observe(1, 1)
        && !wait.observe(1, NO_OWNER)
        && !wait.observe(first - 2, 2)
        && wait.observe(1, 2)
        && wait.owner_changes == 1
        && wait.observe(u32::MAX, 2)
        && wait.pauses == u32::MAX as u64 + 2 * SPIN_TIMEOUT
}

/// An IRQ-safe spinlock protecting data of type `T`.
///
/// Automatically disables interrupts while held and restores the previous
/// interrupt state when the guard is dropped. Safe to use from both normal
/// code and interrupt handlers (via [`try_lock`](Spinlock::try_lock)).
///
/// Tracks the owning CPU ID for deadlock recovery: if a user thread faults
/// while this CPU holds the lock, the fault handler can force-release it
/// instead of deadlocking the entire system.
pub struct Spinlock<T> {
    /// Zero is unlocked, CPU n owns the lock when this contains n+1.
    /// Publishing ownership in the CAS closes the interval during which
    /// a held lock had no recorded owner. All-zero statics stay in BSS.
    owner: AtomicU32,
    data: UnsafeCell<T>,
}

unsafe impl<T: Send> Sync for Spinlock<T> {}
unsafe impl<T: Send> Send for Spinlock<T> {}

/// RAII guard for a held [`Spinlock`].
///
/// Provides `Deref`/`DerefMut` access to the protected data. On drop, releases
/// the lock and restores the interrupt state that was saved at acquisition time.
pub struct SpinlockGuard<'a, T> {
    lock: &'a Spinlock<T>,
    irq_was_enabled: bool,
}

/// Check if interrupts are currently enabled.
#[inline(always)]
fn interrupts_enabled() -> bool {
    crate::arch::hal::interrupts_enabled()
}

/// Disable interrupts.
#[inline(always)]
fn cli() {
    crate::arch::hal::disable_interrupts();
}

/// Enable interrupts.
#[inline(always)]
fn sti() {
    crate::arch::hal::enable_interrupts();
}

/// Get the logical CPU index for spinlock ownership tracking.
#[inline(always)]
fn cpu_id() -> u32 {
    crate::arch::hal::cpu_id() as u32
}

#[inline(always)]
fn read_owner(owner: &AtomicU32) -> u32 {
    // Zero decodes to NO_OWNER. Logical CPU indices are always < MAX_CPUS.
    owner.load(Ordering::Relaxed).wrapping_sub(1)
}

impl<T> Spinlock<T> {
    /// Create a new unlocked spinlock wrapping the given data.
    pub const fn new(data: T) -> Self {
        Spinlock {
            owner: AtomicU32::new(0),
            data: UnsafeCell::new(data),
        }
    }

    /// Acquire the lock, spinning until it becomes available.
    ///
    /// Interrupts are disabled for acquisition and the guard lifetime.
    /// A prolonged wait logs the elapsed ticks and observed ownership changes
    /// via direct UART without acquiring another software lock.
    pub fn lock(&self) -> SpinlockGuard<T> {
        // Save interrupt state and disable interrupts BEFORE acquiring the lock.
        // This prevents deadlock: if we hold the lock and a timer/device IRQ fires,
        // the IRQ handler can't try to acquire the same lock.
        let was_enabled = interrupts_enabled();
        cli();

        if self
            .owner
            .compare_exchange_weak(0, cpu_id() + 1, Ordering::Acquire, Ordering::Relaxed)
            .is_err()
        {
            lock_contended(&self.owner, self as *const _ as u64, was_enabled);
        }

        SpinlockGuard {
            lock: self,
            irq_was_enabled: was_enabled,
        }
    }

    /// Try to acquire the lock without blocking.
    ///
    /// Returns `Some(guard)` if the lock was acquired, `None` otherwise.
    /// Restores interrupt state on failure.
    pub fn try_lock(&self) -> Option<SpinlockGuard<T>> {
        let was_enabled = interrupts_enabled();
        cli();

        if self
            .owner
            .compare_exchange(0, cpu_id() + 1, Ordering::Acquire, Ordering::Relaxed)
            .is_ok()
        {
            Some(SpinlockGuard {
                lock: self,
                irq_was_enabled: was_enabled,
            })
        } else {
            // Failed to acquire — restore interrupt state
            if was_enabled {
                sti();
            }
            None
        }
    }

    /// Check if this lock is currently held by the given CPU.
    #[inline]
    pub fn is_held_by_cpu(&self, cpu: u32) -> bool {
        cpu != NO_OWNER && read_owner(&self.owner) == cpu
    }

    /// Check if this lock is currently held (by any CPU).
    #[inline]
    pub fn is_locked(&self) -> bool {
        self.owner.load(Ordering::Relaxed) != 0
    }

    /// Force-release the lock unconditionally. Used by the fault handler to
    /// recover from a user-thread fault that occurred while this CPU held the lock.
    ///
    /// # Safety
    /// Caller must ensure this CPU actually holds the lock (check `is_held_by_cpu` first).
    /// The protected data may be in a partially-modified state.
    pub unsafe fn force_unlock(&self) {
        self.owner.store(0, Ordering::Release);
    }
}

/// Emergency message written directly to UART (no locks) for misaligned-pointer bugs.
/// Safe to call while any spinlock is held — bypasses OUTPUT_LOCK entirely.
#[cold]
fn spinlock_misalign_panic(addr: usize, align: usize) -> ! {
    unsafe {
        let msg = b"\r\n!!! BUG: Spinlock Deref misaligned ptr=0x";
        for &c in msg {
            crate::drivers::serial::emergency_write_byte(c);
        }
        // Print addr as hex
        let mut tmp = [0u8; 16];
        let mut val = addr;
        for i in (0..16).rev() {
            let nibble = (val & 0xF) as u8;
            tmp[i] = if nibble < 10 {
                b'0' + nibble
            } else {
                b'a' + nibble - 10
            };
            val >>= 4;
        }
        for &c in &tmp {
            crate::drivers::serial::emergency_write_byte(c);
        }
        let msg2 = b" align=";
        for &c in msg2 {
            crate::drivers::serial::emergency_write_byte(c);
        }
        // Print align as decimal
        let mut dbuf = [0u8; 8];
        let mut dval = align;
        let mut di = 0;
        loop {
            dbuf[di] = b'0' + (dval % 10) as u8;
            dval /= 10;
            di += 1;
            if dval == 0 {
                break;
            }
        }
        for i in (0..di).rev() {
            crate::drivers::serial::emergency_write_byte(dbuf[i]);
        }
        crate::drivers::serial::emergency_write_byte(b'\r');
        crate::drivers::serial::emergency_write_byte(b'\n');
    }
    loop {
        crate::arch::hal::disable_interrupts();
        crate::arch::hal::halt();
    }
}

impl<'a, T> Deref for SpinlockGuard<'a, T> {
    type Target = T;
    fn deref(&self) -> &T {
        let ptr = self.lock.data.get();
        let addr = ptr as usize;
        let align = core::mem::align_of::<T>();
        if addr % align != 0 {
            spinlock_misalign_panic(addr, align);
        }
        unsafe { &*ptr }
    }
}

impl<'a, T> DerefMut for SpinlockGuard<'a, T> {
    fn deref_mut(&mut self) -> &mut T {
        let ptr = self.lock.data.get();
        let addr = ptr as usize;
        let align = core::mem::align_of::<T>();
        if addr % align != 0 {
            spinlock_misalign_panic(addr, align);
        }
        unsafe { &mut *ptr }
    }
}

impl<'a, T> SpinlockGuard<'a, T> {
    /// Release the lock WITHOUT restoring the saved interrupt state.
    /// Interrupts remain disabled after this call.
    /// Used by schedule() to keep IF=0 from lock acquisition through context_switch.
    pub fn release_no_irq_restore(self) {
        self.lock.owner.store(0, Ordering::Release);
        core::mem::forget(self); // Skip Drop (which would restore IF)
    }
}

impl<'a, T> Drop for SpinlockGuard<'a, T> {
    fn drop(&mut self) {
        self.lock.owner.store(0, Ordering::Release);
        // Restore interrupt state AFTER releasing the lock.
        // For nested locks: inner lock saves IF=0, restores IF=0 → still disabled.
        // Outermost lock restores the original state (usually IF=1).
        if self.irq_was_enabled {
            sti();
        }
    }
}
