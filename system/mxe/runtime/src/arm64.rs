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
use crate::symbols;
use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::{c_char, c_int, c_void};
use std::sync::atomic::{compiler_fence, AtomicBool, AtomicUsize, Ordering::*};
use std::sync::{Mutex, OnceLock};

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
}

/// Functions that need registers of the program, written in its machine code.
pub const JUMP: &str = "/usr/lib/system/libmxe_jump.dylib";
pub const JUMP_NAMES: [&str; 8] = ["_setjmp", "__setjmp", "_sigsetjmp", "_longjmp", "__longjmp", "_siglongjmp",
    "___chkstk_darwin", "__tlv_bootstrap"];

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
    stable: usize,
    verify: c_int,
}
#[cfg(mxe_arm64)]
extern "C" {
    fn a64_create(config: *const Config) -> *mut Cpu;
    fn a64_destroy(cpu: *mut Cpu);
    fn a64_run(cpu: *mut Cpu) -> c_int;
    fn a64_stop(cpu: *mut Cpu);
    fn a64_set(cpu: *mut Cpu, register: c_int, value: u64);
    fn a64_registers(cpu: *mut Cpu) -> *mut u64;
    fn a64_vectors(cpu: *mut Cpu) -> *mut [u64; 2];
    fn a64_discard(cpu: *mut Cpu, address: u64, length: usize);
}
#[cfg(not(mxe_arm64))]
mod none {
    use super::*;
    pub unsafe fn a64_create(_: *const Config) -> *mut Cpu { std::ptr::null_mut() }
    pub unsafe fn a64_destroy(_: *mut Cpu) {}
    pub unsafe fn a64_run(_: *mut Cpu) -> c_int { 2 }
    pub unsafe fn a64_stop(_: *mut Cpu) {}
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
const STOPPED: c_int = 0;
const NO_CODE: c_int = 1;
const BREAKPOINT: c_int = 3;

/// The translated side of a thread.
struct Thread {
    cpu: *mut Cpu,
    x: *mut u64,
    v: *mut [u64; 2],
    stack: (usize, usize),
    /// Inside translated code. Only signal handlers of this thread look at it.
    running: Cell<bool>,
    known: [Cell<(usize, Option<&'static Special>)>; 256],
}
impl Thread {
    unsafe fn x(&self, n: usize) -> u64 { *self.x.add(n) }
    unsafe fn set(&self, n: usize, value: u64) { *self.x.add(n) = value }
}

thread_local! {
    static CURRENT: Cell<*mut Thread> = const { Cell::new(std::ptr::null_mut()) };
}
static CPUS: Mutex<Vec<usize>> = Mutex::new(Vec::new());

extern "C" {
    static __executable_start: u8;
    static etext: u8;
}
fn is_host(address: usize) -> bool {
    let (low, high) = (&raw const __executable_start as usize, &raw const etext as usize);
    (low..high).contains(&address) || (ARENA.load(Relaxed)..ARENA.load(Relaxed) + ARENA_SIZE).contains(&address)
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
/// Code in this range is new.
pub fn discard(address: usize, length: usize) {
    for &cpu in CPUS.lock().unwrap().iter() {
        unsafe { a64_discard(cpu as *mut Cpu, address as u64, length) };
    }
}

unsafe fn create() -> &'static Thread {
    let config = Config {
        size: size_of::<Config>(), user: std::ptr::null_mut(), svc: system_call, fetch, code_changed,
        cache_size: 256 << 20, cache: std::ptr::null_mut(), stable: 0, verify: 0,
    };
    let cpu = a64_create(&config);
    if cpu.is_null() {
        crate::fail(format_args!("no memory for translated code"));
    }
    const GUARD: usize = 64 << 10;
    let size = crate::sys::pthread::stack_size().max(512 << 10).next_multiple_of(16 << 10);
    let base = libc::mmap(std::ptr::null_mut(), size + GUARD, libc::PROT_READ | libc::PROT_WRITE,
        libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0);
    if base == libc::MAP_FAILED || libc::mprotect(base, GUARD, libc::PROT_NONE) != 0 {
        crate::fail(format_args!("no memory for a stack"));
    }
    let t = Box::leak(Box::new(Thread {
        cpu, x: a64_registers(cpu), v: a64_vectors(cpu), stack: (base as usize, size + GUARD),
        running: Cell::new(false), known: [const { Cell::new((0, None)) }; 256],
    }));
    crate::sys::pthread::set_stack(base as usize + GUARD, size);
    a64_set(cpu, TPIDRRO, crate::sys::pthread::block() as u64);
    t.set(SP, (base as usize + GUARD + size - 64) as u64);
    CPUS.lock().unwrap().push(cpu as usize);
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
        CPUS.lock().unwrap().retain(|c| *c != (*t).cpu as usize);
        a64_destroy((*t).cpu);
        libc::munmap((*t).stack.0 as *mut c_void, (*t).stack.1);
        drop(Box::from_raw(t));
    }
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
    fn mxe_enter_guest();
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
    mxe_call_native(function, &mut r, stack);
    t.set(0, r.x[0]);
    t.set(1, r.x[1]);
    *t.v = r.v[0];
    *t.v.add(1) = r.v[1];
}

/// Where functions of the program return to when the host called them.
fn end() -> u64 {
    mxe_call_native as *const () as u64 + 1
}

unsafe fn run(t: &Thread, function: u64) {
    t.set(PC, function);
    loop {
        t.running.set(true);
        compiler_fence(SeqCst);
        let why = a64_run(t.cpu);
        compiler_fence(SeqCst);
        t.running.set(false);
        compiler_fence(SeqCst);
        let errno = *libc::__errno_location();
        crate::sys::signal::deliver_waiting();
        *libc::__errno_location() = errno;
        let pc = t.x(PC);
        match why {
            STOPPED => {}
            NO_CODE if pc == end() => return,
            NO_CODE => {
                let back = t.x(LINK);
                if pc < 4096 {
                    crate::fail(format_args!("the program jumped to {pc:#x} from {}", place(back as usize)));
                }
                t.set(PC, back);
                let known = &t.known[(pc >> 4 ^ pc >> 12) as usize & 255];
                if known.get().0 != pc as usize {
                    known.set((pc as usize, specials().get(&(pc as usize))));
                }
                match known.get().1 {
                    None => call_native(t, pc as usize),
                    Some(special) => special.call(t, pc as usize),
                }
            }
            _ => {
                let what = if why == BREAKPOINT { "stopped itself" } else { "contains an instruction that MXE does not know" };
                eprintln!("mxe: this program {what} ({:08x} at {})", (pc as *const u32).read_unaligned(), place(pc as usize));
                show_calls();
                libc::abort()
            }
        }
    }
}

unsafe extern "C" fn enter(r: *mut Registers, function: u64, below: *const u64, words: usize) {
    let t = current();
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

// ---- functions of the program that the host calls

const ARENA_SIZE: usize = 64 << 20;
static ARENA: AtomicUsize = AtomicUsize::new(0);
static ARENA_USED: Mutex<usize> = Mutex::new(0);
/// Memory for native code, which the program cannot mistake for its own.
pub fn native_pages(count: usize) -> usize {
    let mut used = ARENA_USED.lock().unwrap();
    unsafe {
        if ARENA.load(Relaxed) == 0 {
            let at = libc::mmap(std::ptr::null_mut(), ARENA_SIZE, libc::PROT_NONE, libc::MAP_PRIVATE | libc::MAP_ANONYMOUS | libc::MAP_NORESERVE, -1, 0);
            assert!(at != libc::MAP_FAILED, "out of memory");
            ARENA.store(at as usize, Relaxed);
        }
        let at = ARENA.load(Relaxed) + *used;
        *used += count * 4096;
        assert!(*used <= ARENA_SIZE && libc::mprotect(at as *mut c_void, count * 4096, libc::PROT_READ | libc::PROT_WRITE) == 0, "out of memory");
        at
    }
}

#[derive(Default)]
struct Thunks {
    made: HashMap<usize, usize>,
    free: Vec<usize>,
}
static THUNKS: OnceLock<Mutex<Thunks>> = OnceLock::new();

/// A native function that runs this one of the program.
pub fn callable(function: usize) -> usize {
    if !active() || function < 4096 || is_host(function) {
        return function;
    }
    let mut thunks = THUNKS.get_or_init(Default::default).lock().unwrap();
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
        unsafe { libc::mprotect(page as *mut c_void, 4096, libc::PROT_READ | libc::PROT_EXEC) };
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
    ("tsearch", &[2]), ("tfind", &[2]), ("tdelete", &[2]), ("twalk", &[1]), ("nftw", &[1]), ("scandir", &[2, 3]),
    ("atexit", &[0]), ("__cxa_atexit", &[0]), ("_tlv_atexit", &[0]), ("pthread_create", &[2]),
    ("pthread_once", &[1]), ("pthread_key_create", &[1]), ("pthread_atfork", &[0, 1, 2]), ("dispatch_once_f", &[2]),
    ("_dyld_register_func_for_add_image", &[0]), ("_mxe_register_func_for_start_image", &[0]),
];
const INTEGERS: &[(&str, usize)] = &[
    ("open", 2), ("openat", 3), ("fcntl", 2), ("ioctl", 2), ("semctl", 3), ("shm_open", 2), ("sem_open", 2),
];
/// With unnamed arguments, with a list, and where that is.
const LISTS: &[(&str, &str, usize)] = &[
    ("printf", "vprintf", 1), ("fprintf", "vfprintf", 2), ("sprintf", "vsprintf", 2), ("snprintf", "vsnprintf", 3),
    ("asprintf", "vasprintf", 2), ("dprintf", "vdprintf", 2), ("scanf", "vscanf", 1), ("fscanf", "vfscanf", 2),
    ("sscanf", "vsscanf", 2), ("snprintf_l", "vsnprintf_l", 4), ("asprintf_l", "vasprintf_l", 3),
    ("fprintf_l", "vfprintf_l", 3), ("sscanf_l", "vsscanf_l", 3), ("__snprintf_chk", "__vsnprintf_chk", 5),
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

/// Whether this thread is in the middle of translated code, where its
/// registers are not those of the program. Then it stops at the next chance.
pub fn interrupt() -> bool {
    let t = CURRENT.get();
    if t.is_null() || unsafe { !(*t).running.get() } {
        return false;
    }
    unsafe { a64_stop((*t).cpu) };
    true
}
/// General registers, frame, link, stack, program counter.
pub fn registers() -> [u64; 33] {
    let t = current();
    std::array::from_fn(|n| unsafe { t.x(n) })
}

fn place(address: usize) -> String {
    match crate::dyld::describe(address) {
        Some(text) => text,
        None => format!("{address:#x}"),
    }
}
/// Addresses that the functions of this thread return to, the last one first.
pub fn calls(most: usize) -> Vec<usize> {
    let t = current();
    let (mut frame, low, high) = unsafe { (t.x(29) as usize, t.stack.0, t.stack.0 + t.stack.1 - 16) };
    let mut all = vec![unsafe { t.x(LINK) } as usize];
    while all.len() < most && frame % 8 == 0 && (low..high).contains(&frame) {
        let [next, back] = unsafe { *(frame as *const [usize; 2]) };
        all.push(back);
        if next <= frame {
            break;
        }
        frame = next;
    }
    all.truncate(most);
    all
}
fn show_calls() {
    for back in calls(24) {
        eprintln!("mxe:   called from {}", place(back));
    }
}
/// For a fault: where the program was, as far as that is known.
pub fn report() {
    let t = CURRENT.get();
    if !t.is_null() {
        unsafe {
            eprintln!("mxe: the program was near {}", place((*t).x(PC) as usize));
            show_calls();
        }
    }
}
