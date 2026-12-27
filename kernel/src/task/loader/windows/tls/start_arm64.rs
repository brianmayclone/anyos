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
