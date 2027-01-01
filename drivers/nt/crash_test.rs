// SPDX-License-Identifier: MIT
//! Real crashes of driver code, one device each: the device stops, its gate opens
//! for the thread that waits for it, and the system goes on.
use super::super::system::work::io_ex;
use super::{leave, pause, within, Context, Domain};
use crate::{arch::x86::pit, sync::spinlock::Spinlock, task::scheduler};
use alloc::{boxed::Box, vec::Vec};
use core::sync::atomic::{AtomicU32, AtomicU64, AtomicU8, AtomicUsize, Ordering};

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
            let item = Box::leak(Box::new([0u8; 32]));
            unsafe { io_ex(item.as_mut_ptr(), waits as *const () as u64, 1, number) };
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

// Looks at memory and calls nothing until the number at rcx is set, and then tells
// whether its registers and the carry flag are still what they were.
core::arch::global_asm!(
    "nt_test_looks:",
    "push rbx", "push rbp", "push rsi", "push rdi", "push r12", "push r13", "push r14", "push r15",
    "mov rbx, rcx",
    "mov rax, 0x1101", "mov rdx, 0x1102", "mov rbp, 0x1103", "mov rsi, 0x1104", "mov rdi, 0x1105",
    "mov r8, 0x1106", "mov r9, 0x1107", "mov r10, 0x1108", "mov r11, 0x1109", "mov r12, 0x110a",
    "mov r13, 0x110b", "mov r14, 0x110c", "mov r15, 0x110d",
    "movq xmm0, rax", "movq xmm15, r15",
    "stc",
    "2: pause", "mov ecx, [rbx]", "jrcxz 2b",
    "adc rax, 0",
    "add rax, rdx", "add rax, rbp", "add rax, rsi", "add rax, rdi", "add rax, r8", "add rax, r9", "add rax, r10",
    "add rax, r11", "add rax, r12", "add rax, r13", "add rax, r14", "add rax, r15",
    "movq rcx, xmm0", "add rax, rcx", "movq rcx, xmm15", "add rax, rcx",
    "pop r15", "pop r14", "pop r13", "pop r12", "pop rdi", "pop rsi", "pop rbp", "pop rbx",
    "ret",
    "nt_test_looks_end:",
);
extern "C" {
    static nt_test_looks: u8;
    static nt_test_looks_end: u8;
}
/// 1101h to 110dh, the first and the last once more, and the carry flag
const INTACT: u64 = 13 * 0x1100 + 91 + 0x1101 + 0x110d + 1;
static LOOKS: Spinlock<Option<(&'static Domain, u64, u64)>> = Spinlock::new(None);
static RESULT: AtomicU64 = AtomicU64::new(0);
static SET: AtomicU32 = AtomicU32::new(0);
/// Work items that came to their turn
static RAN: AtomicU32 = AtomicU32::new(0);
static LEVEL: AtomicU8 = AtomicU8::new(0);
/// `RAN` when `ends_the_loop` looked
static CAME: AtomicU32 = AtomicU32::new(UNKNOWN);
const UNKNOWN: u32 = u32::MAX;
/// The tests run in the idle thread of the only processor. A loop at DISPATCH_LEVEL
/// leaves it no time, so a thread above the loop looks and ends it.
extern "C" fn ends_the_loop() {
    pause(300);
    CAME.store(RAN.load(Ordering::Acquire), Ordering::Release);
    SET.store(1, Ordering::Release);
    scheduler::exit_current(0);
}

/// pcmpeqd xmm0, xmm0 / pcmpeqd xmm15, xmm15 / mov rax, function / jmp rax: the work
/// item uses the registers that the other thread has in use. Only code of a driver may.
fn changes() -> Vec<u8> {
    let mut code = Vec::from([0x66, 0x0f, 0x76, 0xc0, 0x66, 0x45, 0x0f, 0x76, 0xff, 0x48, 0xb8]);
    code.extend((sets as *const () as u64).to_le_bytes());
    code.extend([0xff, 0xe0]);
    code
}
unsafe extern "win64" fn sets(_: u64, _: u64, _: u64) {
    RAN.fetch_add(1, Ordering::AcqRel);
    SET.store(1, Ordering::Release);
}
extern "C" fn looks_at_memory() {
    let next = LOOKS.lock().take();
    if let Some((domain, code, changes)) = next.filter(|_| super::super::memory::leave_low_memory()) {
        let context = Context::join(domain);
        let item = Box::leak(Box::new([0u8; 32]));
        unsafe { io_ex(item.as_mut_ptr(), changes, 1, 0) };
        let run: extern "win64" fn(u64) -> u64 = unsafe { core::mem::transmute(code) };
        let result = context.at(LEVEL.load(Ordering::Relaxed), || run(&raw const SET as u64));
        RESULT.store(result, Ordering::Release);
        domain.exit();
        leave();
    }
    scheduler::exit_current(0);
}
core::arch::global_asm!(
    // Call the function in rcx with arguments in all places until the number at rdx is
    // set. 0 if one call found something else.
    "nt_test_calls:",
    "push rbx",
    "push rsi",
    "sub rsp, 40",
    "mov rbx, rcx",
    "mov rsi, rdx",
    "2:",
    "mov rax, 0x1111222233334441",
    ".byte 0x66, 0x48, 0x0f, 0x6e, 0xc0", // movq xmm0, rax
    "inc rax",
    ".byte 0x66, 0x48, 0x0f, 0x6e, 0xc8", // movq xmm1, rax
    "inc rax",
    ".byte 0x66, 0x48, 0x0f, 0x6e, 0xd0", // movq xmm2, rax
    "inc rax",
    ".byte 0x66, 0x48, 0x0f, 0x6e, 0xd8", // movq xmm3, rax
    "mov ecx, 21",
    "mov edx, 22",
    "mov r8d, 23",
    "mov r9d, 24",
    "mov qword ptr [rsp + 32], 25",
    "call rbx",
    "test rax, rax",
    "jz 3f",
    "cmp dword ptr [rsi], 0",
    "je 2b",
    "3:",
    "add rsp, 40",
    "pop rsi",
    "pop rbx",
    "ret",
    // 1 if all arguments are as above
    "nt_test_arguments:",
    "xor eax, eax",
    "cmp rcx, 21",
    "jne 4f",
    "cmp rdx, 22",
    "jne 4f",
    "cmp r8, 23",
    "jne 4f",
    "cmp r9, 24",
    "jne 4f",
    "cmp qword ptr [rsp + 40], 25",
    "jne 4f",
    "mov r11, 0x1111222233334441",
    ".byte 0x66, 0x49, 0x0f, 0x7e, 0xc2", // movq r10, xmm0
    "cmp r10, r11",
    "jne 4f",
    "inc r11",
    ".byte 0x66, 0x49, 0x0f, 0x7e, 0xca", // movq r10, xmm1
    "cmp r10, r11",
    "jne 4f",
    "inc r11",
    ".byte 0x66, 0x49, 0x0f, 0x7e, 0xd2", // movq r10, xmm2
    "cmp r10, r11",
    "jne 4f",
    "inc r11",
    ".byte 0x66, 0x49, 0x0f, 0x7e, 0xda", // movq r10, xmm3
    "cmp r10, r11",
    "jne 4f",
    "mov eax, 1",
    "4:",
    "ret",
    "nt_test_calls_end:",
);
extern "win64" {
    fn nt_test_calls(function: u64, set: u64) -> u64;
    fn nt_test_arguments();
    fn nt_test_calls_end();
}
/// This code is part of the kernel, and uses registers as a driver does.
pub(super) fn uses_fpu(rip: u64) -> bool {
    (nt_test_calls as *const () as u64..nt_test_calls_end as *const () as u64).contains(&rip)
}
/// A thread that does nothing but call a function of anyOS
extern "win64" fn calls_with_border(set: u64) -> u64 {
    let function = super::super::border::through("test", nt_test_arguments as *const () as u64);
    if unsafe { nt_test_calls(function, set) } == 1 { INTACT } else { 1 }
}
/// The same as it was before: the timer never finds it in code of the driver.
extern "win64" fn calls_directly(set: u64) -> u64 {
    if unsafe { nt_test_calls(nt_test_arguments as *const () as u64, set) } == 1 { INTACT } else { 1 }
}

/// A work item runs beside a thread that only looks at memory, and that thread notices
/// nothing. At DISPATCH_LEVEL it keeps the others out.
pub(crate) fn test_turns(ctx: &mut crate::kunit::TestContext) {
    let (from, to) = (&raw const nt_test_looks, &raw const nt_test_looks_end);
    let code = unsafe { core::slice::from_raw_parts(from, to as usize - from as usize) };
    // The same behind a call, so with the stack at the other half of 16 bytes: the
    // frame of an interrupt then lies elsewhere.
    let mut behind = Vec::from([0xe8, 1, 0, 0, 0, 0xc3]);
    behind.extend(code);
    let places = [code, &behind, &changes()].map(super::super::memory::test_code);
    let [Some(first), Some(second), Some(changes)] = places else {
        ctx.expect_true(false, "place for code");
        return;
    };
    let border = calls_with_border as *const () as u64;
    let directly = calls_directly as *const () as u64;
    for (at, level, beside) in [
        (first, 0, true), (second, 0, true), (first, 2, false), (second, 2, false),
        (border, 0, true), (border, 2, false), (directly, 0, false),
    ] {
        let domain: &'static Domain = Box::leak(Box::new(Domain::new()));
        domain.apart.store(true, Ordering::Relaxed);
        let ran = RAN.load(Ordering::Acquire);
        SET.store(0, Ordering::Release);
        RESULT.store(0, Ordering::Release);
        LEVEL.store(level, Ordering::Relaxed);
        *LOOKS.lock() = Some((domain, at, changes));
        CAME.store(UNKNOWN, Ordering::Release);
        scheduler::spawn_worker(ends_the_loop, 90, "nt_turn_end");
        scheduler::spawn_worker(looks_at_memory, 50, "nt_turn_test");
        ctx.expect_true(until(|| CAME.load(Ordering::Acquire) != UNKNOWN), "the loop ends");
        let came = CAME.load(Ordering::Acquire) != ran;
        crate::serial_println!("NT driver test: code at {:#x}, level {}, work item beside it: {}", at, level, came);
        ctx.expect_true(came == beside, "the work item runs when it may");
        ctx.expect_true(until(|| RESULT.load(Ordering::Acquire) != 0), "the thread goes on");
        ctx.expect_true(RESULT.load(Ordering::Acquire) == INTACT, "with all its registers");
        // It must not come in the middle of the next one.
        ctx.expect_true(until(|| RAN.load(Ordering::Acquire) != ran), "the work item runs in the end");
    }
    ctx.expect_true(super::super::turns::test_raised(), "a level in the register of the processor counts as well");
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

/// A driver that copies a text with its length.
fn copies_text(out: u64, from: u64) -> Vec<u8> {
    let function = super::super::kernel::find("RtlCopyUnicodeString").unwrap_or(0);
    let mut code = Vec::from([0x48, 0x83, 0xec, 0x28, 0x48, 0xb9]);
    code.extend(out.to_le_bytes());
    code.extend([0x48, 0xba]);
    code.extend(from.to_le_bytes());
    code.extend([0x48, 0xb8]);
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
    // Length and room of a text, then its place
    let (mut target, lost) = (Box::new([32u64 << 16, good]), Box::new([16u64 << 16 | 16, 8]));
    let (target, lost) = (target.as_mut_ptr() as u64, lost.as_ptr() as u64);
    let all = [
        ("empty pointer", empty.clone(), How::Usual),
        ("on a thread of the driver", empty.clone(), How::Started),
        ("on an unknown thread", empty, How::Lost),
        ("wild jump", jump.clone(), How::Usual),
        ("wild jump on an unknown thread", jump, How::Lost),
        ("copy to an empty pointer", copies(0, good), How::Usual),
        ("copy from no address at all", copies(good, 0x4346_e800_0000_21ba), How::Usual),
        ("text in an empty object", copies_text(target, 8), How::Usual),
        ("text without a place", copies_text(target, lost), How::Usual),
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

/// On each processor two programs compute without a pause. How long does a new thread of a
/// driver wait for its first turn, and how long does it take if it waits for its device
/// again and again? Below the programs each time costs up to 80 turns of others.
pub(crate) fn test_new_thread(ctx: &mut crate::kunit::TestContext) {
    new_thread(ctx, true);
    new_thread(ctx, false);
}
fn new_thread(ctx: &mut crate::kunit::TestContext, card: bool) {
    const RANK: u8 = crate::task::abi::NORMAL_USER_PRIORITY;
    static UNTIL: AtomicU32 = AtomicU32::new(0);
    static FROM: AtomicU32 = AtomicU32::new(0);
    static BEGAN: AtomicU32 = AtomicU32::new(0);
    static BEGUN: AtomicU32 = AtomicU32::new(0);
    static COMPUTING: AtomicU32 = AtomicU32::new(0);
    static BESIDE: AtomicU32 = AtomicU32::new(0);
    static PLACE: Spinlock<Option<&'static Domain>> = Spinlock::new(None);
    static ENDED: AtomicU32 = AtomicU32::new(0);
    const TIME: u32 = 400;
    const TIMES: u32 = 20;
    fn left() -> u32 {
        UNTIL.load(Ordering::SeqCst).saturating_sub(pit::get_ticks())
    }
    extern "C" fn computes() {
        COMPUTING.fetch_add(1, Ordering::SeqCst);
        while left() != 0 {
            core::hint::spin_loop();
        }
        COMPUTING.fetch_sub(1, Ordering::SeqCst);
        scheduler::exit_current(0);
    }
    // Above those that compute. The thread of this test only runs when no other one does,
    // so it could not even start the second of them.
    extern "C" fn hands_over() {
        let all = 2 * u32::from(crate::arch::x86::smp::cpu_count());
        for _ in 0..all {
            BEGUN.fetch_add(u32::from(scheduler::spawn_worker(computes, RANK, "nt_computes") != 0), Ordering::SeqCst);
        }
        pause(20);
        // Each of them has computed by now, and none has ended.
        BESIDE.store(COMPUTING.load(Ordering::SeqCst), Ordering::SeqCst);
        let domain = PLACE.lock().take();
        FROM.store(pit::get_ticks(), Ordering::SeqCst);
        domain.map(|d| super::super::kernel::spawn_in(d, begins as *const () as u64, 0));
        scheduler::exit_current(0);
    }
    extern "win64" fn begins(_: u64, _: u64) {
        BEGAN.store(pit::get_ticks(), Ordering::SeqCst);
        (0..TIMES).for_each(|_| pause(1));
        ENDED.store(pit::get_ticks(), Ordering::SeqCst);
    }
    let domain: &'static Domain = Box::leak(Box::new(Domain::new()));
    domain.apart.store(card, Ordering::Relaxed);
    for counter in [&FROM, &BEGAN, &ENDED, &BEGUN, &COMPUTING, &BESIDE] {
        counter.store(0, Ordering::SeqCst);
    }
    *PLACE.lock() = Some(domain);
    UNTIL.store(pit::get_ticks() + TIME, Ordering::SeqCst);
    let hands = scheduler::spawn_worker(hands_over, 120, "nt_hands_over") != 0;
    let limit = pit::get_ticks();
    while left() != 0 || (ENDED.load(Ordering::SeqCst) == 0 && pit::get_ticks() - limit < 2 * TIME) {
        pause(5);
    }
    let [from, began, ended] = [&FROM, &BEGAN, &ENDED].map(|c| c.load(Ordering::SeqCst));
    let beside = BESIDE.load(Ordering::SeqCst);
    let waited = (from != 0).then(|| began.checked_sub(from)).flatten();
    let took = (began != 0).then(|| ended.checked_sub(began)).flatten();
    crate::serial_println!("NT driver test: a new thread of a {} beside {} that compute waited {:?} ms, {} waits of 1 ms took {:?} ms",
        if card { "card" } else { "driver" }, beside, waited, TIMES, took);
    ctx.expect_true(hands && beside >= 2 && beside == BEGUN.load(Ordering::SeqCst), "others compute");
    ctx.expect_true(waited.is_some_and(|ms| ms <= 50), "a new thread has its turn soon");
    ctx.expect_true(took.is_some_and(|ms| ms <= 200), "and each time that it waited");
}

/// A thread of a driver of a card never comes out of its loop, and eight programs compute.
/// All of them go on, each with about the same share of the processors.
pub(crate) fn test_loop_beside_programs(ctx: &mut crate::kunit::TestContext) {
    const PROGRAMS: usize = 8;
    const TIME: u32 = 900;
    static UNTIL: AtomicU32 = AtomicU32::new(0);
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    static PLACE: Spinlock<Option<&'static Domain>> = Spinlock::new(None);
    /// Milliseconds in which each of them had a processor, the driver last
    static HAD: [AtomicU32; PROGRAMS + 1] = [const { AtomicU32::new(0) }; PROGRAMS + 1];
    fn compute(own: &AtomicU32) {
        let mut last = 0;
        loop {
            let now = pit::get_ticks();
            if now >= UNTIL.load(Ordering::SeqCst) {
                return;
            }
            if now != last {
                last = now;
                own.fetch_add(1, Ordering::SeqCst);
            }
            core::hint::spin_loop();
        }
    }
    extern "C" fn program() {
        compute(&HAD[NEXT.fetch_add(1, Ordering::SeqCst) % PROGRAMS]);
        scheduler::exit_current(0);
    }
    extern "win64" fn driver(_: u64, _: u64) {
        compute(&HAD[PROGRAMS]);
    }
    // Above all of them, or it could not start the second one
    extern "C" fn begins() {
        UNTIL.store(pit::get_ticks() + TIME, Ordering::SeqCst);
        if let Some(domain) = PLACE.lock().take() {
            super::super::kernel::spawn_in(domain, driver as *const () as u64, 0);
        }
        for _ in 0..PROGRAMS {
            scheduler::spawn_worker(program, crate::task::abi::NORMAL_USER_PRIORITY, "nt_program");
        }
        scheduler::exit_current(0);
    }
    let domain: &'static Domain = Box::leak(Box::new(Domain::new()));
    domain.apart.store(true, Ordering::Relaxed);
    *PLACE.lock() = Some(domain);
    UNTIL.store(u32::MAX, Ordering::SeqCst);
    let begun = scheduler::spawn_worker(begins, 120, "nt_begins") != 0;
    while begun && pit::get_ticks() < UNTIL.load(Ordering::SeqCst) {
        pause(5);
    }
    let had: [u32; PROGRAMS + 1] = core::array::from_fn(|i| HAD[i].load(Ordering::SeqCst));
    crate::serial_println!("NT driver test: beside a driver in a loop, ms of {} for each program and the driver: {:?}", TIME, had);
    // An equal share of one processor, and half of it for the turns of everybody else
    let least = TIME / (PROGRAMS as u32 + 1) / 2;
    ctx.expect_true(had[PROGRAMS] >= least, "the driver was in its loop");
    ctx.expect_true(had[..PROGRAMS].iter().all(|ms| *ms >= least), "and every program went on");
    // With more than one processor they also go on beside one that never gives up its own.
    ctx.expect_true(had[..PROGRAMS].iter().all(|ms| had[PROGRAMS] < ms * 2), "with about the same share");
}

/// Many short threads one after the other, as for work items
pub(crate) fn test_spare(ctx: &mut crate::kunit::TestContext) {
    const THREADS: u32 = 40;
    static PLACE: Spinlock<Option<&'static Domain>> = Spinlock::new(None);
    static SEEN: Spinlock<Vec<(usize, bool)>> = Spinlock::new(Vec::new());
    extern "C" fn short() {
        let Some(domain) = *PLACE.lock() else { return scheduler::exit_current(1) };
        let c = Context::join(domain);
        let clean = c.irql.load(Ordering::Relaxed) == 0 && c.critical.load(Ordering::Relaxed) == 0
            && c.moving.iter().all(|m| m.load(Ordering::Relaxed) == 0) && c.caller.owner() == 0;
        // It ends in the middle of something.
        c.raise(2);
        c.critical.store(3, Ordering::Relaxed);
        c.moving[2].store(8, Ordering::Relaxed);
        let place = core::ptr::from_ref(c) as usize;
        domain.exit();
        leave();
        SEEN.lock().push((place, clean));
        scheduler::exit_current(0);
    }
    let mut first = Vec::new();
    for _ in 0..2 {
        SEEN.lock().clear();
        let domain: &'static Domain = Box::leak(Box::new(Domain::new()));
        *PLACE.lock() = Some(domain);
        for i in 0..THREADS {
            if scheduler::spawn_worker(short, 50, "nt_short_test") == 0 {
                break;
            }
            within(5000, || SEEN.lock().len() as u32 > i);
        }
        let seen = core::mem::take(&mut *SEEN.lock());
        ctx.expect_true(seen.len() as u32 == THREADS, "all of them come to an end");
        ctx.expect_true(seen.iter().all(|s| s.1), "each begins with a clean record");
        let mut places: Vec<usize> = seen.iter().map(|s| s.0).collect();
        places.sort_unstable();
        places.dedup();
        ctx.expect_true(places.len() == 1, "they use one record");
        ctx.expect_true(places.iter().all(|p| !first.contains(p)), "another driver has its own");
        first = places;
    }
}
