//! Runs programs for Apple processors. Their code, with the frameworks of
//! MXE for the same processor, is translated by liba64. The C level is this
//! host, which stays native. Both sides share one address space, so a
//! pointer means the same everywhere, and code of the program is never
//! executable for the processor.
//!
//! A jump to a function of the host ends the translated code. Integers and
//! pointers go in order through registers in both calling conventions, and so
//! do floating point values, so one conversion fits nearly every function.
//! `special` lists the others.
mod faults;
pub mod tags;

use crate::symbols;
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::sync::atomic::{compiler_fence, AtomicBool, AtomicUsize, Ordering::*};
use std::sync::{Mutex, MutexGuard, OnceLock, RwLock};

static ACTIVE: AtomicBool = AtomicBool::new(false);
/// Whether the program of this process is one for Apple processors.
#[inline]
pub fn active() -> bool {
    ACTIVE.load(Relaxed)
}
/// False if this host was built without the translator.
pub const AVAILABLE: bool = cfg!(mxe_arm64);
pub fn activate() {
    ACTIVE.store(true, Relaxed);
    crate::sys::pages::tell();
    crate::sys::signal::catch_steps();
    // The translator has a handler as well, which takes the lock of the cache.
    // The one registered last runs first: other threads must have stopped by
    // then, they may need that lock to come to an end.
    cache();
    // Before any handler of the program, so that this comes last and first.
    unsafe { libc::pthread_atfork(Some(before_fork), Some(after_fork), Some(after_fork_in_child)) };
}

/// Functions that need registers of the program, written in its machine code.
pub const JUMP: &str = "/usr/lib/system/libmxe_jump.dylib";
pub const JUMP_NAMES: [&str; 9] = ["_setjmp", "__setjmp", "_sigsetjmp", "_longjmp", "__longjmp", "_siglongjmp",
    "____chkstk_darwin", "___chkstk_darwin", "__tlv_bootstrap"];

#[repr(C)]
struct Cpu([u8; 0]);
#[repr(C)]
struct Config {
    size: usize,
    user: *mut c_void,
    svc: extern "C" fn(*mut c_void, *mut Cpu, u32),
    fetch: extern "C" fn(*mut c_void, u64, *mut u32) -> c_int,
    code_changed: extern "C" fn(*mut c_void, *mut Cpu, u64, usize),
    cache_size: usize,
    cache: *mut c_void,
    stable: extern "C" fn(*mut c_void, u64) -> c_int,
    verify: c_int,
    exact_faults: c_int,
    call: unsafe extern "C" fn(*mut c_void, *mut Cpu, u64) -> c_int,
}
#[cfg(mxe_arm64)]
extern "C" {
    fn a64_cache_create() -> *mut c_void;
    fn a64_cache_open_sealed(cache: *mut c_void, fd: c_int, owner: u64, key: *const u8) -> c_int;
    fn a64_cache_save(cache: *mut c_void, fd: c_int) -> i64;
    fn a64_cache_only_read(cache: *mut c_void);
    fn a64_cache_counts(cache: *mut c_void, reused: *mut u64, added: *mut u64);
    fn a64_create(config: *const Config) -> *mut Cpu;
    fn a64_destroy(cpu: *mut Cpu);
    fn a64_run(cpu: *mut Cpu) -> c_int;
    fn a64_stop(cpu: *mut Cpu);
    fn a64_fault(cpu: *mut Cpu, ip: *mut u64) -> c_int;
    fn a64_get(cpu: *mut Cpu, register: c_int) -> u64;
    fn a64_set(cpu: *mut Cpu, register: c_int, value: u64);
    fn a64_registers(cpu: *mut Cpu) -> *mut u64;
    fn a64_vectors(cpu: *mut Cpu) -> *mut [u64; 2];
    fn a64_discard(cpu: *mut Cpu, address: u64, length: usize);
}
#[cfg(not(mxe_arm64))]
mod none {
    use super::*;
    pub unsafe fn a64_cache_create() -> *mut c_void { std::ptr::null_mut() }
    pub unsafe fn a64_cache_open_sealed(_: *mut c_void, _: c_int, _: u64, _: *const u8) -> c_int { 0 }
    pub unsafe fn a64_cache_save(_: *mut c_void, _: c_int) -> i64 { -1 }
    pub unsafe fn a64_cache_only_read(_: *mut c_void) {}
    pub unsafe fn a64_cache_counts(_: *mut c_void, _: *mut u64, _: *mut u64) {}
    pub unsafe fn a64_create(_: *const Config) -> *mut Cpu { std::ptr::null_mut() }
    pub unsafe fn a64_destroy(_: *mut Cpu) {}
    pub unsafe fn a64_run(_: *mut Cpu) -> c_int { 2 }
    pub unsafe fn a64_stop(_: *mut Cpu) {}
    pub unsafe fn a64_fault(_: *mut Cpu, _: *mut u64) -> c_int { 0 }
    pub unsafe fn a64_get(_: *mut Cpu, _: c_int) -> u64 { 0 }
    pub unsafe fn a64_set(_: *mut Cpu, _: c_int, _: u64) {}
    pub unsafe fn a64_registers(_: *mut Cpu) -> *mut u64 { std::ptr::null_mut() }
    pub unsafe fn a64_vectors(_: *mut Cpu) -> *mut [u64; 2] { std::ptr::null_mut() }
    pub unsafe fn a64_discard(_: *mut Cpu, _: u64, _: usize) {}
}
#[cfg(not(mxe_arm64))]
use none::*;

const LINK: usize = 30;
const SP: usize = 31;
const PC: usize = 32;
const TPIDRRO: c_int = 37;
const STATE: [c_int; 3] = [33, 34, 35]; // NZCV, FPCR, FPSR
const STOPPED: c_int = 0;
const NO_CODE: c_int = 1;
const BREAKPOINT: c_int = 3;
const FAULT: c_int = 4;

