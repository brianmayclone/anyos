// SPDX-License-Identifier: MIT
//! Real crashes of driver code, one device each: the device stops, its gate opens
//! for the thread that waits for it, and the system goes on.
use super::{leave, pause, Context, Domain};
use crate::{arch::x86::pit, sync::spinlock::Spinlock, task::scheduler};
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicU32, Ordering};

#[derive(Clone, Copy, PartialEq)]
enum How {
    Usual,
    /// On a thread that the driver started
    Started,
    /// The thread is not known any more
    Lost,
}
static NEXT: Spinlock<Option<(&'static Domain, u64, How)>> = Spinlock::new(None);
static ENTERED: AtomicU32 = AtomicU32::new(0);
static PASSED: AtomicU32 = AtomicU32::new(0);

extern "C" fn crash() {
    let next = NEXT.lock().take();
    // Address 0 means something on threads that did not leave the low memory.
    if let Some((domain, code, how)) = next.filter(|_| super::super::memory::leave_low_memory()) {
        Context::join(domain);
        ENTERED.fetch_add(1, Ordering::Release);
        // The other thread stands at the gate by then.
        pause(50);
        if how == How::Started {
            super::super::kernel::spawn(code, 0, 0);
            domain.exit();
        } else {
            if how == How::Lost {
                leave();
            }
            let run: extern "win64" fn(u64, u64) = unsafe { core::mem::transmute(code) };
            run(0, 0);
        }
        leave();
    }
    scheduler::exit_current(0);
}
static WAITS: Spinlock<Option<&'static Domain>> = Spinlock::new(None);
extern "C" fn wait() {
    let domain = WAITS.lock().take();
    if let Some(domain) = domain {
        // Behind the crash, which happens with the gate closed
        while !domain.dead() {
            domain.enter();
            domain.exit();
            pause(1);
        }
        domain.enter();
        domain.exit();
        PASSED.fetch_add(1, Ordering::Release);
    }
    scheduler::exit_current(0);
}

fn until(what: impl Fn() -> bool) -> bool {
    let start = pit::get_ticks();
    while !what() {
        if pit::get_ticks().wrapping_sub(start) > 5000 {
            return false;
        }
        pause(1);
    }
    true
}

static DONE: AtomicU32 = AtomicU32::new(0);
/// The first ones wait for the last, more of them than there are threads usually.
unsafe extern "win64" fn waits(_: u64, number: u64, _: u64) {
    while number < 12 && DONE.load(Ordering::Acquire) == 0 {
        super::outside(|| pause(1));
    }
    DONE.fetch_add(1, Ordering::Release);
}
extern "C" fn hand_over() {
    let domain = WAITS.lock().take();
    if let Some(domain) = domain {
        Context::join(domain);
        for number in 1..=12u64 {
            let item = Box::leak(Box::new([0u64, waits as *const () as u64, number, 0]));
            super::super::workers::push(domain, item.as_mut_ptr() as u64);
        }
        domain.exit();
        leave();
    }
    scheduler::exit_current(0);
}
/// Work items that wait for a later one all come to an end.
pub(crate) fn test_work_items(ctx: &mut crate::kunit::TestContext) {
    let domain: &'static Domain = Box::leak(Box::new(Domain::new()));
    *WAITS.lock() = Some(domain);
    scheduler::spawn_worker(hand_over, 50, "nt_work_test");
    ctx.expect_true(until(|| DONE.load(Ordering::Acquire) == 12), "all work items end");
}

/// Object that a thread saw first, how often it saw the same, and whether it has
/// one of its own
static SEEN: Spinlock<Vec<(u64, u32, bool)>> = Spinlock::new(Vec::new());
static LOOKERS: AtomicU32 = AtomicU32::new(0);
const LOOKING: usize = 8;
fn seen() -> u64 {
    let object: u64;
    unsafe { core::arch::asm!("mov {}, gs:[0x188]", out(reg) object, options(nostack, preserves_flags, readonly)) };
    object
}
extern "C" fn looks() {
    let number = LOOKERS.fetch_add(1, Ordering::AcqRel);
    let own = number % 4 != 3;
    if super::super::memory::leave_low_memory() {
        let domain: &'static Domain = Box::leak(Box::new(Domain::new()));
        domain.apart.store(own, Ordering::Relaxed);
        Context::join(domain);
        let first = seen();
        let processors = crate::arch::hal::cpu_count().clamp(1, 64) as u32;
        let mut same = 0;
        for turn in 0..40 {
            // All meet on one processor after the other.
            scheduler::affinity::move_worker(1 << (turn / 4 % processors));
            pause(1);
            same += u32::from(seen() == first);
        }
        SEEN.lock().push((first, same, own));
        // None of them gives its object back while another one looks.
        until(|| SEEN.lock().len() == LOOKING);
        domain.exit();
        leave();
        // Then it is like all others.
        if own && seen() == first {
            SEEN.lock().push((0, 0, own));
        }
    }
    scheduler::exit_current(0);
}
/// Drivers of graphics cards tell their threads apart, on every processor and after
/// every switch. The others see one object for all.
pub(crate) fn test_thread_objects(ctx: &mut crate::kunit::TestContext) {
    for _ in 0..LOOKING {
        scheduler::spawn_worker(looks, 50, "nt_object_test");
    }
    ctx.expect_true(until(|| SEEN.lock().len() >= LOOKING), "all threads looked");
    pause(100);
    let all = SEEN.lock().clone();
    ctx.expect_true(all.len() == LOOKING, "a thread gives its object back");
    for &(object, same, own) in all.iter().filter(|a| a.1 != 40) {
        crate::serial_println!("thread object {:#x} own {}: seen {} of 40 times", object, own, same);
    }
    ctx.expect_true(all.iter().all(|a| a.1 == 40), "a thread keeps its object");
    // The usual one comes with the first Windows driver, perhaps after this test.
    ctx.expect_true(all.iter().all(|a| a.0 != 0 || !a.2), "an own object is none at zero");
    let usual: Vec<u64> = all.iter().filter(|a| !a.2).map(|a| a.0).collect();
    let mut own: Vec<u64> = all.iter().filter(|a| a.2).map(|a| a.0).collect();
    own.sort_unstable();
    own.dedup();
    ctx.expect_true(own.len() == 6 && own.iter().all(|o| !usual.contains(o)), "each thread has another object");
    ctx.expect_true(usual.len() == 2 && usual[0] == usual[1], "drivers of other devices see the usual one");
}

/// sub rsp, 28h / mov rcx, out / mov edx, 64 / mov r8, from / mov r9d, 64 / mov rax,
/// function / call rax / add rsp, 28h / ret
fn copies(out: u64, from: u64) -> Vec<u8> {
    let function = super::super::kernel::find("memcpy_s").unwrap_or(0) as u64;
    let mut code = Vec::from([0x48, 0x83, 0xec, 0x28, 0x48, 0xb9]);
    code.extend(out.to_le_bytes());
    code.extend([0xba, 64, 0, 0, 0, 0x49, 0xb8]);
    code.extend(from.to_le_bytes());
    code.extend([0x41, 0xb9, 64, 0, 0, 0, 0x48, 0xb8]);
    code.extend(function.to_le_bytes());
    code.extend([0xff, 0xd0, 0x48, 0x83, 0xc4, 0x28, 0xc3]);
    code
}

pub(crate) fn test_crashes(ctx: &mut crate::kunit::TestContext) {
    // xor eax, eax / mov rax, [rax] / ret, and a call through an empty pointer
    let empty: Vec<u8> = Vec::from([0x31, 0xc0, 0x48, 0x8b, 0x00, 0xc3]);
    let jump: Vec<u8> = Vec::from([0x48, 0x83, 0xec, 0x28, 0x31, 0xc0, 0xff, 0xd0]);
    let mut good = Box::new([0u8; 64]);
    let good = good.as_mut_ptr() as u64;
    let all = [
        ("empty pointer", empty.clone(), How::Usual),
        ("on a thread of the driver", empty.clone(), How::Started),
        ("on an unknown thread", empty, How::Lost),
        ("wild jump", jump.clone(), How::Usual),
        ("wild jump on an unknown thread", jump, How::Lost),
        ("copy to an empty pointer", copies(0, good), How::Usual),
        ("copy from no address at all", copies(good, 0x4346_e800_0000_21ba), How::Usual),
    ];
    for (name, code, how) in all {
        let Some(code) = super::super::memory::test_code(&code) else {
            ctx.expect_true(false, "place for code");
            return;
        };
        let domain: &'static Domain = Box::leak(Box::new(Domain::new()));
        let (entered, passed) = (ENTERED.load(Ordering::Acquire), PASSED.load(Ordering::Acquire));
        *NEXT.lock() = Some((domain, code, how));
        scheduler::spawn_worker(crash, 50, "nt_crash_test");
        until(|| ENTERED.load(Ordering::Acquire) != entered);
        *WAITS.lock() = Some(domain);
        scheduler::spawn_worker(wait, 50, "nt_wait_test");
        crate::serial_println!("NT driver test: {}", name);
        ctx.expect_true(until(|| domain.dead()), name);
        ctx.expect_true(until(|| PASSED.load(Ordering::Acquire) != passed), "the waiting thread goes on");
    }
}
