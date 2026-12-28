// Machine code that calls the initializers of libraries, for x86-64. A part
// of tls.rs. It runs in user mode before the entry point of the program.

/// Win64 shadow space and alignment
#[inline(always)]
fn begin_start() -> Vec<u8> {
    alloc::vec![0x48, 0x83, 0xec, 0x28]
}

/// Nothing to call, so the program can start at its own entry point.
#[inline(always)]
fn start_unneeded(startup: &[u8]) -> bool {
    startup.len() == 4
}

#[inline(always)]
fn start_is_empty(startup: &[u8]) -> bool {
    startup.len() == 4
}

#[inline(always)]
fn start_protection() -> u64 {
    PAGE_USER
}

// Win64 (module, DLL_PROCESS_ATTACH, NULL). All calls run in user mode.
fn attach(startup: &mut Vec<u8>, module: u64, target: u64) {
    startup.extend_from_slice(&[0x48, 0xb9]);
    startup.extend_from_slice(&module.to_le_bytes());
    startup.extend_from_slice(&[0xba, 1, 0, 0, 0, 0x45, 0x31, 0xc0, 0x48, 0xb8]);
    startup.extend_from_slice(&target.to_le_bytes());
    startup.extend_from_slice(&[0xff, 0xd0]);
}

/// A false DllMain return aborts startup with STATUS_DLL_INIT_FAILED.
#[inline(always)]
fn require_success(startup: &mut Vec<u8>) {
    startup.extend_from_slice(&[
        0x85, 0xc0, 0x75, 0x11, // test eax,eax; jnz next
        0x45, 0x31, 0xd2, 0xba, 0x42, 0x01, 0x00, 0xc0, // handle=0, status
        0xb8, 1, 0, 0, 0, 0x0f, 0x05, 0x0f, 0x0b, // NtTerminateProcess; ud2
    ]);
}

/// Go on with the program.
#[inline(always)]
fn finish_start(startup: &mut Vec<u8>, entry: u64) {
    startup.extend_from_slice(&[0x48, 0x83, 0xc4, 0x28, 0x48, 0xb8]);
    startup.extend_from_slice(&entry.to_le_bytes());
    startup.extend_from_slice(&[0xff, 0xe0]);
}

/// On failure notify WXE and return NULL to the caller.
#[inline(always)]
fn require_plugin_success(code: &mut Vec<u8>, base: u64) {
    code.extend_from_slice(&[0x85, 0xc0, 0x75, 0x18, 0x49, 0xba]);
    code.extend_from_slice(&base.to_le_bytes());
    code.extend_from_slice(&[
        0x31, 0xd2, // xor edx,edx
        0xb8, 0x79, 0x02, 0, 0, 0x0f, 0x05, 0x48, 0x83, 0xc4, 0x28, 0xc3,
    ]);
}

/// What the runtime calls after it loaded a library, and its protection.
#[inline(always)]
fn plugin_start(code: Vec<u8>) -> (Vec<u8>, u64) {
    (code, start_protection())
}

/// From now on, new threads call the library too: mov r10,base; mov edx,1.
#[inline(always)]
fn finish_plugin(code: &mut Vec<u8>, base: u64) {
    code.extend_from_slice(&[0x49, 0xba]);
    code.extend_from_slice(&base.to_le_bytes());
    code.extend_from_slice(&[0xba, 1, 0, 0, 0, 0xb8, 0x79, 0x02, 0, 0, 0x0f, 0x05]);
    code.extend_from_slice(&[0x48, 0x83, 0xc4, 0x28, 0x48, 0xb8]);
    code.extend_from_slice(&base.to_le_bytes());
    code.push(0xc3);
}