/// The translated side of a thread.
struct Thread {
    cpu: *mut Cpu,
    x: *mut u64,
    v: *mut [u64; 2],
    stack: (usize, usize),
    /// Inside translated code. Only signal handlers of this thread look at it.
    /// Before a fork other threads do as well.
    running: AtomicBool,
    /// The registers of the program are in use: it runs, or values go between it
    /// and the host. Not so while it waits for a function of the host: there a
    /// handler of a signal can run at once. Otherwise it has to wait for a gap.
    busy: AtomicBool,
    known: [Cell<(usize, Option<&'static Special>)>; 256],
}
impl Thread {
    unsafe fn x(&self, n: usize) -> u64 { *self.x.add(n) }
    unsafe fn set(&self, n: usize, value: u64) { *self.x.add(n) = value }
    /// Only handlers on the same thread look at it, so the order in the code is enough.
    fn set_busy(&self, y: bool) -> bool {
        compiler_fence(SeqCst);
        let was = self.busy.load(Relaxed);
        self.busy.store(y, Relaxed);
        compiler_fence(SeqCst);
        was
    }
}

thread_local! {
    static CURRENT: Cell<*mut Thread> = const { Cell::new(std::ptr::null_mut()) };
}
/// The translator of a thread is being made or taken apart, which uses locks
/// that all of them share. A fork waits for that: nobody would open them in
/// the child.
static MAKING: RwLock<()> = RwLock::new(());
/// Addresses of all `Thread`s.
static THREADS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

extern "C" {
    static __executable_start: u8;
    static etext: u8;
}
fn is_host(address: usize) -> bool {
    let (low, high) = (&raw const __executable_start as usize, &raw const etext as usize);
    (low..high).contains(&address) || (ARENA.load(Relaxed)..ARENA.load(Relaxed) + ARENA_SIZE).contains(&address)
}

/// Tells where the host was, for a fault within it: what looks like a return
/// address on its stack, as distances for addr2line.
pub unsafe fn report_host(signal: c_int, address: usize, ip: usize, sp: usize) {
    if !is_host(ip) {
        return;
    }
    let start = &raw const __executable_start as usize;
    let words = std::slice::from_raw_parts(sp as *const usize, 1024);
    let places = std::iter::once(&ip).chain(words).filter(|w| (start..&raw const etext as usize).contains(*w));
    let places: String = places.take(90).map(|w| format!(" {:#x}", w - start)).collect();
    eprintln!("mxe: signal {signal} at {address:#x} within MXE:{places}");
    // What the program had called, and with what.
    let t = CURRENT.get();
    if !t.is_null() {
        let x: [u64; 4] = std::array::from_fn(|n| (*t).x(n));
        eprintln!("mxe: the program called with {x:#x?}");
        let link = crate::sys::signal::Link::new((*t).x(SP) as usize, (*t).x(29) as usize, (*t).x(LINK) as usize);
        crate::sys::extra::tell_calls_from("signal", &link.frame);
    }
}

extern "C" fn fetch(_: *mut c_void, address: u64, word: *mut u32) -> c_int {
    if address < 4096 || is_host(address as usize) {
        return 0;
    }
    unsafe { *word = (address as *const u32).read_unaligned() };
    1
}
extern "C" fn system_call(_: *mut c_void, _: *mut Cpu, _: u32) {
    crate::fail(format_args!("this program calls the kernel of macOS directly, which is not supported"))
}
extern "C" fn code_changed(_: *mut c_void, _: *mut Cpu, address: u64, length: usize) {
    discard(address as usize, length)
}
/// All threads run the same translations. What goes into the file is only the
/// code of images, which stays as it is, and not what a program writes at run time.
static CACHE: OnceLock<usize> = OnceLock::new();
fn cache() -> *mut c_void {
    *CACHE.get_or_init(|| unsafe { a64_cache_create() } as usize) as *mut c_void
}

/// The largest file of translated code. Beyond that it starts anew.
const MOST: u64 = 2 << 30;
/// Process and file, if this process may add to the file.
static KEEPER: OnceLock<(u32, std::fs::File)> = OnceLock::new();

/// Translated code goes to a file for the next start of the program. Other
/// programs of the user can write there, so it is sealed with a key that only
/// this program gets. Without the key it stays in memory.
pub fn keep(program: &str) {
    if let Some(folder) = folder() {
        remove_old(&folder);
    }
    if !(cfg!(feature = "keep-code") && open(program)) {
        unsafe { a64_cache_only_read(cache()) };
    }
}
fn folder() -> Option<std::path::PathBuf> {
    let home = std::env::var_os("HOME").filter(|h| !h.is_empty())?;
    Some(std::path::Path::new(&home).join("Library/Caches/org.anyos.mxe"))
}
/// Whether this process adds to the file.
fn open(program: &str) -> bool {
    use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{DirBuilderExt, MetadataExt, OpenOptionsExt};
    if std::env::var("MXE_KEEP").is_ok_and(|v| v == "0") {
        return false;
    }
    let Some(folder) = folder() else { return false };
    let mut key = crate::code_key::Key::default();
    if !crate::code_key::ask(&mut key) {
        return false;
    }
    let _ = std::fs::DirBuilder::new().recursive(true).mode(0o700).create(&folder);
    let owner = BuildHasherDefault::<DefaultHasher>::default().hash_one(program);
    let path = folder.join(format!("{owner:016x}.code"));
    let file = std::fs::OpenOptions::new().read(true).write(true).create(true).mode(0o600)
        .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path);
    let about = file.as_ref().ok().and_then(|f| f.metadata().ok()).filter(|a| a.is_file());
    let (Ok(file), Some(about)) = (file, about) else { return false };
    // The cache keeps a descriptor to load blocks later, also in a process that
    // has given up its rights. So it must not be one to write.
    let reader = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(&path);
    let same = |r: &std::fs::File| r.metadata().is_ok_and(|m| (m.dev(), m.ino()) == (about.dev(), about.ino()));
    let Some(reader) = reader.ok().filter(same) else { return false };
    // Only one process adds to the file or starts it anew.
    let alone = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } == 0;
    let full = alone && about.len() > MOST && file.set_len(0).is_err();
    unsafe { a64_cache_open_sealed(cache(), reader.as_raw_fd(), owner, key.0.as_ptr()) };
    drop(key);
    if !alone || full {
        return false;
    }
    if KEEPER.set((std::process::id(), file)).is_ok() {
        unsafe { libc::atexit(save_at_end) };
        let _ = std::thread::Builder::new().stack_size(64 << 10).spawn(|| {
            // What waits for this takes memory.
            for pause in [3, 7].into_iter().chain(std::iter::repeat(10)) {
                std::thread::sleep(std::time::Duration::from_secs(pause));
                save();
            }
        });
    }
    true
}
/// The files of versions before 0.6 have no seal and are of no use any more.
fn remove_old(folder: &std::path::Path) {
    use std::os::{fd::AsRawFd, unix::{ffi::OsStrExt, fs::OpenOptionsExt}};
    // The folder itself, not what a link in its place names.
    let place = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_DIRECTORY | libc::O_NOFOLLOW).open(folder);
    let (Ok(place), Ok(list)) = (place, std::fs::read_dir(folder)) else { return };
    for name in list.flatten().map(|e| e.file_name()) {
        let Some(number) = name.as_bytes().strip_suffix(b".a64") else { continue };
        if number.len() == 16 && number.iter().all(u8::is_ascii_hexdigit) {
            if let Ok(name) = std::ffi::CString::new(name.as_bytes()) {
                unsafe { libc::unlinkat(place.as_raw_fd(), name.as_ptr(), 0) };
            }
        }
    }
}
extern "C" fn save_at_end() {
    save();
    if std::env::var_os("MXE_DEBUG").is_some() {
        let (mut reused, mut added) = (0, 0);
        unsafe { a64_cache_counts(cache(), &mut reused, &mut added) };
        eprintln!("mxe: {reused} pieces of code reused, {added} translated");
    }
}
static BUSY: Mutex<()> = Mutex::new(());
/// The process is about to give up its rights. What it translates from now on
/// must never run in another process, so it saves once more and lets go of the
/// file. The next process of the program continues.
pub fn leave_cache() {
    use std::os::fd::AsRawFd;
    if !active() {
        return;
    }
    save();
    let keeper = KEEPER.get();
    // In a child of the keeper nobody else saves, and nobody would open the lock.
    let _busy = keeper.filter(|k| k.0 == std::process::id()).map(|_| BUSY.lock());
    unsafe { a64_cache_only_read(cache()) };
    let Some((_, file)) = keeper else { return };
    // A child has its own descriptor of the file and lets go of it as well.
    if !LEFT.swap(true, AcqRel) {
        unsafe { libc::close(file.as_raw_fd()) };
    }
}
static LEFT: AtomicBool = AtomicBool::new(false);
fn save() {
    use std::os::fd::AsRawFd;
    // A child of the process has the file as well, but not the right to it.
    let Some((_, file)) = KEEPER.get().filter(|k| k.0 == std::process::id()) else { return };
    let _busy = BUSY.lock();
    if LEFT.load(Acquire) {
        return;
    }
    unsafe { a64_cache_save(cache(), file.as_raw_fd()) };
}

