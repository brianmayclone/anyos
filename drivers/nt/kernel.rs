// SPDX-License-Identifier: MIT
//! Functions of the Windows kernel and HAL that drivers import. Each entry
//! behaves as documented for its callers. Leave out what is not implemented.
use super::context;
use crate::{
    arch::x86::pit,
    sync::spinlock::Spinlock,
    task::scheduler,
};
use alloc::vec::Vec;
use core::ffi::c_void;

/// Only one thread at a time runs a driver, so it sees one processor.
pub(super) extern "win64" fn processors(_group: u16) -> u32 {
    1
}
extern "win64" fn irql() -> u8 {
    context::irql()
}
extern "win64" fn physical_address(p: *const c_void) -> u64 {
    super::memory::physical(p as u64).unwrap_or_else(|| {
        super::system::NOWHERE.fetch_add(1, core::sync::atomic::Ordering::Relaxed);
        0
    })
}
/// Bounded text output of the C functions. `args` points to eight byte wide
/// argument slots, as in a Windows variable argument list.
///
/// Wide functions pass `wide_text`: `%s` then names UTF-16 text.
unsafe fn expand(format: *const u8, mut args: *const u64, wide_text: bool, mut put: impl FnMut(u8)) {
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
        let (mut wide, mut long) = (false, false);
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
                b'l' | b'w' => long = true,
                b'h' => {}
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
            // Counted strings: bytes, or UTF-16 with a prefix
            b'Z' => {
                let p = next() as *const u8;
                if !p.is_null() {
                    let step = if long { 2 } else { 1 };
                    let n = usize::from(p.cast::<u16>().read()) / step;
                    let data = p.add(8).cast::<*const u8>().read();
                    (0..n.min(1024)).for_each(|i| put(*data.add(i * step)));
                }
                continue;
            }
            b's' | b'S' if long || wide_text == (kind == b's') => {
                let p = next() as *const u16;
                let mut len = 0;
                while !p.is_null() && len < limit.min(1024) && *p.add(len) != 0 {
                    len += 1;
                }
                (len..width).filter(|_| !left).for_each(|_| put(b' '));
                (0..len).for_each(|i| put(*p.add(i) as u8));
                (len..width).filter(|_| left).for_each(|_| put(b' '));
                continue;
            }
            b's' | b'S' => {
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
    expand(format, args, false, |c| {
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
    expand(format, args, false, |c| {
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
/// What a driver tells a debugger
fn say(text: &str) {
    if super::trace::on() || crate::drivers::serial::is_verbose() {
        crate::serial_println!("NT driver: {}", text.trim_end());
    }
}
/// Prints up to five arguments, the rest as zero.
unsafe extern "win64" fn print(format: *const u8, a: u64, b: u64, c: u64, d: u64, e: u64) -> i32 {
    let args = [a, b, c, d, e, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    let mut text = [0u8; 160];
    let n = vsnprintf_s(text.as_mut_ptr(), text.len(), text.len(), format, args.as_ptr());
    let n = if n < 0 { text.len() - 1 } else { n as usize };
    let text = core::str::from_utf8(&text[..n]).unwrap_or("?");
    say(text);
    0
}
unsafe extern "win64" fn print_list(_component: u32, _level: u32, format: *const u8, args: *const u64) -> u32 {
    let mut text = [0u8; 160];
    let n = vsnprintf_s(text.as_mut_ptr(), text.len(), text.len(), format, args);
    let n = if n < 0 { text.len() - 1 } else { n as usize };
    say(core::str::from_utf8(&text[..n]).unwrap_or("?"));
    0
}
/// A check in a driver built for tests failed. It goes on, as without a debugger.
unsafe extern "win64" fn failed_check(what: *const u8, _file: *const u8, line: u32, _message: u64) {
    let text: &[u8] = if what.is_null() { b"" } else { core::slice::from_raw_parts(what, strlen(what).min(120)) };
    crate::serial_println!("NT driver: check failed in line {}: {}", line, core::str::from_utf8(text).unwrap_or("?"));
}
extern "win64" fn bug_check(code: u32) -> ! {
    bug_check_ex(code, 0, 0, 0, 0)
}
extern "win64" fn bug_check_ex(code: u32, a: u64, b: u64, c: u64, d: u64) -> ! {
    crate::serial_println!("NT driver: stop {:#x} ({:#x} {:#x} {:#x} {:#x})", code, a, b, c, d);
    context::abandon("driver reported a fatal error")
}
pub(super) extern "win64" fn stall(us: u32) {
    // Also a driver that holds a spin lock must not go on once it is stopped.
    context::end_if_dead();
    // Give others a chance during a long wait. The driver holds no lock below
    // DISPATCH_LEVEL.
    if context::stalled(us) {
        // Many short waits in a row: the driver polls for something that
        // another of its threads may have to deliver.
        context::outside(|| context::pause(1));
    } else if us >= 200 && context::irql() < 2 {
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
pub(super) unsafe extern "win64" fn init_dpc(dpc: *mut u8, routine: u64, argument: u64) {
    dpc.write_bytes(0, 64);
    dpc.write(0x13);
    super::dpc::set_importance(dpc, super::dpc::MEDIUM);
    dpc.add(0x18).cast::<u64>().write(routine);
    dpc.add(0x20).cast::<u64>().write(argument);
}
unsafe extern "win64" fn queue_dpc(dpc: *mut u8, a: u64, b: u64) -> u8 {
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
pub(super) unsafe fn object(p: *mut u8, kind: u8, size: usize, state: i32) {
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
pub(super) unsafe fn take(p: *mut u8) -> bool {
    let state = p.add(4).cast::<i32>();
    match p.read() & 0x7f {
        // Notification event, thread, notification timer
        0 | 6 | 8 => state.read_volatile() > 0,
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
/// Time limit of a wait in ms, or none. Negative values are relative in units
/// of 100 ns. A deadline is rare and ends at once.
pub(super) unsafe fn limit(p: *const i64) -> Option<u64> {
    (!p.is_null()).then(|| {
        let v = p.read();
        if v < 0 { v.unsigned_abs().div_ceil(10_000) } else { 0 }
    })
}
unsafe extern "win64" fn wait_single(p: *mut u8, _: u32, _: u8, _: u8, limit: *const i64) -> u32 {
    if context::wait(self::limit(limit), || take(p)) { 0 } else { 0x102 }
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
    /// Thread object that others wait for, or zero
    object: u64,
    domain: &'static context::Domain,
}
/// Objects of running driver threads by thread number
static OBJECTS: Spinlock<Vec<(u32, u64)>> = Spinlock::new(Vec::new());
/// Only live threads created with a Windows thread object may change
/// their own scheduling priority. Never interpret a handle as a TID.
pub(super) fn own_thread(tid: u32) -> Option<u64> {
    OBJECTS.lock().iter().find(|(t, _)| *t == tid).map(|(_, object)| *object)
}
fn signal_end() {
    let tid = scheduler::current_tid();
    let mut objects = OBJECTS.lock();
    if let Some(i) = objects.iter().position(|(t, _)| *t == tid) {
        let (_, object) = objects.swap_remove(i);
        unsafe { set_event(object as *mut u8) };
    }
}
/// This thread ends without a word to those that wait for it: the driver has ended.
pub(super) fn forget_thread() {
    let tid = scheduler::current_tid();
    OBJECTS.lock().retain(|(t, _)| *t != tid);
}
extern "win64" fn end_thread(_status: u32) -> ! {
    signal_end();
    context::finish()
}
static STARTS: Spinlock<Vec<Start>> = Spinlock::new(Vec::new());
extern "C" fn thread() {
    let start = STARTS.lock().pop();
    if let Some(s) = start {
        if super::memory::leave_low_memory() {
            context::Context::join(s.domain);
            s.domain.came();
            let run: extern "win64" fn(u64, u64) = unsafe { core::mem::transmute(s.routine) };
            if s.object != 0 {
                if s.domain.apart.load(core::sync::atomic::Ordering::Relaxed) {
                    super::memory::be(s.object);
                }
                OBJECTS.lock().push((scheduler::current_tid(), s.object));
            }
            run(s.argument, s.second);
            signal_end();
            s.domain.exit();
            context::leave();
        } else {
            s.domain.came();
        }
    }
    scheduler::exit_current(0);
}
/// Run a driver routine on a thread of its own.
pub(super) fn spawn(routine: u64, argument: u64, second: u64) -> bool {
    spawn_with(routine, argument, second, 0)
}
fn spawn_with(routine: u64, argument: u64, second: u64, object: u64) -> bool {
    context::domain().is_some_and(|domain| start(domain, routine, argument, second, object))
}
/// The same from a thread outside the driver
pub(super) fn spawn_in(domain: &'static context::Domain, routine: u64, argument: u64) -> bool {
    start(domain, routine, argument, 0, 0)
}
fn start(domain: &'static context::Domain, routine: u64, argument: u64, second: u64, object: u64) -> bool {
    if !domain.comes() {
        return false;
    }
    STARTS.lock().push(Start { routine, argument, second, object, domain });
    scheduler::spawn_worker(thread, domain.priority(context::DRIVERS), "nt_thread") != 0 || {
        STARTS.lock().retain(|s| s.argument != argument || s.routine != routine);
        domain.came();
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
    let thread = super::memory::allocate(super::memory::OBJECT);
    if thread.is_null() {
        return 0xc000_009a;
    }
    thread.write_bytes(0, super::memory::OBJECT);
    object(thread, 6, 0x18, 0);
    let handles = context::domain().map(|d| &d.threads);
    let known = handles.is_some_and(|h| h.lock().add(thread as u64));
    if !known || !spawn_with(routine, argument, 0, thread as u64) {
        handles.inspect(|h| h.lock().remove(thread as u64));
        super::memory::free(thread);
        return 0xc000_009a;
    }
    // The object stays: the driver may wait for it at any later time.
    handle.write(thread as u64);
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
    routine(name, find)
}
/// The same for a kind of driver with functions of its own
pub(super) unsafe fn routine(name: *const u8, find: fn(&str) -> Option<u64>) -> u64 {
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
        if super::trace::on() || crate::drivers::serial::is_verbose() {
            crate::serial_println!("NT driver: optional function {} absent", name);
        }
    }
    found.map_or(0, |f| super::calls::follow_found(name, super::border::through_found(name, f)))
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
extern "win64" fn not_found() -> u32 {
    0xc000_0034
}

/// Up to twelve arguments of a C function with a variable number of them.
macro_rules! variable {
    ($name:ident, ($($p:ident: $t:ty),*), $body:expr) => {
        #[allow(clippy::too_many_arguments)]
        unsafe extern "win64" fn $name(
            $($p: $t,)* a: u64, b: u64, c: u64, d: u64, e: u64, f: u64,
            g: u64, h: u64, i: u64, j: u64, k: u64, l: u64,
        ) -> i32 {
            let args = [a, b, c, d, e, f, g, h, i, j, k, l, 0, 0, 0, 0];
            #[allow(clippy::redundant_closure_call)]
            ($body)(args.as_ptr())
        }
    };
}
variable!(sprintf_s, (out: *mut u8, size: usize, format: *const u8), |args| {
    vsnprintf_s(out, size, usize::MAX, format, args)
});
variable!(snprintf, (out: *mut u8, size: usize, format: *const u8), |args| {
    vsnprintf(out, size, format, args)
});
variable!(snprintf_s, (out: *mut u8, size: usize, count: usize, format: *const u8), |args| {
    vsnprintf_s(out, size, count, format, args)
});
variable!(print_ex, (_component: u32, _level: u32, format: *const u8), |args: *const u64| {
    print(format, *args, *args.add(1), *args.add(2), *args.add(3), *args.add(4))
});
variable!(sprintf, (out: *mut u8, format: *const u8), |args| {
    vsnprintf(out, 4096, format, args)
});
variable!(swprintf, (out: *mut u16, format: *const u16), |args| {
    vsnwprintf(out, 4096, format, args)
});
variable!(snwprintf, (out: *mut u16, size: usize, format: *const u16), |args| {
    vsnwprintf(out, size, format, args)
});
variable!(snwprintf_s, (out: *mut u16, size: usize, count: usize, format: *const u16), |args| {
    let n = vsnwprintf(out, size, format, args);
    if n < 0 || n as usize > count || n as usize >= size {
        if size > 0 {
            *out.add(count.min(size - 1)) = 0;
        }
        return -1;
    }
    n
});
variable!(swprintf_s, (out: *mut u16, size: usize, format: *const u16), |args| {
    let n = vsnwprintf(out, size, format, args);
    if n < 0 || n as usize >= size {
        if size > 0 {
            *out = 0;
        }
        return -1;
    }
    *out.add(n as usize) = 0;
    n
});
unsafe extern "win64" fn vsprintf_s(out: *mut u8, size: usize, format: *const u8, args: *const u64) -> i32 {
    vsnprintf_s(out, size, usize::MAX, format, args)
}
unsafe extern "win64" fn vsnwprintf(out: *mut u16, size: usize, format: *const u16, args: *const u64) -> i32 {
    // The directives are ASCII in both forms.
    let mut ascii = Vec::new();
    while *format.add(ascii.len()) != 0 && ascii.len() < 4096 {
        ascii.push(*format.add(ascii.len()) as u8);
    }
    ascii.push(0);
    let mut n = 0;
    expand(ascii.as_ptr(), args, true, |c| {
        if n < size {
            *out.add(n) = c.into();
        }
        n += 1;
    });
    if n < size {
        *out.add(n) = 0;
    }
    if n <= size { n as i32 } else { -1 }
}

// ---- C library -------------------------------------------------------------------
const RANGE: i32 = 34;
unsafe extern "win64" fn strlen(p: *const u8) -> usize {
    strnlen(p, usize::MAX)
}
unsafe extern "win64" fn strnlen(p: *const u8, limit: usize) -> usize {
    let mut n = 0;
    while n < limit && *p.add(n) != 0 {
        n += 1;
    }
    n
}
unsafe extern "win64" fn wcslen(p: *const u16) -> usize {
    let mut n = 0;
    while *p.add(n) != 0 {
        n += 1;
    }
    n
}
unsafe extern "win64" fn strncpy_s(out: *mut u8, size: usize, from: *const u8, count: usize) -> i32 {
    if out.is_null() || size == 0 {
        return 22;
    }
    let n = strnlen(from, count);
    if n >= size && count != usize::MAX {
        *out = 0;
        return RANGE;
    }
    let n = n.min(size - 1);
    core::ptr::copy(from, out, n);
    *out.add(n) = 0;
    0
}
unsafe extern "win64" fn strcpy_s(out: *mut u8, size: usize, from: *const u8) -> i32 {
    strncpy_s(out, size, from, strlen(from))
}
unsafe extern "win64" fn strcat_s(out: *mut u8, size: usize, from: *const u8) -> i32 {
    let n = strnlen(out, size);
    strcpy_s(out.add(n), size - n, from)
}
unsafe extern "win64" fn memcpy_s(out: *mut u8, size: usize, from: *const u8, n: usize) -> i32 {
    if n > size {
        return RANGE;
    }
    context::moving(out, from, n, || core::ptr::copy(from, out, n));
    0
}
super::seh::entry!(compare_memory => compare_for);
unsafe extern "win64" fn compare_for(a: *const u8, b: *const u8, n: usize, trap: *mut super::seh::Trap) -> usize {
    context::moving_for(trap, a, b, n, || (0..n).take_while(|i| *a.add(*i) == *b.add(*i)).count())
}
unsafe extern "win64" fn strncmp(a: *const u8, b: *const u8, n: usize) -> i32 {
    for i in 0..n {
        let (x, y) = (*a.add(i), *b.add(i));
        if x != y || x == 0 {
            return i32::from(x) - i32::from(y);
        }
    }
    0
}
unsafe extern "win64" fn strcmp(a: *const u8, b: *const u8) -> i32 {
    strncmp(a, b, usize::MAX)
}

// ---- memory -----------------------------------------------------------------------
extern "win64" fn pool(_kind: u32, bytes: usize, _tag: u32) -> *mut u8 {
    super::memory::allocate(bytes)
}
extern "win64" fn pool2(_flags: u64, bytes: usize, _tag: u32) -> *mut u8 {
    super::memory::allocate(bytes)
}
unsafe extern "win64" fn pool_free(p: *mut u8, _tag: u32) {
    super::memory::free(p);
}

// ---- strings with a length ----------------------------------------------------------
/// Length, room and place of a text. A wrong address stops the driver, not the system.
unsafe fn counted(p: *const u8) -> (u16, u16, *mut u8) {
    context::moving(p, p, 16, || {
        (p.cast::<u16>().read(), p.add(2).cast::<u16>().read(), p.add(8).cast::<*mut u8>().read())
    })
}
/// Puts `n` bytes of text behind the first `used` ones.
unsafe fn place_text(out: *mut u8, used: u16, from: *const u8, n: u16) -> u32 {
    let (_, room, target) = counted(out);
    if u32::from(used) + u32::from(n) > room.into() {
        return 0xc000_0023;
    }
    let target = target.add(used.into());
    context::moving(from, target, n.into(), || core::ptr::copy(from, target, n.into()));
    *out.cast::<u16>() = used + n;
    if u32::from(used) + u32::from(n) + 2 <= room.into() {
        let end = target.add(n.into());
        context::moving(end, end, 2, || end.cast::<u16>().write_unaligned(0));
    }
    0
}
unsafe extern "win64" fn append_unicode(out: *mut u8, from: *const u8) -> u32 {
    let (n, _, text) = counted(from);
    place_text(out, counted(out).0, text, n)
}
unsafe extern "win64" fn copy_unicode(out: *mut u8, from: *const u8) {
    let room = counted(out).1;
    *out.cast::<u16>() = 0;
    if !from.is_null() {
        let (n, _, text) = counted(from);
        place_text(out, 0, text, n.min(room));
    }
}

// ---- system ---------------------------------------------------------------------------
unsafe extern "win64" fn os_version(out: *mut u32) -> u32 {
    for (i, v) in [10, 0, super::memory::BUILD, 2].into_iter().enumerate() {
        out.add(i + 1).write(v);
    }
    0
}
unsafe extern "win64" fn performance_counter(frequency: *mut u64) -> u64 {
    if !frequency.is_null() {
        frequency.write(10_000_000);
    }
    pit::elapsed_100ns()
}
unsafe extern "win64" fn power_callback(_: u64, _: u64, _: u64, _: u64, out: *mut u64) -> u32 {
    if !out.is_null() {
        out.write(1);
    }
    0
}
unsafe extern "win64" fn lock_queued(_lock: u64, handle: *mut u8) {
    handle.add(16).write(context::raise(2));
}
unsafe extern "win64" fn unlock_queued(handle: *const u8) {
    context::lower(handle.add(16).read());
}
extern "win64" fn flush_dpcs() {
    if context::irql() == 0 {
        context::wait(Some(1000), context::idle);
    }
}
unsafe extern "win64" fn affinity(_interrupt: u64, out: *mut u64) -> u32 {
    out.write(1);
    out.add(1).write(0);
    0
}
extern "win64" fn unsupported() -> u32 {
    0xc000_00bb
}

/// Trace recorder of the Windows driver kit. Nothing reads the messages.
pub(super) fn recorder(name: &str) -> Option<u64> {
    let known = name.starts_with("WppAutoLog") || name.starts_with("imp_WppRecorder");
    known.then_some(nothing as *const () as usize as u64)
}

pub(super) fn find(name: &str) -> Option<u64> {
    if let Some(f) = super::trace::find(name) {
        return Some(f);
    }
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
        "MmMapLockedPagesSpecifyCache" => super::system::mdl::mapped_address as *const () as usize,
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
        "KeFlushQueuedDpcs" => flush_dpcs as *const () as usize,
        "KeAcquireInStackQueuedSpinLock" => lock_queued as *const () as usize,
        "KeReleaseInStackQueuedSpinLock" => unlock_queued as *const () as usize,
        "KeAcquireInStackQueuedSpinLockAtDpcLevel"
        | "KeReleaseInStackQueuedSpinLockFromDpcLevel"
        | "KeQueryHighestNodeNumber"
        | "EtwRegister"
        | "EtwUnregister"
        | "EtwWrite"
        | "EtwWriteTransfer"
        | "EtwSetInformation"
        | "PoUnregisterPowerSettingCallback"
        // No log entry: callers skip the message.
        | "IoAllocateErrorLogEntry"
        | "IoWriteErrorLogEntry"
        => nothing as *const () as usize,
        "PoRegisterPowerSettingCallback" => power_callback as *const () as usize,
        "IoGetAffinityInterrupt" => affinity as *const () as usize,
        "KeConvertAuxiliaryCounterToPerformanceCounter" | "ZwPowerInformation" => {
            unsupported as *const () as usize
        }
        "KeQueryPerformanceCounter" => performance_counter as *const () as usize,
        "ExAllocatePoolWithTag" | "ExAllocatePoolWithQuotaTag" => pool as *const () as usize,
        "ExAllocatePool2" => pool2 as *const () as usize,
        "ExFreePoolWithTag" | "ExFreePool" => pool_free as *const () as usize,
        "RtlAppendUnicodeStringToString" => append_unicode as *const () as usize,
        "RtlCopyUnicodeString" => copy_unicode as *const () as usize,
        "RtlGetVersion" => os_version as *const () as usize,
        "RtlCompareMemory" => compare_memory as *const () as usize,
        "vDbgPrintEx" => print_list as *const () as usize,
        "RtlAssert" => failed_check as *const () as usize,
        "DbgPrintEx" => print_ex as *const () as usize,
        "_vsnwprintf" => vsnwprintf as *const () as usize,
        "sprintf" => sprintf as *const () as usize,
        "swprintf" => swprintf as *const () as usize,
        "swprintf_s" => swprintf_s as *const () as usize,
        "_snwprintf" => snwprintf as *const () as usize,
        "_snwprintf_s" => snwprintf_s as *const () as usize,
        "sprintf_s" => sprintf_s as *const () as usize,
        "vsprintf_s" => vsprintf_s as *const () as usize,
        "_snprintf" => snprintf as *const () as usize,
        "_snprintf_s" => snprintf_s as *const () as usize,
        "strcpy_s" => strcpy_s as *const () as usize,
        "strncpy_s" => strncpy_s as *const () as usize,
        "strcat_s" => strcat_s as *const () as usize,
        "strlen" => strlen as *const () as usize,
        "strnlen" => strnlen as *const () as usize,
        "wcslen" => wcslen as *const () as usize,
        "strcmp" => strcmp as *const () as usize,
        "strncmp" => strncmp as *const () as usize,
        "memcpy_s" => memcpy_s as *const () as usize,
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
        "PsTerminateSystemThread" => end_thread as *const () as usize,
        _ => return super::objects::find(name),
    };
    Some(f as u64)
}
