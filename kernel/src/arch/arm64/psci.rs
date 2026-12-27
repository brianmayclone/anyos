//! ARM64 PSCI invocation using the discovered conduit and MPIDRs.
use core::sync::atomic::{AtomicU64, AtomicU8, AtomicUsize, Ordering};

use crate::arch::hal::MAX_CPUS;

const CONDUIT_HVC: u8 = 0;
const CONDUIT_SMC: u8 = 1;

static CONDUIT: AtomicU8 = AtomicU8::new(CONDUIT_HVC);
static CPU_COUNT: AtomicUsize = AtomicUsize::new(0);
static CPU_MPIDS: [AtomicU64; MAX_CPUS] = {
    const INIT: AtomicU64 = AtomicU64::new(u64::MAX);
    [INIT; MAX_CPUS]
};

pub(super) fn configure(hvc: bool, cpus: &[u64]) {
    set_prefer_hvc(hvc);
    for (slot, &mpidr) in CPU_MPIDS.iter().zip(cpus) {
        slot.store(mpidr, Ordering::Relaxed);
    }
    CPU_COUNT.store(cpus.len().min(MAX_CPUS), Ordering::Release);
}

pub fn conduit_name() -> &'static str {
    match CONDUIT.load(Ordering::Relaxed) {
        CONDUIT_SMC => "smc",
        _ => "hvc",
    }
}

#[inline]
pub fn prefers_hvc() -> bool {
    CONDUIT.load(Ordering::Relaxed) != CONDUIT_SMC
}

#[inline]
pub fn set_prefer_hvc(hvc: bool) {
    CONDUIT.store(
        if hvc { CONDUIT_HVC } else { CONDUIT_SMC },
        Ordering::Relaxed,
    );
}

pub fn logical_cpu_id_from_mpidr(mpidr: u64) -> usize {
    let count = CPU_COUNT.load(Ordering::Relaxed).min(MAX_CPUS);
    for cpu in 0..count {
        if CPU_MPIDS[cpu].load(Ordering::Relaxed) == mpidr {
            return cpu;
        }
    }
    (mpidr & 0xFF) as usize
}

pub fn cpu_target_mpidr(cpu: usize) -> u64 {
    if cpu < MAX_CPUS {
        let cached = CPU_MPIDS[cpu].load(Ordering::Relaxed);
        if cached != u64::MAX {
            return cached;
        }
    }
    cpu as u64
}

pub fn call(function_id: u64, arg0: u64, arg1: u64, arg2: u64) -> i64 {
    if prefers_hvc() {
        call_hvc(function_id, arg0, arg1, arg2)
    } else {
        call_smc(function_id, arg0, arg1, arg2)
    }
}

pub fn call_hvc(function_id: u64, arg0: u64, arg1: u64, arg2: u64) -> i64 {
    let result: i64;
    unsafe {
        core::arch::asm!(
            "mov x0, {fn_id}",
            "mov x1, {arg0}",
            "mov x2, {arg1}",
            "mov x3, {arg2}",
            ".inst 0xd4000002",
            "mov {result}, x0",
            fn_id = in(reg) function_id,
            arg0 = in(reg) arg0,
            arg1 = in(reg) arg1,
            arg2 = in(reg) arg2,
            result = lateout(reg) result,
            out("x0") _, out("x1") _, out("x2") _, out("x3") _,
            options(nostack),
        );
    }
    result
}

pub fn call_smc(function_id: u64, arg0: u64, arg1: u64, arg2: u64) -> i64 {
    let result: i64;
    unsafe {
        core::arch::asm!(
            "mov x0, {fn_id}",
            "mov x1, {arg0}",
            "mov x2, {arg1}",
            "mov x3, {arg2}",
            ".inst 0xd4000003",
            "mov {result}, x0",
            fn_id = in(reg) function_id,
            arg0 = in(reg) arg0,
            arg1 = in(reg) arg1,
            arg2 = in(reg) arg2,
            result = lateout(reg) result,
            out("x0") _, out("x1") _, out("x2") _, out("x3") _,
            options(nostack),
        );
    }
    result
}