/// Where the next image goes. The addresses are the same in each start, or the
/// kept code would not fit.
static NEXT: AtomicUsize = AtomicUsize::new(0x20_0000_0000);
pub fn image_place(size: usize) -> usize {
    NEXT.fetch_add(size.next_multiple_of(16 << 10) + (16 << 10), Relaxed)
}
static IMAGES: RwLock<Vec<(u64, u64)>> = RwLock::new(Vec::new());
extern "C" fn stable(_: *mut c_void, address: u64) -> c_int {
    IMAGES.read().unwrap().iter().any(|(from, to)| (*from..*to).contains(&address)) as c_int
}
/// The code of an image that stays loaded.
pub fn add_image(from: usize, size: usize) {
    IMAGES.write().unwrap().push((from as u64, (from + size) as u64));
}

/// Code in this range is new. All threads have the same translations, so one of
/// them is enough: this one if it runs code of the program, as it may go on there.
pub fn discard(address: usize, length: usize) {
    let threads = THREADS.lock().unwrap();
    let own = CURRENT.get() as usize;
    if let Some(&thread) = threads.iter().find(|t| **t == own).or(threads.first()) {
        unsafe { a64_discard((*(thread as *const Thread)).cpu, address as u64, length) };
    }
}

unsafe fn create() -> &'static Thread {
    let place = Box::leak(Box::<Thread>::new_uninit());
    let config = Config {
        size: size_of::<Config>(), user: place.as_mut_ptr().cast(), svc: system_call, fetch, code_changed,
        cache_size: 512 << 20, cache: cache(), stable, verify: 0, exact_faults: 1, call: called,
    };
    let cpu = {
        let _making = MAKING.read();
        a64_create(&config)
    };
    if cpu.is_null() {
        crate::fail(format_args!("no memory for translated code"));
    }
    const GUARD: usize = 64 << 10;
    let size = crate::sys::pthread::stack_size().max(512 << 10).next_multiple_of(16 << 10);
    let base = crate::sys::areas::mmap(std::ptr::null_mut(), size + GUARD, libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0);
    if base == libc::MAP_FAILED || crate::sys::areas::mprotect(base, GUARD, libc::PROT_NONE) != 0 {
        crate::fail(format_args!("no memory for a stack"));
    }
    let t = place.write(Thread {
        cpu, x: a64_registers(cpu), v: a64_vectors(cpu), stack: (base as usize, size + GUARD),
        running: AtomicBool::new(false), busy: AtomicBool::new(false), known: [const { Cell::new((0, None)) }; 256],
    });
    crate::sys::pthread::set_stack(base as usize + GUARD, size);
    a64_set(cpu, TPIDRRO, crate::sys::pthread::block() as u64);
    t.set(SP, (base as usize + GUARD + size - 64) as u64);
    THREADS.lock().unwrap().push(t as *const Thread as usize);
    CURRENT.set(t);
    t
}
fn current() -> &'static Thread {
    match CURRENT.get() {
        t if t.is_null() => unsafe { create() },
        t => unsafe { &*t },
    }
}
/// A thread ends. Nothing of the program runs in it any more.
pub unsafe fn leave() {
    let t = CURRENT.replace(std::ptr::null_mut());
    if !t.is_null() {
        THREADS.lock().unwrap().retain(|o| *o != t as usize);
        {
            let _making = MAKING.read();
            a64_destroy((*t).cpu);
        }
        crate::sys::areas::munmap((*t).stack.0 as *mut c_void, (*t).stack.1);
        drop(Box::from_raw(t));
    }
}

