// The list of library initializers for ARM64, a part of tls.rs. The runtime
// walks it in user mode, see libs/libwxecore/arm64/start.h. No code is
// generated, so exceptions unwind through these calls like through others.

/// base, function, kind
const START_RECORD: usize = 24;
/// Ends the list. The function is the entry point of the program, or zero
/// for a library that the program loads itself.
const START_END: u64 = 0;
const TLS_CALLBACK: u64 = 1;
/// The start fails if this one returns zero.
const DLL_MAIN: u64 = 2;

fn push_start(list: &mut Vec<u8>, base: u64, function: u64, kind: u64) {
    for word in [base, function, kind] {
        list.extend_from_slice(&word.to_le_bytes());
    }
}

fn begin_start() -> Vec<u8> {
    Vec::new()
}

/// The runtime always finds the entry point of the program in the list.
fn start_unneeded(_list: &[u8]) -> bool {
    false
}

fn start_is_empty(list: &[u8]) -> bool {
    list.is_empty()
}

fn start_protection() -> u64 {
    PAGE_USER | virtual_mem::page_nx_flag()
}

fn attach(list: &mut Vec<u8>, module: u64, target: u64) {
    push_start(list, module, target, TLS_CALLBACK);
}

fn require_success(list: &mut Vec<u8>) {
    let kind = list.len() - START_RECORD / 3;
    list[kind..].copy_from_slice(&DLL_MAIN.to_le_bytes());
}

fn finish_start(list: &mut Vec<u8>, entry: u64) {
    push_start(list, 0, entry, START_END);
}

fn require_plugin_success(list: &mut Vec<u8>, _base: u64) {
    require_success(list);
}

fn finish_plugin(list: &mut Vec<u8>, base: u64) {
    push_start(list, base, 0, START_END);
}

/// What the runtime calls after it loaded a library, and its protection. The
/// runtime of a program for x64 is the one for x64, which calls machine code.
fn plugin_start(list: Vec<u8>) -> (Vec<u8>, u64) {
    if crate::syscall::windows::host::present() {
        (amd64::code(&list), amd64::protection())
    } else {
        (list, start_protection())
    }
}

/// Whether the loader put x86 code there: the stubs of missing imports, or what
/// starts a library of the current process.
pub(crate) fn is_loader_code(page: u64) -> bool {
    let start = page.checked_sub(PLUGIN_TEMPLATE + 0x10_0000).is_some_and(|at| {
        at % PLUGIN_STRIDE == 0 && at / PLUGIN_STRIDE < crate::syscall::windows::MAX_WXE_DYNAMIC_MODULES64 as u64
    });
    (page == WXE_IMPORT_STUB_ADDR || start) && virtual_mem::is_page_mapped(VirtAddr::new(page))
}

mod amd64 {
    #![allow(dead_code)] // the start of a program walks the list
    use super::{DLL_MAIN, PAGE_USER, START_END, START_RECORD, Vec};
    include!("start_x86.rs");

    pub(super) fn protection() -> u64 {
        start_protection()
    }

    pub(super) fn code(list: &[u8]) -> Vec<u8> {
        let mut code = begin_start();
        for record in list.chunks_exact(START_RECORD) {
            let word = |at: usize| record[at..at + 8].iter().rev().fold(0, |value, &byte| value << 8 | u64::from(byte));
            let (base, function, kind) = (word(0), word(8), word(16));
            if kind == START_END {
                finish_plugin(&mut code, base);
                break;
            }
            attach(&mut code, base, function);
            if kind == DLL_MAIN {
                require_plugin_success(&mut code, base);
            }
        }
        code
    }
}
