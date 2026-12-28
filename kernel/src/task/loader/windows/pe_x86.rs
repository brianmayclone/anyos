// What the loader does differently on x86-64, a part of windows.rs.

const IMAGE_FILE_MACHINE_NATIVE: u16 = 0x8664;

const IMPORT_STUB_SIZE: usize = 17;

static IMPORT_STUBS: [u8; IMPORT_STUB_SIZE * IMPORT_STUB_COUNT] = {
    let code: [u8; IMPORT_STUB_SIZE] = [
        0x4C, 0x8B, 0x14, 0x24, // mov r10, [rsp] (return address)
        0xBA, 0, 0, 0, 0, // mov edx, slot
        0xB8, 0xFF, 0x02, 0, 0, // mov eax, WXE_PRIV_UNRESOLVED_STUB
        0x0F, 0x05, // syscall returns zero
        0xC3, // ret
    ];
    let mut page = [0; IMPORT_STUB_SIZE * IMPORT_STUB_COUNT];
    let mut i = 0;
    while i < page.len() {
        page[i] = if i % IMPORT_STUB_SIZE == 5 {
            (i / IMPORT_STUB_SIZE) as u8
        } else {
            code[i % IMPORT_STUB_SIZE]
        };
        i += 1;
    }
    page
};

const PROCESSOR_ARCHITECTURE: &str = "PROCESSOR_ARCHITECTURE=AMD64";

/// Every program of this function is one for x64, see wow64_environment.
#[inline(always)]
fn name_own_processor(_: &mut [String], _: &PeImageInfo) {}

/// A start value for addresses, different at each start.
#[inline(always)]
fn seed() -> u64 {
    unsafe { core::arch::x86_64::_rdtsc() }
}

fn copy_to_user_pd(pd_phys: PhysAddr, dst: u64, src: &[u8]) {
    if src.is_empty() {
        return;
    }
    unsafe {
        let saved_flags: u64;
        core::arch::asm!("pushfq; pop {}", out(reg) saved_flags, options(nomem));
        core::arch::asm!("cli", options(nostack));
        let old_pt = virtual_mem::current_cr3();
        core::arch::asm!("mov cr3, {}", in(reg) pd_phys.as_u64());

        core::ptr::copy_nonoverlapping(src.as_ptr(), dst as *mut u8, src.len());

        core::arch::asm!("mov cr3, {}", in(reg) old_pt);
        core::arch::asm!("push {}; popfq", in(reg) saved_flags);
    }
}