// ---- fork

/// The child has only the thread that forks. Whatever another one had locked
/// in that moment, in the translator above all, would stay locked in it. So
/// the others leave translated code first and wait. A handler of a signal on
/// this thread would wait as well, for itself: signals come after the fork.
static FORKING: AtomicBool = AtomicBool::new(false);
type Held = (MutexGuard<'static, ()>, std::sync::RwLockWriteGuard<'static, ()>, MutexGuard<'static, Vec<usize>>, MutexGuard<'static, Thunks>, MutexGuard<'static, usize>);
static mut HELD: Option<Held> = None;
/// Of the thread that forks.
static mut MASK: Option<libc::sigset_t> = None;

extern "C" fn before_fork() {
    static ONE: Mutex<()> = Mutex::new(());
    let mut mask: libc::sigset_t = unsafe { std::mem::zeroed() };
    unsafe {
        let mut all = std::mem::zeroed();
        libc::sigfillset(&mut all);
        libc::pthread_sigmask(libc::SIG_BLOCK, &all, &mut mask);
    }
    let one = ONE.lock().unwrap();
    let making = MAKING.write().unwrap();
    FORKING.store(true, SeqCst);
    let own = CURRENT.get() as usize;
    loop {
        let threads = THREADS.lock().unwrap();
        let mut busy = false;
        for &other in threads.iter().filter(|t| **t != own) {
            let other = unsafe { &*(other as *const Thread) };
            if other.running.load(SeqCst) {
                unsafe { a64_stop(other.cpu) };
                busy = true;
            }
        }
        if !busy {
            unsafe {
                HELD = Some((one, making, threads, thunks().lock().unwrap(), ARENA_USED.lock().unwrap()));
                MASK = Some(mask);
            }
            return;
        }
        drop(threads);
        std::thread::sleep(std::time::Duration::from_micros(20));
    }
}
extern "C" fn after_fork() {
    let mask = go_on();
    unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &mask, std::ptr::null_mut()) };
}
#[allow(static_mut_refs)]
fn go_on() -> libc::sigset_t {
    // The next fork of another thread may start as soon as the locks are free.
    let (held, mask) = unsafe { (HELD.take(), MASK.take()) };
    FORKING.store(false, SeqCst);
    drop(held);
    mask.unwrap()
}
extern "C" fn after_fork_in_child() {
    let mask = go_on();
    // The others are gone.
    let own = CURRENT.get() as usize;
    THREADS.lock().unwrap().retain(|t| *t == own);
    unsafe { libc::pthread_sigmask(libc::SIG_SETMASK, &mask, std::ptr::null_mut()) };
}

// ---- from the program to the host

#[repr(C, align(16))]
struct Registers {
    x: [u64; 8],
    v: [[u64; 2]; 8],
}
const WORDS: usize = 24; // the most that a call passes on the stack

std::arch::global_asm!(
    // rdi: function, rsi: Registers, rdx: words of the stack
    ".globl mxe_call_native, mxe_enter_guest", ".hidden mxe_call_native, mxe_enter_guest",
    // SysV already has the four words in the right registers.
    ".globl mxe_call_words", ".hidden mxe_call_words",
    "mxe_call_words:", "jmp r8",
    "mxe_call_native:",
    "push rbp", "mov rbp, rsp", "push rbx", "sub rsp, 216",
    "mov rbx, rsi", "mov r11, rdi",
    "movups xmm0, [rbx + 48]", "movups [rsp], xmm0",
    ".irp n, 0,16,32,48,64,80,96,112,128,144,160,176",
    "movups xmm0, [rdx + \\n]", "movups [rsp + 16 + \\n], xmm0",
    ".endr",
    ".irp n, 0,1,2,3,4,5,6,7",
    "movaps xmm\\n, [rbx + 64 + \\n * 16]",
    ".endr",
    "mov rdi, [rbx]", "mov rsi, [rbx + 8]", "mov rdx, [rbx + 16]",
    "mov rcx, [rbx + 24]", "mov r8, [rbx + 32]", "mov r9, [rbx + 40]",
    "mov eax, 8", "call r11",
    "mov [rbx], rax", "mov [rbx + 8], rdx",
    "movaps [rbx + 64], xmm0", "movaps [rbx + 80], xmm1",
    "mov rbx, [rbp - 8]", "leave", "ret",
    // r11: function of the program
    "mxe_enter_guest:",
    "push rbp", "mov rbp, rsp", "sub rsp, 192",
    "mov [rsp], rdi", "mov [rsp + 8], rsi", "mov [rsp + 16], rdx",
    "mov [rsp + 24], rcx", "mov [rsp + 32], r8", "mov [rsp + 40], r9",
    ".irp n, 0,1,2,3,4,5,6,7",
    "movaps [rsp + 64 + \\n * 16], xmm\\n",
    ".endr",
    "mov rdi, rsp", "lea rsi, [rbp + 16]", "mov rdx, r11", "call {entry}",
    "mov rax, [rsp]", "mov rdx, [rsp + 8]",
    "movaps xmm0, [rsp + 64]", "movaps xmm1, [rsp + 80]",
    "leave", "ret",
    entry = sym from_thunk,
);
extern "C" {
    fn mxe_call_native(function: usize, registers: *mut Registers, stack: *const u64);
    fn mxe_call_words(a: u64, b: u64, c: u64, d: u64, function: usize) -> u64;
    fn mxe_enter_guest();
}

