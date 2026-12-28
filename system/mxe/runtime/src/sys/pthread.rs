//! Threads.
//!
//! Programs embed the synchronization objects of macOS. Each starts with an
//! eight-byte signature followed by private space. The musl object lives in
//! that space, where all zeros is a valid initial state, so statically
//! initialized objects need no preparation.
use super::errno;
#[cfg(target_arch = "x86_64")]
use std::arch::asm;
use std::cell::RefCell;
use std::ffi::{c_char, c_int, c_void, CStr};
use std::sync::atomic::{AtomicI32, AtomicU32, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::Mutex;

/// `quick-arm64.c` has these numbers as well.
const SLOTS: usize = 768;
const FIRST_KEY: usize = 256;
/// Numbers that belong to frameworks of the system and to Swift, from here to `FIRST_KEY`.
const FIRST_FIXED: usize = 10;
/// Behind the values of programs: one slot for each image with thread-local variables.
pub const FIRST_IMAGE: usize = SLOTS;
pub const IMAGES: usize = 256;

/// GS (x86) or host TLS (ARM64) points here. Slot 0 holds the address of the block itself, which is
/// also the `pthread_t` of the program.
#[repr(C, align(64))]
pub struct Thread {
    slots: [usize; SLOTS + IMAGES],
    native: libc::pthread_t,
    start: Option<unsafe extern "C" fn(*mut c_void) -> *mut c_void>,
    argument: *mut c_void,
    id: u64,
    stack: (usize, usize),
    name: [u8; 64],
    /// The number that Mach calls know the thread by; 0 until it runs.
    port: AtomicU32,
    held: AtomicU32,
}

static NEXT_ID: AtomicU64 = AtomicU64::new(0x1000);

fn new_thread() -> *mut Thread {
    unsafe {
        let layout = std::alloc::Layout::new::<Thread>();
        let t = std::alloc::alloc_zeroed(layout) as *mut Thread;
        if t.is_null() {
            crate::fail(format_args!("out of memory"));
        }
        (*t).slots[0] = t as usize;
        (*t).id = NEXT_ID.fetch_add(1, Relaxed);
        t
    }
}

// TPIDR_EL0 belongs to libc. Only the kernel can write TPIDRRO_EL0, where the
// code of programs looks for the thread block. The host keeps it here as well.
#[cfg(target_arch = "aarch64")]
thread_local! {
    static DARWIN_THREAD: std::cell::Cell<*mut Thread> = const { std::cell::Cell::new(std::ptr::null_mut()) };
}

unsafe fn enter(t: *mut Thread) {
    #[cfg(target_arch = "aarch64")]
    {
        // "MXTP", a call of anyOS for macOS programs. Linux, where the tests
        // of the host run, does not have it.
        const SET_THREAD_POINTER: libc::c_long = 0x4d58_5450;
        DARWIN_THREAD.set(t);
        if libc::syscall(SET_THREAD_POINTER, t) != 0 && *libc::__errno_location() != libc::ENOSYS {
            crate::fail(format_args!("the kernel refused the thread pointer"));
        }
    }
    #[cfg(target_arch = "x86_64")]
    {
        const ARCH_SET_GS: c_int = 0x1001;
        if libc::syscall(libc::SYS_arch_prctl, ARCH_SET_GS, t) != 0 {
            crate::fail(format_args!("this kernel does not provide a second thread pointer"));
        }
    }
    (*t).native = libc::pthread_self();
    (*t).port.store(libc::gettid() as u32, Release);
    wake(&(*t).port);
}

unsafe fn wait(word: &AtomicU32, while_it_is: u32) {
    while word.load(Acquire) == while_it_is {
        libc::syscall(libc::SYS_futex, word.as_ptr(), libc::FUTEX_WAIT | libc::FUTEX_PRIVATE_FLAG, while_it_is, 0usize);
    }
}
unsafe fn wake(word: &AtomicU32) {
    libc::syscall(libc::SYS_futex, word.as_ptr(), libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG, c_int::MAX);
}

unsafe fn find_stack(t: *mut Thread) {
    let mut attr = std::mem::zeroed();
    let (mut base, mut size) = (std::ptr::null_mut(), 0);
    if libc::pthread_getattr_np((*t).native, &mut attr) == 0 {
        libc::pthread_attr_getstack(&attr, &mut base, &mut size);
        libc::pthread_attr_destroy(&mut attr);
    }
    (*t).stack = (base as usize, size);
}

const MAIN_STACK: usize = 8 << 20;
static MAIN_BASE: AtomicUsize = AtomicUsize::new(0);

/// The program gets a main stack of fixed size, as on macOS. Runtimes put
/// their own guard page at its end, which a growing stack does not allow.
pub unsafe fn map_main_stack() -> usize {
    const GUARD: usize = 64 << 10;
    let base = crate::sys::areas::mmap(
        std::ptr::null_mut(),
        GUARD + MAIN_STACK,
        libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE,
        -1,
        0,
    );
    if base == libc::MAP_FAILED || crate::sys::areas::mprotect(base, GUARD, libc::PROT_NONE) != 0 {
        crate::fail(format_args!("no memory for the main stack"));
    }
    MAIN_BASE.store(base as usize + GUARD, Release);
    base as usize + GUARD + MAIN_STACK
}

/// For translated programs, whose stack is not that of the host.
pub fn stack_size() -> usize {
    unsafe { (*current()).stack.1 }
}
pub fn set_stack(base: usize, size: usize) {
    unsafe { (*current()).stack = (base, size) }
}
pub fn block() -> usize {
    current() as usize
}

pub fn init_main() {
    unsafe {
        let t = new_thread();
        enter(t);
        (*t).stack = (MAIN_BASE.load(Acquire), MAIN_STACK);
        MAIN.store(t as u64, Release);
    }
}
static MAIN: AtomicU64 = AtomicU64::new(0);

#[cfg(target_arch = "aarch64")]
#[inline]
fn current() -> *mut Thread {
    let t = DARWIN_THREAD.get();
    if t.is_null() {
        crate::fail(format_args!("no Darwin thread block on this thread"));
    }
    t
}

#[cfg(target_arch = "x86_64")]
#[inline]
fn current() -> *mut Thread {
    let t: *mut Thread;
    unsafe { asm!("mov {}, gs:[0]", out(reg) t, options(nostack, readonly, preserves_flags)) };
    t
}
pub fn slot(n: usize) -> usize {
    unsafe { (*current()).slots[n] }
}
pub fn set_slot(n: usize, value: usize) {
    unsafe { (*current()).slots[n] = value }
}

type Destructor = unsafe extern "C" fn(*mut c_void);
static KEYS: Mutex<Vec<Option<Option<Destructor>>>> = Mutex::new(Vec::new());
static FIXED: Mutex<[Option<Destructor>; FIRST_KEY - FIRST_FIXED]> = Mutex::new([None; FIRST_KEY - FIRST_FIXED]);

thread_local!(static AT_EXIT: RefCell<Vec<(Destructor, usize)>> = const { RefCell::new(Vec::new()) });

/// Destructor of a C++ or Rust thread-local variable.
pub unsafe extern "C" fn tlv_atexit(f: Destructor, object: *mut c_void) {
    AT_EXIT.with(|l| l.borrow_mut().push((f, object as usize)));
}

pub unsafe extern "C" fn finish_thread() {
    while let Some((f, object)) = AT_EXIT.with(|l| l.borrow_mut().pop()) {
        f(object as *mut c_void);
    }
    for _ in 0..4 {
        let mut again = false;
        for n in FIRST_FIXED..SLOTS {
            let value = slot(n);
            if value == 0 {
                continue;
            }
            let destructor = match n.checked_sub(FIRST_KEY) {
                Some(own) => KEYS.lock().unwrap().get(own).copied().flatten().flatten(),
                None => FIXED.lock().unwrap()[n - FIRST_FIXED],
            };
            if let Some(f) = destructor {
                set_slot(n, 0);
                f(value as *mut c_void);
                again = true;
            }
        }
        if !again {
            break;
        }
    }
    super::tlv::release();
}

extern "C" fn run(t: *mut c_void) -> *mut c_void {
    unsafe {
        let t = t as *mut Thread;
        enter(t);
        find_stack(t);
        wait(&(*t).held, 1);
        let result = (*t).start.unwrap()((*t).argument);
        finish_thread();
        crate::arm64::leave();
        result
    }
}

pub unsafe extern "C" fn pthread_exit(value: *mut c_void) -> ! {
    finish_thread();
    crate::arm64::leave();
    libc::pthread_exit(value)
}

/// Native object behind the signature.
unsafe fn inner<T>(object: *mut u64) -> *mut T {
    object.add(1) as *mut T
}

type Start = unsafe extern "C" fn(*mut c_void) -> *mut c_void;

pub unsafe extern "C" fn pthread_create(out: *mut *mut Thread, attr: *const u64, start: Start, argument: *mut c_void) -> c_int {
    create(out, attr, start, argument, false)
}

/// Threads that wait for their `thread_resume`.
static HELD: Mutex<Vec<(u32, usize)>> = Mutex::new(Vec::new());
/// The locks that a fork holds, see `fork`.
pub fn try_hold(held: &mut Vec<super::fork::Held>) -> Option<()> {
    held.push(super::fork::try_hold(&HELD)?);
    held.push(super::fork::try_hold(&KEYS)?);
    held.push(super::fork::try_hold(&FIXED)?);
    Some(())
}

pub unsafe extern "C" fn pthread_create_suspended_np(out: *mut *mut Thread, attr: *const u64, start: Start, argument: *mut c_void) -> c_int {
    let r = create(out, attr, start, argument, true);
    if r == 0 {
        HELD.lock().unwrap().push((pthread_mach_thread_np(*out), *out as usize));
    }
    r
}
pub unsafe extern "C" fn thread_resume(port: u32) -> c_int {
    let mut held = HELD.lock().unwrap();
    let Some(i) = held.iter().position(|h| h.0 == port) else { return super::share::no_task() };
    let t = held.swap_remove(i).1 as *mut Thread;
    (*t).held.store(0, Release);
    wake(&(*t).held);
    0
}
pub unsafe extern "C" fn pthread_mach_thread_np(t: *mut Thread) -> u32 {
    if t.is_null() {
        return 0;
    }
    wait(&(*t).port, 0);
    (*t).port.load(Acquire)
}

unsafe fn create(out: *mut *mut Thread, attr: *const u64, start: Start, argument: *mut c_void, held: bool) -> c_int {
    let t = new_thread();
    (*t).held.store(held as u32, Relaxed);
    (*t).start = Some(start);
    (*t).argument = argument;
    let mut own = std::mem::zeroed::<libc::pthread_attr_t>();
    let attr = if attr.is_null() {
        libc::pthread_attr_init(&mut own);
        libc::pthread_attr_setstacksize(&mut own, 512 << 10);
        &own as *const _
    } else {
        attr_storage::<Attr>(attr as *mut u64) as *const _
    };
    // The program may read its handle before this call returns.
    *out = t;
    let mut native = std::mem::zeroed();
    let r = libc::pthread_create(&mut native, attr, run, t as *mut c_void);
    if r == 0 {
        (*t).native = native;
    }
    // The block stays allocated: a handle may be used after the thread ended.
    errno::returned(r)
}

pub unsafe extern "C" fn pthread_join(t: *mut Thread, value: *mut *mut c_void) -> c_int {
    errno::returned(libc::pthread_join((*t).native, value))
}
pub unsafe extern "C" fn pthread_detach(t: *mut Thread) -> c_int {
    errno::returned(libc::pthread_detach((*t).native))
}
/// The number that this thread has for Mach calls.
pub fn port() -> u32 {
    unsafe { (*current()).port.load(Relaxed) }
}
pub extern "C" fn pthread_self() -> *mut Thread {
    current()
}
pub extern "C" fn pthread_equal(a: *mut Thread, b: *mut Thread) -> c_int {
    (a == b) as c_int
}
pub extern "C" fn main_thread() -> u64 {
    MAIN.load(Acquire)
}
pub extern "C" fn pthread_main_np() -> c_int {
    (current() as u64 == MAIN.load(Acquire)) as c_int
}
pub unsafe extern "C" fn pthread_kill(t: *mut Thread, signal: c_int) -> c_int {
    super::signal::to_linux(signal)
        .map_or(22, |s| errno::returned(libc::pthread_kill((*t).native, s)))
}
pub unsafe extern "C" fn pthread_threadid_np(t: *mut Thread, out: *mut u64) -> c_int {
    *out = (*if t.is_null() { current() } else { t }).id;
    0
}
pub unsafe extern "C" fn pthread_get_stackaddr_np(t: *mut Thread) -> usize {
    (*t).stack.0 + (*t).stack.1
}
pub unsafe extern "C" fn pthread_get_stacksize_np(t: *mut Thread) -> usize {
    (*t).stack.1
}
pub unsafe extern "C" fn pthread_setname_np(name: *const c_char) -> c_int {
    let bytes = CStr::from_ptr(name).to_bytes();
    let len = bytes.len().min(63);
    let t = current();
    (&mut (*t).name)[..len].copy_from_slice(&bytes[..len]);
    (&mut (*t).name)[len] = 0;
    // Linux accepts 15 characters.
    let mut short = [0u8; 16];
    short[..len.min(15)].copy_from_slice(&bytes[..len.min(15)]);
    libc::pthread_setname_np((*t).native, short.as_ptr() as *const c_char);
    0
}
pub unsafe extern "C" fn pthread_getname_np(t: *mut Thread, out: *mut c_char, len: usize) -> c_int {
    super::strlcpy(out, (*t).name.as_ptr() as *const c_char, len);
    0
}
/// Quality of service is a scheduling hint.
pub extern "C" fn success() -> c_int {
    0
}

pub unsafe extern "C" fn pthread_key_create(out: *mut usize, destructor: Option<Destructor>) -> c_int {
    let mut keys = KEYS.lock().unwrap();
    let free = keys.iter().position(|k| k.is_none()).unwrap_or(keys.len());
    if FIRST_KEY + free >= SLOTS {
        return 35;
    }
    if free == keys.len() {
        keys.push(None);
    }
    keys[free] = Some(destructor);
    *out = FIRST_KEY + free;
    0
}
/// Takes one of the fixed numbers.
pub unsafe extern "C" fn pthread_key_init_np(key: c_int, destructor: Option<Destructor>) -> c_int {
    let Some(f) = (key as usize).checked_sub(FIRST_FIXED).filter(|n| *n < FIRST_KEY - FIRST_FIXED) else { return 22 };
    FIXED.lock().unwrap()[f] = destructor;
    0
}
pub unsafe extern "C" fn pthread_key_delete(key: usize) -> c_int {
    match KEYS.lock().unwrap().get_mut(key.wrapping_sub(FIRST_KEY)) {
        Some(k) if k.is_some() => {
            *k = None;
            0
        }
        _ => 22,
    }
}
pub extern "C" fn pthread_getspecific(key: usize) -> usize {
    if key < SLOTS { slot(key) } else { 0 }
}
pub extern "C" fn pthread_setspecific(key: usize, value: usize) -> c_int {
    if !(FIRST_FIXED..SLOTS).contains(&key) {
        return 22;
    }
    set_slot(key, value);
    0
}

// Attributes.
// AArch64 glibc uses all 64 bytes of Darwin's opaque pthread_attr_t.
// Leaving room for the signature would overwrite the caller's stack.
unsafe fn attr_storage<T>(object: *mut u64) -> *mut T {
    if cfg!(all(target_arch = "aarch64", target_env = "gnu")) {
        const { assert!(std::mem::size_of::<Attr>() <= 64); }
        object.cast()
    } else {
        inner(object)
    }
}
macro_rules! wrap {
    ($storage:ident; $($name:ident($t:ty $(, $a:ident: $at:ty)*);)*) => { $(
        pub unsafe extern "C" fn $name(object: *mut u64 $(, $a: $at)*) -> c_int {
            errno::returned(libc::$name($storage::<$t>(object) $(, $a)*))
        }
    )* };
}
type Attr = libc::pthread_attr_t;
type Rw = libc::pthread_rwlock_t;
wrap! { attr_storage;
    pthread_attr_destroy(Attr);
    pthread_attr_getstacksize(Attr, size: *mut usize);
    pthread_attr_getguardsize(Attr, size: *mut usize);
    pthread_attr_setguardsize(Attr, size: usize);
}
wrap! { inner;
    pthread_rwlock_rdlock(Rw);
    pthread_rwlock_wrlock(Rw);
    pthread_rwlock_tryrdlock(Rw);
    pthread_rwlock_trywrlock(Rw);
    pthread_rwlock_unlock(Rw);
    pthread_rwlock_destroy(Rw);
}
pub unsafe extern "C" fn pthread_attr_setstacksize(object: *mut u64, size: usize) -> c_int {
    // The MXE limits.h minimum is 8 KiB. AArch64 glibc requires 128 KiB,
    // even for small Darwin threads such as Node's 32 KiB watchdog.
    #[cfg(all(target_arch = "aarch64", target_env = "gnu"))]
    let size = if size >= 8192 { size.max(libc::PTHREAD_STACK_MIN) } else { size };
    errno::returned(libc::pthread_attr_setstacksize(attr_storage(object), size))
}
pub unsafe extern "C" fn pthread_attr_init(object: *mut u64) -> c_int {
    *object = 0x5448_4441;
    libc::pthread_attr_init(attr_storage(object));
    libc::pthread_attr_setstacksize(attr_storage(object), 512 << 10)
}
pub unsafe extern "C" fn pthread_attr_setdetachstate(object: *mut u64, state: c_int) -> c_int {
    match state {
        1 | 2 => libc::pthread_attr_setdetachstate(attr_storage(object), state - 1),
        _ => 22,
    }
}
extern "C" {
    #[link_name = "pthread_attr_getdetachstate"]
    fn own_getdetachstate(object: *const libc::pthread_attr_t, state: *mut c_int) -> c_int;
}
pub unsafe extern "C" fn pthread_attr_getdetachstate(object: *mut u64, state: *mut c_int) -> c_int {
    let r = own_getdetachstate(attr_storage(object), state);
    *state += 1;
    r
}
pub unsafe extern "C" fn pthread_rwlock_init(object: *mut u64, _attr: *const u64) -> c_int {
    *object = 0x2DA8_B3B4;
    libc::pthread_rwlock_init(inner(object), std::ptr::null())
}

// Mutexes.
const ERRORCHECK: u64 = 0x32AA_ABA1;
const RECURSIVE: u64 = 0x32AA_ABA2;
const MUTEX: u64 = 0x32AA_ABA7;

pub unsafe extern "C" fn pthread_mutexattr_init(attr: *mut u64) -> c_int {
    *attr = 0x4D54_5841;
    *attr.add(1) = 0;
    0
}
pub unsafe extern "C" fn pthread_mutexattr_destroy(_attr: *mut u64) -> c_int {
    0
}
pub unsafe extern "C" fn pthread_mutexattr_settype(attr: *mut u64, kind: c_int) -> c_int {
    if !(0..=2).contains(&kind) {
        return 22;
    }
    *attr.add(1) = *attr.add(1) & !0xff | kind as u64;
    0
}
pub unsafe extern "C" fn pthread_mutexattr_gettype(attr: *const u64, kind: *mut c_int) -> c_int {
    *kind = (*attr.add(1) & 0xff) as c_int;
    0
}
/// Priority inheritance is a wish: the locks work without it.
pub unsafe extern "C" fn pthread_mutexattr_setprotocol(_attr: *mut u64, protocol: c_int) -> c_int {
    if (0..=2).contains(&protocol) { 0 } else { 22 }
}
pub unsafe extern "C" fn pthread_mutexattr_setpshared(attr: *mut u64, shared: c_int) -> c_int {
    *attr.add(1) = *attr.add(1) & 0xff | if shared == 1 { 0x100 } else { 0 };
    0
}

const MUSL_RECURSIVE: i32 = libc::PTHREAD_MUTEX_RECURSIVE;
const MUSL_ERRORCHECK: i32 = libc::PTHREAD_MUTEX_ERRORCHECK;

pub unsafe extern "C" fn pthread_mutex_init(object: *mut u64, attr: *const u64) -> c_int {
    let value = if attr.is_null() { 0 } else { *attr.add(1) };
    let mut native = std::mem::zeroed();
    libc::pthread_mutexattr_init(&mut native);
    let kind = match value & 0xff {
        1 => MUSL_ERRORCHECK,
        2 => MUSL_RECURSIVE,
        _ => libc::PTHREAD_MUTEX_NORMAL,
    };
    libc::pthread_mutexattr_settype(&mut native, kind);
    libc::pthread_mutexattr_setpshared(&mut native, (value & 0x100 != 0) as c_int);
    *object = MUTEX;
    libc::pthread_mutex_init(inner(object), &native)
}

/// A static initializer only carries the kind in its signature. musl keeps
/// it in the first word. AArch64 glibc keeps __kind at byte 16 and
/// uses the first word for the lock itself, so skip the musl fast path.
#[inline]
unsafe fn mutex(object: *mut u64) -> *mut libc::pthread_mutex_t {
    let kind = match *object {
        RECURSIVE => MUSL_RECURSIVE,
        ERRORCHECK => MUSL_ERRORCHECK,
        _ => return inner(object),
    };
    #[cfg(all(target_arch = "aarch64", target_env = "gnu"))]
    let offset = 4;
    #[cfg(not(all(target_arch = "aarch64", target_env = "gnu")))]
    let offset = 0;
    (*inner::<AtomicI32>(object).add(offset)).store(kind, Relaxed);
    inner(object)
}
/// Takes a free lock of the normal kind. The first words of musl: kind, state.
#[cfg(not(all(target_arch = "aarch64", target_env = "gnu")))]
#[inline]
unsafe fn take(object: *mut u64) -> bool {
    let words = inner::<AtomicI32>(object);
    *object == MUTEX && (*words).load(Relaxed) == libc::PTHREAD_MUTEX_NORMAL
        && (*words.add(1)).compare_exchange(0, libc::EBUSY, Acquire, Relaxed).is_ok()
}
/// For `quick-arm64.c`, which gives a lock back that somebody waits for.
pub unsafe extern "C" fn mxe_mutex_wake(object: *mut u64) {
    libc::syscall(libc::SYS_futex, inner::<AtomicI32>(object).add(1), libc::FUTEX_WAKE | libc::FUTEX_PRIVATE_FLAG, 1);
}
pub unsafe extern "C" fn pthread_mutex_lock(object: *mut u64) -> c_int {
    #[cfg(not(all(target_arch = "aarch64", target_env = "gnu")))]
    if take(object) {
        return 0;
    }
    errno::returned(libc::pthread_mutex_lock(mutex(object)))
}
pub unsafe extern "C" fn pthread_mutex_trylock(object: *mut u64) -> c_int {
    errno::returned(libc::pthread_mutex_trylock(mutex(object)))
}
pub unsafe extern "C" fn pthread_mutex_unlock(object: *mut u64) -> c_int {
    errno::returned(libc::pthread_mutex_unlock(mutex(object)))
}
pub unsafe extern "C" fn pthread_mutex_destroy(object: *mut u64) -> c_int {
    errno::returned(libc::pthread_mutex_destroy(mutex(object)))
}

// Condition variables have 40 private bytes, musl needs 48. Its first word
// only says whether the object is shared between processes. The signature
// takes that place, which selects the mode without a list of waiters.
const COND: u64 = 0x3CB0_B1BB;
unsafe fn cond(object: *mut u64) -> *mut libc::pthread_cond_t {
    #[cfg(all(target_arch = "aarch64", target_env = "gnu"))]
    {
        // glibc uses the entire first word as a waiter sequence.
        let _ = (*object.cast::<AtomicU64>()).compare_exchange(COND, 0, Relaxed, Relaxed);
    }
    #[cfg(not(all(target_arch = "aarch64", target_env = "gnu")))]
    if *object == 0 {
        *object = COND;
    }
    object as *mut libc::pthread_cond_t
}
pub unsafe extern "C" fn pthread_cond_init(object: *mut u64, _attr: *const u64) -> c_int {
    std::ptr::write_bytes(object, 0, 6);
    *object = COND;
    0
}
pub unsafe extern "C" fn pthread_cond_destroy(object: *mut u64) -> c_int {
    errno::returned(libc::pthread_cond_destroy(cond(object)))
}
pub unsafe extern "C" fn pthread_cond_signal(object: *mut u64) -> c_int {
    errno::returned(libc::pthread_cond_signal(cond(object)))
}
pub unsafe extern "C" fn pthread_cond_broadcast(object: *mut u64) -> c_int {
    errno::returned(libc::pthread_cond_broadcast(cond(object)))
}
pub unsafe extern "C" fn pthread_cond_wait(object: *mut u64, m: *mut u64) -> c_int {
    errno::returned(libc::pthread_cond_wait(cond(object), mutex(m)))
}
pub unsafe extern "C" fn pthread_cond_timedwait(object: *mut u64, m: *mut u64, until: *const libc::timespec) -> c_int {
    errno::returned(libc::pthread_cond_timedwait(cond(object), mutex(m), until))
}
pub unsafe extern "C" fn pthread_cond_timedwait_relative_np(object: *mut u64, m: *mut u64, wait: *const libc::timespec) -> c_int {
    let mut until = std::mem::zeroed::<libc::timespec>();
    libc::clock_gettime(libc::CLOCK_REALTIME, &mut until);
    until.tv_sec = until.tv_sec.saturating_add((*wait).tv_sec);
    until.tv_nsec += (*wait).tv_nsec;
    if until.tv_nsec >= 1_000_000_000 {
        until.tv_nsec -= 1_000_000_000;
        until.tv_sec = until.tv_sec.saturating_add(1);
    }
    pthread_cond_timedwait(object, m, &until)
}

pub unsafe extern "C" fn pthread_once(object: *mut u64, f: extern "C" fn()) -> c_int {
    extern "C" {
        fn pthread_once(control: *mut c_int, f: extern "C" fn()) -> c_int;
    }
    pthread_once(inner(object), f)
}
