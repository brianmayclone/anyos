//! MXE host: loads a macOS program into this process and runs it.
//!
//! `mxe-host [--argv0 NAME] PROGRAM [ARGUMENT...]`
//!
//! `MXE_DEBUG=1` reports loaded images and missing functions.
#![no_main]
#![allow(clashing_extern_declarations, clippy::missing_safety_doc)]

mod heap;
#[cfg_attr(target_arch = "aarch64", path = "native.rs")]
mod arm64;
mod dyld;
mod entry;
mod gl;
mod place;
mod profile;
mod sys;
mod symbols;

use std::ffi::{c_char, c_int, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};

static DEBUG: AtomicBool = AtomicBool::new(false);

pub fn debug() -> bool {
    DEBUG.load(Relaxed)
}

#[macro_export]
macro_rules! debug {
    ($($t:tt)*) => { if $crate::debug() { eprintln!("mxe: {}", format_args!($($t)*)); } };
}

/// Ends the process with a message for the user.
pub fn fail(message: std::fmt::Arguments) -> ! {
    eprintln!("mxe: {message}");
    unsafe { libc::_exit(126) }
}

#[no_mangle]
unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    let top = sys::pthread::map_main_stack();
    #[cfg(target_arch = "aarch64")]
    std::arch::asm!(
        "mov sp, {top}", "mov x29, xzr", "bl {start}", "brk #0",
        top = in(reg) top, start = sym start,
        in("x0") argc as usize, in("x1") argv, options(noreturn)
    );
    #[cfg(target_arch = "x86_64")]
    std::arch::asm!(
        "mov rsp, {top}", "xor ebp, ebp", "call {start}", "ud2",
        top = in(reg) top, start = sym start,
        in("rdi") argc as usize, in("rsi") argv, options(noreturn)
    )
}

unsafe extern "C" fn start(argc: c_int, argv: *const *const c_char) -> ! {
    DEBUG.store(std::env::var_os("MXE_DEBUG").is_some(), Relaxed);
    sys::signal::report_faults();
    if DEBUG.load(Relaxed) {
        sys::signal::answer_looks();
    }
    profile::start();
    let mut args: Vec<&CStr> = (1..argc as usize).map(|i| CStr::from_ptr(*argv.add(i))).collect();
    let mut argv0 = None;
    if args.first().is_some_and(|a| *a == c"--argv0") && args.len() > 2 {
        argv0 = Some(args[1]);
        args.drain(..2);
    }
    let Some(&program) = args.first() else {
        fail(format_args!("usage: mxe-host PROGRAM [ARGUMENT...]"))
    };
    let path = std::fs::canonicalize(std::path::Path::new(
        program.to_str().unwrap_or_else(|_| fail(format_args!("program path is not UTF-8"))),
    ))
    .unwrap_or_else(|e| fail(format_args!("{}: {e}", program.to_string_lossy())));
    let path = path.to_string_lossy().into_owned();
    if let Some(name) = argv0 {
        args[0] = name;
    }
    let args: Vec<CString> = args.into_iter().map(|a| a.to_owned()).collect();

    sys::init();
    // The arguments lie at the upper end of the first stack.
    let program = dyld::start(&path).unwrap_or_else(|e| fail(format_args!("{path}: {e}")));
    #[cfg(target_arch = "x86_64")]
    if !arm64::active() {
        sys::commpage::map(argv as usize);
    }
    entry::run(program, &path, args)
}