unsafe fn leave_guest(t: &Thread) {
    t.set_busy(false);
    while crate::sys::signal::waiting() {
        t.set_busy(true);
        interrupted(t);
        t.set_busy(false);
    }
}

/// Fixed signatures with at most four integer or pointer arguments and
/// a single word result (or void). No vectors or stack arguments to copy.
unsafe fn call_words(t: &Thread, function: usize) {
    // A signal handler can reuse the guest registers once busy is clear.
    let [a, b, c, d] = std::array::from_fn(|i| t.x(i));
    leave_guest(t);
    let result = mxe_call_words(a, b, c, d, function);
    t.set_busy(true);
    t.set(0, result);
}

unsafe fn call_native(t: &Thread, function: usize) {
    let mut r = Registers { x: *(t.x as *const _), v: *(t.v as *const _) };
    let (sp, end) = (t.x(SP) as usize, t.stack.0 + t.stack.1);
    let mut copy = [0u64; WORDS];
    let mut stack = sp as *const u64;
    if sp < end && sp + WORDS * 8 > end {
        std::ptr::copy_nonoverlapping(stack, copy.as_mut_ptr(), (end - sp) / 8);
        stack = copy.as_ptr();
    }
    leave_guest(t);
    mxe_call_native(function, &mut r, stack);
    t.set_busy(true);
    t.set(0, r.x[0]);
    t.set(1, r.x[1]);
    *t.v = r.v[0];
    *t.v.add(1) = r.v[1];
}

pub use faults::fault;

/// Where functions of the program return to when the host called them.
fn end() -> u64 {
    mxe_call_native as *const () as u64 + 1
}

/// The program called a function of the host. It goes on where that returns to.
unsafe fn call_host(t: &Thread, function: usize) {
    t.set(PC, t.x(LINK));
    let known = &t.known[(function >> 4 ^ function >> 12) & 255];
    if known.get().0 != function {
        known.set((function, specials().get(&function)));
    }
    match known.get().1 {
        None => call_native(t, function),
        Some(special) => special.call(t, function),
    }
}
/// The same without leaving the translated code. What is not a plain call, and
/// what has to wait for a gap, is left to `run`.
unsafe extern "C" fn called(t: *mut c_void, _: *mut Cpu, pc: u64) -> c_int {
    let t = &*(t as *const Thread);
    if pc < 4096 || pc == end() || pc == faults::end_of_handler() || crate::sys::signal::waiting() {
        return 0;
    }
    t.running.store(false, Release);
    call_host(t, pc as usize);
    t.running.store(true, SeqCst);
    if FORKING.load(SeqCst) || crate::sys::signal::waiting() {
        a64_stop(t.cpu);
    }
    1
}

unsafe fn run(t: &Thread, function: u64) {
    t.set(PC, function);
    loop {
        t.running.store(true, SeqCst);
        if FORKING.load(SeqCst) {
            t.running.store(false, SeqCst);
            std::thread::sleep(std::time::Duration::from_micros(50));
            continue;
        }
        if crate::sys::signal::waiting() {
            t.running.store(false, SeqCst);
            crate::sys::signal::each_waiting(|signal| faults::start_handler(t, crate::sys::signal::Fault::sent(signal)));
            continue;
        }
        let why = a64_run(t.cpu);
        t.running.store(false, SeqCst);
        let fault = if why == STOPPED || why == NO_CODE { None } else { crate::sys::signal::Fault::of(why == FAULT, why == BREAKPOINT, t.x(PC)) };
        // The next round starts the handlers, except when this code is done.
        if why != STOPPED && crate::sys::signal::waiting() {
            interrupted(t);
        }
        let pc = t.x(PC);
        match why {
            STOPPED => {}
            NO_CODE if pc == end() => return,
            NO_CODE if pc == faults::end_of_handler() => faults::finish_handler(t),
            NO_CODE => {
                if pc < 4096 {
                    crate::fail(format_args!("the program jumped to {pc:#x} from {}", place(t.x(LINK) as usize)));
                }
                call_host(t, pc as usize)
            }
            _ if fault.is_some_and(|f| faults::raise(t, f) || faults::start_handler(t, f)) => {}
            FAULT => crate::sys::signal::end_by_fault(fault.unwrap()),
            _ => {
                let what = if why == BREAKPOINT { "stopped itself" } else { "contains an instruction that MXE does not know" };
                eprintln!("mxe: this program {what} ({:08x} at {})", (pc as *const u32).read_unaligned(), place(pc as usize));
                show_calls();
                libc::abort()
            }
        }
    }
}

/// Runs the handlers of signals that arrived within translated code, where the
/// program cannot go on at another place. That code expects no call there: all its registers, the flags and the 128 bytes below
/// the stack pointer stay as they are.
unsafe fn interrupted(t: &Thread) {
    let x: [u64; PC + 1] = std::array::from_fn(|n| t.x(n));
    let v = *(t.v as *const [[u64; 2]; 32]);
    let state = STATE.map(|r| a64_get(t.cpu, r));
    let errno = *libc::__errno_location();
    t.set(SP, (x[SP] - 128) & !15);
    crate::sys::signal::deliver_waiting();
    *libc::__errno_location() = errno;
    std::ptr::copy_nonoverlapping(x.as_ptr(), t.x, x.len());
    *(t.v as *mut [[u64; 2]; 32]) = v;
    for (r, value) in STATE.into_iter().zip(state) {
        a64_set(t.cpu, r, value);
    }
}

