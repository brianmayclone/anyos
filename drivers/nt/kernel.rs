// SPDX-License-Identifier: MIT
//! Functions of the Windows kernel and HAL that drivers import. Each entry
//! behaves as documented for its callers. Leave out what is not implemented.
use super::context;
use crate::{
    arch::x86::{pit, smp},
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::vec::Vec;
use core::ffi::c_void;

/// Drivers bring their own mapping size and expect zero-based numbers.
extern "win64" fn processors(_group: u16) -> u32 {
    smp::cpu_count() as u32
}
extern "win64" fn irql() -> u8 {
    context::irql()
}
extern "win64" fn physical_address(p: *const c_void) -> u64 {
    super::memory::physical(p as u64).unwrap_or(0)
}
/// Bounded text output of the C functions. `args` points to eight byte wide
/// argument slots, as in a Windows variable argument list.
unsafe fn expand(format: *const u8, mut args: *const u64, mut put: impl FnMut(u8)) {
    let mut f = format;
    let mut next = || {
        let v = args.read_unaligned();
        args = args.add(1);
        v
    };
    while *f != 0 {
        if *f != b'%' {
            put(*f);
            f = f.add(1);
            continue;
        }
        f = f.add(1);
        let (mut zero, mut left, mut hash) = (false, false, false);
        loop {
            match *f {
                b'0' => zero = true,
                b'-' => left = true,
                b'#' => hash = true,
                b'+' | b' ' => {}
                _ => break,
            }
            f = f.add(1);
        }
        let mut number = |f: &mut *const u8| {
            if **f == b'*' {
                *f = f.add(1);
                return next() as i32 as usize;
            }
            let mut n = 0;
            while (**f).is_ascii_digit() {
                n = n * 10 + usize::from(**f - b'0');
                *f = f.add(1);
            }
            n
        };
        let width = number(&mut f).min(64);
        let mut limit = usize::MAX;
        if *f == b'.' {
            f = f.add(1);
            limit = number(&mut f);
        }
        let mut wide = false;
        loop {
            match *f {
                b'l' if *f.add(1) == b'l' => {
                    wide = true;
                    f = f.add(1);
                }
                b'I' if *f.add(1) == b'6' => {
                    wide = true;
                    f = f.add(2);
                }
                b'I' | b'z' | b'j' | b't' => wide = true,
                // `long` has four bytes on Windows.
                b'l' | b'h' | b'w' => {}
                _ => break,
            }
            f = f.add(1);
        }
        let kind = *f;
        if kind == 0 {
            return;
        }
        f = f.add(1);
        let mut text = [0u8; 24];
        let mut n = 0;
        let mut negative = false;
        match kind {
            b'%' => {
                put(b'%');
                continue;
            }
            b'c' => {
                put(next() as u8);
                continue;
            }
            b's' => {
                let mut p = next() as *const u8;
                if p.is_null() {
                    p = b"(null)\0".as_ptr();
                }
                let mut len = 0;
                while len < limit.min(1024) && *p.add(len) != 0 {
                    len += 1;
                }
                (len..width).filter(|_| !left).for_each(|_| put(b' '));
                (0..len).for_each(|i| put(*p.add(i)));
                (len..width).filter(|_| left).for_each(|_| put(b' '));
                continue;
            }
            b'd' | b'i' | b'u' | b'x' | b'X' | b'p' => {
                let raw = next();
                let signed = matches!(kind, b'd' | b'i');
                let mut v = match (signed, wide || kind == b'p') {
                    (true, true) => {
                        negative = (raw as i64) < 0;
                        (raw as i64).unsigned_abs()
                    }
                    (true, false) => {
                        negative = (raw as i32) < 0;
                        (raw as i32).unsigned_abs().into()
                    }
                    (false, true) => raw,
                    (false, false) => raw & 0xffff_ffff,
                };
                let base = if matches!(kind, b'x' | b'X' | b'p') { 16 } else { 10 };
                loop {
                    let d = (v % base) as u8;
                    let letter = if kind == b'x' { b'a' } else { b'A' };
                    text[n] = if d < 10 { b'0' + d } else { letter + d - 10 };
                    n += 1;
                    v /= base;
                    if v == 0 {
                        break;
                    }
                }
            }
            _ => {
                put(b'?');
                next();
                continue;
            }
        }
        if hash && matches!(kind, b'x' | b'X') {
            put(b'0');
            put(b'x');
        }
        let used = n + usize::from(negative);
        if !zero && !left {
            (used..width).for_each(|_| put(b' '));
        }
        if negative {
            put(b'-');
        }
        if zero && !left {
            (used..width).for_each(|_| put(b'0'));
        }
        (0..n).rev().for_each(|i| put(text[i]));
        if left {
            (used..width).for_each(|_| put(b' '));
        }
    }
}
unsafe extern "win64" fn vsnprintf(out: *mut u8, size: usize, format: *const u8, args: *const u64) -> i32 {
    let mut n = 0;
    expand(format, args, |c| {
        if n < size {
            *out.add(n) = c;
        }
        n += 1;
    });
    if n < size {
        *out.add(n) = 0;
        return n as i32;
    }
    if n == size { n as i32 } else { -1 }
}
unsafe extern "win64" fn vsnprintf_s(
    out: *mut u8,
    size: usize,
    count: usize,
    format: *const u8,
    args: *const u64,
) -> i32 {
    let limit = size.saturating_sub(1).min(count);
    let mut n = 0;
    expand(format, args, |c| {
        if n < limit {
            *out.add(n) = c;
        }
        n += 1;
    });
    if size > 0 {
        *out.add(n.min(limit)) = 0;
    }
    if n <= limit { n as i32 } else { -1 }
}
/// Prints up to five arguments, the rest as zero.
unsafe extern "win64" fn print(format: *const u8, a: u64, b: u64, c: u64, d: u64, e: u64) -> i32 {
    let args = [a, b, c, d, e, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut text = [0u8; 160];
    let n = vsnprintf_s(text.as_mut_ptr(), text.len(), text.len(), format, args.as_ptr());
    let n = if n < 0 { text.len() - 1 } else { n as usize };
    let text = core::str::from_utf8(&text[..n]).unwrap_or("?");
    crate::serial_verbose_println!("NT driver: {}", text.trim_end());
    0
}
extern "win64" fn bug_check(code: u32) -> ! {
    bug_check_ex(code, 0, 0, 0, 0)
}
extern "win64" fn bug_check_ex(code: u32, a: u64, b: u64, c: u64, d: u64) -> ! {
    crate::serial_println!("NT driver: stop {:#x} ({:#x} {:#x} {:#x} {:#x})", code, a, b, c, d);
    context::abandon("driver reported a fatal error")
}
pub(super) extern "win64" fn stall(us: u32) {
    // Give others a chance during a long wait. The driver holds no lock below
    // DISPATCH_LEVEL.
    if us >= 200 && context::irql() < 2 {
        context::outside(|| busy_wait(us));
    } else {
        busy_wait(us);
    }
}
fn busy_wait(us: u32) {
    let start = pit::elapsed_100ns();
    while pit::elapsed_100ns().wrapping_sub(start) < u64::from(us) * 10 {
        core::hint::spin_loop();
    }
}

// ---- interrupt level and locks ---------------------------------------------
extern "win64" fn raise_irql(level: u8) -> u8 {
    context::raise(level)
}
extern "win64" fn lower_irql(level: u8) {
    context::lower(level);
}
extern "win64" fn lock_raise(_lock: *mut u64) -> u8 {
    context::raise(2)
}
extern "win64" fn unlock_lower(_lock: *mut u64, level: u8) {
    context::lower(level);
}
extern "win64" fn nothing() -> u32 {
    0
}
unsafe extern "win64" fn clear_lock(lock: *mut u64) {
    lock.write(0);
}
/// Doubly linked lists: a head with next and previous pointers.
unsafe extern "win64" fn insert_tail(head: *mut [u64; 2], entry: *mut [u64; 2], _lock: u64) -> u64 {
    let last = (*head)[1] as *mut [u64; 2];
    *entry = [head as u64, last as u64];
    (*last)[0] = entry as u64;
    (*head)[1] = entry as u64;
    if last == head { 0 } else { last as u64 }
}
unsafe extern "win64" fn remove_head(head: *mut [u64; 2], _lock: u64) -> u64 {
    let first = (*head)[0] as *mut [u64; 2];
    if first == head {
        return 0;
    }
    let next = (*first)[0] as *mut [u64; 2];
    (*head)[0] = next as u64;
    (*next)[1] = head as u64;
    first as u64
}

// ---- deferred calls ----------------------------------------------------------
unsafe extern "win64" fn init_dpc(dpc: *mut u8, routine: u64, argument: u64) {
    dpc.write_bytes(0, 64);
    dpc.write(0x13);
    dpc.add(0x18).cast::<u64>().write(routine);
    dpc.add(0x20).cast::<u64>().write(argument);
}
extern "win64" fn queue_dpc(dpc: *mut u8, a: u64, b: u64) -> u8 {
    context::defer(dpc as usize, a, b).into()
}
/// Run a KDPC that was taken from the queue.
pub(super) unsafe fn run_dpc(dpc: usize, a: u64, b: u64) {
    let p = dpc as *mut u8;
    let run: u64 = p.add(0x18).cast::<u64>().read();
    let run: unsafe extern "win64" fn(*mut u8, u64, u64, u64) = core::mem::transmute(run);
    run(p, p.add(0x20).cast::<u64>().read(), a, b);
}

// ---- events, mutexes, waits ---------------------------------------------------
/// Dispatcher header: kind, then the state at offset 4, then the wait list.
unsafe fn object(p: *mut u8, kind: u8, size: usize, state: i32) {
    p.write_bytes(0, size);
    p.write(kind);
    p.add(2).write((size / 4) as u8);
    p.add(4).cast::<i32>().write(state);
    let list = p.add(8) as u64;
    p.add(8).cast::<[u64; 2]>().write([list, list]);
}
const MUTANT: u8 = 2;
unsafe extern "win64" fn init_mutex(p: *mut u8, _level: u32) {
    object(p, MUTANT, 0x38, 1);
}
unsafe extern "win64" fn release_mutex(p: *mut u8, _wait: u8) -> i32 {
    let state = p.add(4).cast::<i32>();
    let old = state.read();
    state.write(old + 1);
    if old + 1 == 1 {
        p.add(0x28).cast::<u64>().write(0);
    }
    old
}
/// One attempt to take the object, as a satisfied wait would.
unsafe fn take(p: *mut u8) -> bool {
    let state = p.add(4).cast::<i32>();
    match p.read() & 0x7f {
        // Notification event, thread
        0 | 6 => state.read_volatile() > 0,
        MUTANT => {
            let owner = p.add(0x28).cast::<u64>();
            let me = u64::from(crate::task::scheduler::current_tid());
            let free = state.read_volatile() == 1 || owner.read() == me;
            if free {
                state.write(state.read() - 1);
                owner.write(me);
            }
            free
        }
        // Synchronization event and semaphore
        _ => {
            let ready = state.read_volatile() > 0;
            if ready {
                state.write(state.read() - 1);
            }
            ready
        }
    }
}
unsafe extern "win64" fn wait_single(p: *mut u8, _: u32, _: u8, _: u8, limit: *const i64) -> u32 {
    let limit = (!limit.is_null()).then(|| {
        let v = limit.read();
        // Negative: relative in 100 ns. A deadline is rare and ends at once.
        if v < 0 { v.unsigned_abs().div_ceil(10_000) } else { 0 }
    });
    if context::wait(limit, || take(p)) { 0 } else { 0x102 }
}
pub(super) unsafe extern "win64" fn init_event(p: *mut u8) {
    object(p, 0, 0x18, 0);
}
pub(super) unsafe extern "win64" fn set_event(p: *mut u8) {
    p.add(4).cast::<i32>().write_volatile(1);
}
pub(super) unsafe extern "win64" fn reset_event(p: *mut u8) {
    p.add(4).cast::<i32>().write_volatile(0);
}
/// Zero waits without a limit.
pub(super) unsafe extern "win64" fn wait_event(p: *mut u8, ms: u32) -> u8 {
    context::wait((ms != 0).then_some(ms.into()), || take(p)).into()
}

// ---- threads --------------------------------------------------------------------
struct Start {
    routine: u64,
    argument: u64,
    second: u64,
    domain: &'static context::Domain,
}
static STARTS: Spinlock<Vec<Start>> = Spinlock::new(Vec::new());
extern "C" fn thread() {
    let start = STARTS.lock().pop();
    if let Some(s) = start {
        if super::memory::leave_low_memory() {
            context::Context::join(s.domain);
            let run: extern "win64" fn(u64, u64) = unsafe { core::mem::transmute(s.routine) };
            run(s.argument, s.second);
            s.domain.exit();
            context::leave();
        }
    }
    scheduler::exit_current(0);
}
/// Run a driver routine on a thread of its own.
pub(super) fn spawn(routine: u64, argument: u64, second: u64) -> bool {
    let Some(domain) = context::domain() else { return false };
    STARTS.lock().push(Start { routine, argument, second, domain });
    scheduler::spawn_worker(thread, 55, "nt_thread") != 0 || {
        STARTS.lock().retain(|s| s.argument != argument || s.routine != routine);
        false
    }
}
unsafe extern "win64" fn create_thread(
    handle: *mut u64,
    _access: u32,
    _attributes: u64,
    _process: u64,
    _client: u64,
    routine: u64,
    argument: u64,
) -> u32 {
    if !spawn(routine, argument, 0) {
        return 0xc000_009a;
    }
    handle.write(0x1000);
    0
}

// ---- text and tables --------------------------------------------------------------
unsafe extern "win64" fn init_unicode(out: *mut u8, text: *const u16) {
    let mut n = 0;
    while !text.is_null() && n < 32_766 && *text.add(n) != 0 {
        n += 1;
    }
    out.cast::<u16>().write(n as u16 * 2);
    out.add(2).cast::<u16>().write(if text.is_null() { 0 } else { n as u16 * 2 + 2 });
    out.add(8).cast::<u64>().write(text as u64);
}
unsafe extern "win64" fn init_bitmap(out: *mut u8, bits: u64, count: u32) {
    out.cast::<u32>().write(count);
    out.add(8).cast::<u64>().write(bits);
}
/// Address of a kernel function by name, or zero when anyOS lacks it.
unsafe extern "win64" fn routine_address(name: *const u8) -> u64 {
    let n = usize::from(name.cast::<u16>().read()) / 2;
    let text = name.add(8).cast::<*const u16>().read();
    let mut ascii = [0u8; 64];
    if n > ascii.len() {
        return 0;
    }
    for (i, c) in ascii[..n].iter_mut().enumerate() {
        *c = text.add(i).read_unaligned() as u8;
    }
    let Ok(name) = core::str::from_utf8(&ascii[..n]) else { return 0 };
    let found = find(name);
    if found.is_none() {
        crate::serial_verbose_println!("NT driver: optional function {} absent", name);
    }
    found.unwrap_or(0)
}
extern "win64" fn pure_call() -> ! {
    context::abandon("driver called a missing method")
}
/// Processor zero runs all driver code as far as drivers can tell. Data they
/// keep per processor then stays with the gate.
unsafe extern "win64" fn processor_number(out: *mut u32) -> u32 {
    if !out.is_null() {
        out.write(0);
    }
    0
}
unsafe extern "win64" fn processor_index(number: *const u8) -> u32 {
    let (group, n) = (number.cast::<u16>().read(), number.add(2).read());
    if group == 0 && u32::from(n) < processors(0) { n.into() } else { u32::MAX }
}
unsafe extern "win64" fn processor_from_index(index: u32, out: *mut u32) -> u32 {
    if index >= processors(0) {
        return 0xc000_000d;
    }
    out.write(index << 16);
    0
}
unsafe extern "win64" fn mapped_address(mdl: *const u8) -> u64 {
    mdl.add(0x18).cast::<u64>().read()
}
extern "win64" fn not_found() -> u32 {
    0xc000_0034
}

pub(super) fn find(name: &str) -> Option<u64> {
    let f = match name {
        "DbgPrint" => print as *const () as usize,
        "KeBugCheck" => bug_check as *const () as usize,
        "KeBugCheckEx" => bug_check_ex as *const () as usize,
        "KeGetCurrentIrql" => irql as *const () as usize,
        "KeQueryActiveProcessorCountEx" | "KeQueryMaximumProcessorCountEx" => {
            processors as *const () as usize
        }
        "KeStallExecutionProcessor" => stall as *const () as usize,
        "MmGetPhysicalAddress" => physical_address as *const () as usize,
        "MmGetSystemRoutineAddress" => routine_address as *const () as usize,
        "MmMapLockedPagesSpecifyCache" => mapped_address as *const () as usize,
        "ExInterlockedInsertTailList" => insert_tail as *const () as usize,
        "ExInterlockedRemoveHeadList" => remove_head as *const () as usize,
        "KeAcquireSpinLockRaiseToDpc" => lock_raise as *const () as usize,
        "KeReleaseSpinLock" => unlock_lower as *const () as usize,
        // The caller is at DISPATCH_LEVEL and the gate keeps others out.
        "KeAcquireSpinLockAtDpcLevel" | "KeReleaseSpinLockFromDpcLevel" => {
            nothing as *const () as usize
        }
        "KeInitializeSpinLock" => clear_lock as *const () as usize,
        "KfRaiseIrql" => raise_irql as *const () as usize,
        "KeLowerIrql" => lower_irql as *const () as usize,
        "KeInitializeDpc" => init_dpc as *const () as usize,
        "KeInsertQueueDpc" => queue_dpc as *const () as usize,
        "KeInitializeMutex" => init_mutex as *const () as usize,
        "KeReleaseMutex" => release_mutex as *const () as usize,
        "KeWaitForSingleObject" => wait_single as *const () as usize,
        "KeGetCurrentProcessorNumberEx" => processor_number as *const () as usize,
        "KeGetProcessorIndexFromNumber" => processor_index as *const () as usize,
        "KeGetProcessorNumberFromIndex" => processor_from_index as *const () as usize,
        "PsCreateSystemThread" => create_thread as *const () as usize,
        "RtlInitUnicodeString" => init_unicode as *const () as usize,
        "RtlInitializeBitMap" => init_bitmap as *const () as usize,
        "_vsnprintf" => vsnprintf as *const () as usize,
        "_vsnprintf_s" => vsnprintf_s as *const () as usize,
        "_purecall" => pure_call as *const () as usize,
        // There are no device objects or WMI consumers yet.
        "IoGetDeviceProperty" => not_found as *const () as usize,
        // Trace messages have no reader. Drivers call the function unchecked.
        "WmiTraceMessage" => nothing as *const () as usize,
        "WmiQueryTraceInformation" => not_found as *const () as usize,
        "IoWMIRegistrationControl" | "IofCompleteRequest" => nothing as *const () as usize,
        _ => return None,
    };
    Some(f as u64)
}