unsafe extern "C" fn enter(r: *mut Registers, function: u64, below: *const u64, words: usize) {
    let t = current();
    let was = t.set_busy(true);
    let kept = (t.x(SP), t.x(LINK), t.x(PC), t.x(29));
    let sp = (kept.0 as usize - words.next_multiple_of(2) * 8) & !15;
    std::ptr::copy_nonoverlapping(below, sp as *mut u64, words);
    std::ptr::copy_nonoverlapping((*r).x.as_ptr(), t.x, 8);
    std::ptr::copy_nonoverlapping((*r).v.as_ptr(), t.v, 8);
    t.set(SP, sp as u64);
    t.set(LINK, end());
    run(t, function);
    (*r).x[0] = t.x(0);
    (*r).x[1] = t.x(1);
    (*r).v[0] = *t.v;
    (*r).v[1] = *t.v.add(1);
    t.set(SP, kept.0);
    t.set(LINK, kept.1);
    t.set(PC, kept.2);
    t.set(29, kept.3);
    t.set_busy(was);
    if !was && crate::sys::signal::waiting() {
        let errno = *libc::__errno_location();
        crate::sys::signal::deliver_waiting();
        *libc::__errno_location() = errno;
    }
}
unsafe extern "C" fn from_thunk(r: *mut Registers, stack: *const u64, function: u64) {
    // ARM64 has two more registers for arguments.
    (*r).x[6] = *stack;
    (*r).x[7] = *stack.add(1);
    enter(r, function, stack.add(2), 6)
}

/// Calls a function of the program, on either processor.
pub unsafe fn call(function: usize, arguments: &[usize]) -> usize {
    if active() && !is_host(function) {
        let mut r = Registers { x: [0; 8], v: [[0; 2]; 8] };
        for (to, from) in r.x.iter_mut().zip(arguments) {
            *to = *from as u64;
        }
        enter(&mut r, function as u64, std::ptr::null(), 0);
        return r.x[0] as usize;
    }
    let a = |n: usize| arguments.get(n).copied().unwrap_or(0);
    let f: unsafe extern "C" fn(usize, usize, usize, usize) -> usize = std::mem::transmute(function);
    f(a(0), a(1), a(2), a(3))
}

/// The same on the stack that `choose` gives for the one in use.
pub unsafe fn call_on(choose: impl Fn(usize) -> usize, function: usize, arguments: &[usize]) {
    let t = current();
    let sp = t.x(SP);
    t.set(SP, choose(sp as usize) as u64);
    call(function, arguments);
    t.set(SP, sp);
}

// ---- functions of the program that the host calls

const ARENA_SIZE: usize = 64 << 20;
static ARENA: AtomicUsize = AtomicUsize::new(0);
static ARENA_USED: Mutex<usize> = Mutex::new(0);
/// Memory for native code, which the program cannot mistake for its own.
pub fn native_pages(count: usize) -> usize {
    let mut used = ARENA_USED.lock().unwrap();
    unsafe {
        if ARENA.load(Relaxed) == 0 {
            let at = crate::sys::areas::mmap(std::ptr::null_mut(), ARENA_SIZE, libc::PROT_NONE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0);
            assert!(at != libc::MAP_FAILED, "out of memory");
            ARENA.store(at as usize, Relaxed);
        }
        let at = ARENA.load(Relaxed) + *used;
        *used += count * 4096;
        assert!(*used <= ARENA_SIZE && crate::sys::areas::mprotect(at as *mut c_void, count * 4096, libc::PROT_READ | libc::PROT_WRITE) == 0, "out of memory");
        at
    }
}

#[derive(Default)]
struct Thunks {
    made: HashMap<usize, usize>,
    free: Vec<usize>,
}
fn thunks() -> &'static Mutex<Thunks> {
    static THUNKS: OnceLock<Mutex<Thunks>> = OnceLock::new();
    THUNKS.get_or_init(Default::default)
}

/// A native function that runs this one of the program.
pub fn callable(function: usize) -> usize {
    if !active() || function < 4096 || is_host(function) {
        return function;
    }
    let mut thunks = thunks().lock().unwrap();
    if let Some(&at) = thunks.made.get(&function) {
        return at;
    }
    if thunks.free.is_empty() {
        // A page of code takes its addresses from the page that follows.
        let page = native_pages(2);
        for at in (page..page + 4096).step_by(16) {
            let mut code = vec![0x4c, 0x8b, 0x1d]; // mov r11, [rip + ...]
            code.extend((4096i32 - 7).to_le_bytes());
            code.extend([0xff, 0x25]); // jmp [rip + ...]
            code.extend((4096i32 + 8 - 13).to_le_bytes());
            unsafe { std::ptr::copy_nonoverlapping(code.as_ptr(), at as *mut u8, code.len()) };
            thunks.free.push(at);
        }
        unsafe { crate::sys::areas::mprotect(page as *mut c_void, 4096, libc::PROT_READ | libc::PROT_EXEC) };
    }
    let at = thunks.free.pop().unwrap();
    unsafe { ((at + 4096) as *mut [usize; 2]).write([function, mxe_enter_guest as *const () as usize]) };
    thunks.made.insert(function, at);
    at
}

// ---- functions that need more than converted registers

enum Special {
    /// These arguments are functions.
    Functions(&'static [usize]),
    /// Unnamed arguments are always on the stack: integers from this one on.
    Integers(usize),
    /// A list of arguments at this place, after the format. `true`: the
    /// arguments themselves follow, and the function is the one with a list.
    List { function: usize, at: usize, unnamed: bool, scan: bool },
    /// Two floats, which x86-64 returns in one register.
    Floats,
    /// Short integer calls. The listed arguments can have tagged addresses.
    Words(&'static [usize]),
}

/// `va_list` of x86-64 without any registers left. The memory of an ARM64
/// list has the same layout: eight bytes for each value.
#[repr(C)]
struct List {
    integers: u32,
    vectors: u32,
    stack: u64,
    registers: u64,
}

impl Special {
    unsafe fn call(&self, t: &Thread, function: usize) {
        match *self {
            Special::Functions(arguments) => {
                for &n in arguments {
                    t.set(n, callable(t.x(n) as usize) as u64);
                }
                call_native(t, function)
            }
            Special::Words(arguments) => {
                for &n in arguments {
                    if let Some(plain) = tags::without(t.x(n)) {
                        t.set(n, plain);
                    }
                }
                call_words(t, function)
            }
            Special::Integers(from) => {
                for n in from..(from + 2).min(8) {
                    t.set(n, *((t.x(SP) as usize + (n - from) * 8) as *const u64));
                }
                call_native(t, function)
            }
            Special::List { function, at, unnamed, scan } => {
                let stack = if unnamed { t.x(SP) } else { t.x(at) };
                let mut list = List { integers: 48, vectors: 176, stack, registers: 0 };
                let format = plain_format(t.x(at - 1) as *const c_char, scan);
                if let Some(f) = &format {
                    t.set(at - 1, f.as_ptr() as u64);
                }
                t.set(at, &raw mut list as u64);
                call_native(t, function)
            }
            Special::Floats => {
                call_native(t, function);
                let both = (*t.v)[0];
                *t.v = [both & 0xffff_ffff, 0];
                *t.v.add(1) = [both >> 32, 0];
            }
        }
    }
}

/// `long double` is the same as `double` on ARM64: `%Lf` becomes `%f`, or
/// `%lf` for input. Without it the format stays as it is.
unsafe fn plain_format(format: *const c_char, scan: bool) -> Option<Vec<u8>> {
    if format.is_null() || libc::strchr(format, b'L' as c_int).is_null() {
        return None;
    }
    let mut out = Vec::new();
    let mut inside = false;
    let mut rest = std::ffi::CStr::from_ptr(format).to_bytes_with_nul().iter().peekable();
    while let Some(&c) = rest.next() {
        if inside && c == b'L' && rest.peek().is_some_and(|c| b"aAeEfFgG".contains(c)) {
            if scan {
                out.push(b'l');
            }
            continue;
        }
        inside = if inside { !(c.is_ascii_alphabetic() && !b"hlLqjzt".contains(&c)) && c != b'%' } else { c == b'%' };
        out.push(c);
    }
    Some(out)
}

const FUNCTIONS: &[(&str, &[usize])] = &[
    ("qsort", &[3]), ("qsort_r", &[4]), ("bsearch", &[4]), ("lfind", &[4]), ("lsearch", &[4]),
    ("tsearch", &[2]), ("tfind", &[2]), ("tdelete", &[2]), ("twalk", &[1]), ("nftw", &[1]),
    ("atexit", &[0]), ("__cxa_atexit", &[0]), ("_tlv_atexit", &[0]), ("pthread_create", &[2]), ("pthread_create_suspended_np", &[2]),
    ("pthread_once", &[1]), ("mxe_once", &[1]), ("pthread_key_create", &[1]), ("pthread_atfork", &[0, 1, 2]), ("dispatch_once_f", &[2]),
    ("_dyld_register_func_for_add_image", &[0]), ("_mxe_register_func_for_start_image", &[0]),
];
/// C++ marks the names of some types in the upper byte, and programs use them as text.
const WORD_CALLS: &[(&str, &[usize])] = &[
    ("malloc", &[]), ("calloc", &[]), ("realloc", &[]), ("free", &[]), ("fread", &[]), ("fwrite", &[]),
    ("mxe_memcpy", &[]), ("mxe_memmove", &[]), ("mxe_memset", &[]), ("mxe_memcmp", &[]), ("mxe_strlen", &[]), ("mxe_strncmp", &[]),
    ("strlen", &[0]), ("strcmp", &[0, 1]), ("strncmp", &[0, 1]), ("strcasecmp", &[0, 1]), ("strncasecmp", &[0, 1]), ("strnlen", &[0]),
    ("strcpy", &[0, 1]), ("strncpy", &[0, 1]), ("strcat", &[0, 1]), ("strdup", &[0]), ("strndup", &[0]), ("strstr", &[0, 1]), ("strchr", &[0]), ("strrchr", &[0]),
    ("strlcpy", &[0, 1]), ("strlcat", &[0, 1]), ("memcpy", &[0, 1]), ("memmove", &[0, 1]), ("memcmp", &[0, 1]), ("memchr", &[0]),
];
const INTEGERS: &[(&str, usize)] = &[
    ("open", 2), ("openat", 3), ("fcntl", 2), ("ioctl", 2), ("semctl", 3), ("shm_open", 2), ("sem_open", 2),
];
/// With unnamed arguments, with a list, and where that is.
const LISTS: &[(&str, &str, usize)] = &[
    ("printf", "vprintf", 1), ("fprintf", "vfprintf", 2), ("sprintf", "vsprintf", 2), ("snprintf", "vsnprintf", 3),
    ("asprintf", "vasprintf", 2), ("dprintf", "vdprintf", 2), ("scanf", "vscanf", 1), ("fscanf", "vfscanf", 2),
    ("sscanf", "vsscanf", 2), ("snprintf_l", "vsnprintf_l", 4), ("asprintf_l", "vasprintf_l", 3),
    ("fprintf_l", "vfprintf_l", 3), ("printf_l", "vprintf_l", 2), ("sprintf_l", "vsprintf_l", 3), ("sscanf_l", "vsscanf_l", 3), ("__snprintf_chk", "__vsnprintf_chk", 5),
    ("__sprintf_chk", "__vsprintf_chk", 4), ("warn", "vwarn", 1), ("warnx", "vwarnx", 1), ("err", "verr", 2),
    ("errx", "verrx", 2), ("syslog", "vsyslog", 2),
    ("wprintf", "vwprintf", 1), ("fwprintf", "vfwprintf", 2), ("swprintf", "vswprintf", 3),
    ("fwscanf", "vfwscanf", 2), ("swscanf", "vswscanf", 2),
];

fn specials() -> &'static HashMap<usize, Special> {
    static TABLE: OnceLock<HashMap<usize, Special>> = OnceLock::new();
    TABLE.get_or_init(|| {
        let find = |name: &str| symbols::find(&format!("_{name}"));
        let mut table = HashMap::new();
        for &(name, arguments) in FUNCTIONS {
            table.extend(find(name).map(|f| (f, Special::Functions(arguments))));
        }
        for &(name, arguments) in WORD_CALLS {
            table.extend(find(name).map(|f| (f, Special::Words(arguments))));
        }
        for &(name, from) in INTEGERS {
            table.extend(find(name).map(|f| (f, Special::Integers(from))));
        }
        for &(unnamed, listed, at) in LISTS {
            let Some(function) = find(listed) else {
                debug_assert!(false, "{listed}");
                continue;
            };
            let scan = listed.contains("scanf");
            table.insert(function, Special::List { function, at, unnamed: false, scan });
            table.extend(find(unnamed).map(|f| (f, Special::List { function, at, unnamed: true, scan })));
        }
        for name in ["__sincosf_stret", "__mulsc3"] {
            table.extend(find(name).map(|f| (f, Special::Floats)));
        }
        table
    })
}

/// Functions for `long double` are those for `double` here.
pub fn alias(name: &str) -> &str {
    const LONG: &[&str] = &[
        "acosl", "atan2l", "atanl", "ceill", "copysignl", "cosl", "expl", "fabsl", "floorl", "fmaxl", "fmodl", "frexpl",
        "hypotl", "ldexpl", "log10l", "log2l", "logl", "modfl", "powl", "rintl", "roundl", "sinl", "sqrtl", "tanl", "truncl",
        "acoshl", "asinhl", "atanhl", "asinl", "sinhl", "coshl", "tanhl", "exp2l", "expm1l", "log1pl", "erfl",
        "erfcl", "lgammal", "tgammal", "fmal", "fdiml", "nearbyintl", "nextafterl", "nexttowardl", "remainderl",
        "remquol", "logbl", "ilogbl", "scalbnl", "scalblnl", "lrintl", "llrintl", "lroundl", "llroundl", "nanl",
    ];
    match name {
        "strtold" => "strtod",
        "wcstold" => "wcstod",
        "strtold_l" => "strtod_l",
        _ if LONG.contains(&name) => &name[..name.len() - 1],
        _ => name,
    }
}

// ---- signals

/// Whether a handler has to wait, because the registers of this thread are in
/// use. If the program itself runs, it stops at the next chance.
pub fn interrupt() -> bool {
    let t = CURRENT.get();
    if t.is_null() || unsafe { !(*t).busy.load(Relaxed) } {
        return false;
    }
    unsafe {
        if (*t).running.load(Relaxed) {
            a64_stop((*t).cpu);
        }
    }
    true
}
/// Whether this thread is in a function of the host that its program called.
pub fn waits_outside() -> bool {
    let t = CURRENT.get();
    !t.is_null() && unsafe { !(*t).running.load(Relaxed) }
}
/// For the profiler, within a signal: the function that translated code returns to.
pub fn caller() -> Option<usize> {
    let t = CURRENT.get();
    (!t.is_null()).then(|| unsafe { (*t).x(LINK) as usize })
}
/// General registers, frame, link, stack, program counter.
pub fn registers() -> [u64; 33] {
    let t = current();
    std::array::from_fn(|n| unsafe { t.x(n) })
}

/// The last three places that the program goes back to from here.
pub fn callers() -> [usize; 3] {
    let mut last = [0; 3];
    let mut count = 0;
    if !CURRENT.get().is_null() {
        each_call(|call| {
            last[count] = call;
            count += 1;
            count < 3
        });
    }
    last
}
pub fn place(address: usize) -> String {
    match crate::dyld::describe(address) {
        Some(text) => text,
        None => format!("{address:#x}"),
    }
}
/// Addresses that the functions of this thread return to, the last one first.
pub fn calls(most: usize) -> Vec<usize> {
    let mut all = Vec::new();
    each_call(|call| {
        all.push(call);
        all.len() < most
    });
    all.truncate(most);
    all
}
/// The same without memory of its own, for a signal. `more` says whether to go on.
pub fn each_call(mut more: impl FnMut(usize) -> bool) {
    let t = current();
    let mut frame = unsafe { t.x(29) as usize };
    // Two words before the frame are read as well.
    let within = |frame: usize| move |(start, size): (usize, usize)| (start + 16..(start + size).saturating_sub(15)).contains(&frame);
    let stacks = [t.stack, crate::sys::signal::other_stack()];
    let mut go = more(unsafe { t.x(LINK) } as usize);
    while go && frame % 8 == 0 && stacks.into_iter().any(within(frame)) {
        let [next, back] = unsafe { *(frame as *const [usize; 2]) };
        // What a signal interrupted may have another stack.
        let low = unsafe { crate::sys::signal::interrupted(frame as *const usize) }.unwrap_or(frame + 1);
        go = more(back) && next >= low;
        frame = next;
    }
}
fn show_calls() {
    eprint!("{}", list_calls());
}
fn list_calls() -> String {
    calls(80).into_iter().map(|back| format!("mxe:   called from {}\n", place(back))).collect()
}
/// For a fault: where the program was, as far as that is known. In one piece, as
/// several threads may report at once.
pub fn report() {
    crate::report::tell(&whereabouts());
}
/// The same as a text.
pub fn whereabouts() -> String {
    let t = CURRENT.get();
    if t.is_null() {
        return String::new();
    }
    unsafe {
        let mut text = format!("mxe: thread {} of process {} was near {}\n", libc::gettid(), libc::getpid(), place((*t).x(PC) as usize));
        for from in (0..31).step_by(8) {
            let list: Vec<String> = (from..(from + 8).min(31)).map(|n| format!("x{n}={:x}", (*t).x(n))).collect();
            text += &format!("mxe:   {}\n", list.join(" "));
        }
        text + &list_calls()
    }
}
