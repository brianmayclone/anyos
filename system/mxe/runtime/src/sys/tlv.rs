//! Thread-local variables of Mach-O images.
//!
//! The compiler calls the function pointer in a descriptor with the
//! descriptor in RDI (x86-64) or X0 (ARM64). The function returns the
//! address in RAX or X0 respectively, preserving the remaining registers.
use super::pthread;
use crate::dyld::Loaded;
use libmacho::Section;
use std::arch::global_asm;
use std::sync::Mutex;

struct Template {
    start: usize,
    size: usize,
}
static TEMPLATES: Mutex<Vec<Template>> = Mutex::new(Vec::new());

/// Reserved slots of the thread data, one per image with such variables.
const FIRST_SLOT: usize = 96;
const SLOTS: usize = 160;

#[cfg(target_arch = "x86_64")]
global_asm!(
    ".globl mxe_tlv_get",
    "mxe_tlv_get:",
    "mov rax, [rdi + 8]",
    "mov rax, gs:[rax * 8]",
    "test rax, rax",
    "jz 2f",
    "add rax, [rdi + 16]",
    "ret",
    "2:",
    "push rbp",
    "mov rbp, rsp",
    "push rdi", "push rsi", "push rdx", "push rcx",
    "push r8", "push r9", "push r10", "push r11",
    "sub rsp, 256",
    "and rsp, -16",
    "movups [rsp], xmm0", "movups [rsp + 16], xmm1", "movups [rsp + 32], xmm2",
    "movups [rsp + 48], xmm3", "movups [rsp + 64], xmm4", "movups [rsp + 80], xmm5",
    "movups [rsp + 96], xmm6", "movups [rsp + 112], xmm7", "movups [rsp + 128], xmm8",
    "movups [rsp + 144], xmm9", "movups [rsp + 160], xmm10", "movups [rsp + 176], xmm11",
    "movups [rsp + 192], xmm12", "movups [rsp + 208], xmm13", "movups [rsp + 224], xmm14",
    "movups [rsp + 240], xmm15",
    "mov rdi, [rdi + 8]",
    "call {allocate}",
    "movups xmm0, [rsp]", "movups xmm1, [rsp + 16]", "movups xmm2, [rsp + 32]",
    "movups xmm3, [rsp + 48]", "movups xmm4, [rsp + 64]", "movups xmm5, [rsp + 80]",
    "movups xmm6, [rsp + 96]", "movups xmm7, [rsp + 112]", "movups xmm8, [rsp + 128]",
    "movups xmm9, [rsp + 144]", "movups xmm10, [rsp + 160]", "movups xmm11, [rsp + 176]",
    "movups xmm12, [rsp + 192]", "movups xmm13, [rsp + 208]", "movups xmm14, [rsp + 224]",
    "movups xmm15, [rsp + 240]",
    "lea rsp, [rbp - 64]",
    "pop r11", "pop r10", "pop r9", "pop r8",
    "pop rcx", "pop rdx", "pop rsi", "pop rdi",
    "pop rbp",
    "add rax, [rdi + 16]",
    "ret",
    allocate = sym allocate,
);
// Darwin's TLV calling convention preserves even the argument registers.
// The Linux helper can clobber X1-X18 and the high halves of V8-V15.
#[cfg(target_arch = "aarch64")]
global_asm!(
    ".text",
    ".p2align 2",
    ".globl mxe_tlv_get",
    "mxe_tlv_get:",
    "stp x29, x30, [sp, #-16]!",
    "mov x29, sp",
    "sub sp, sp, #656",
    "stp x1, x2, [sp]", "stp x3, x4, [sp, #16]",
    "stp x5, x6, [sp, #32]", "stp x7, x8, [sp, #48]",
    "stp x9, x10, [sp, #64]", "stp x11, x12, [sp, #80]",
    "stp x13, x14, [sp, #96]", "stp x15, x16, [sp, #112]",
    "stp x17, x18, [sp, #128]",
    "stp q0, q1, [sp, #144]", "stp q2, q3, [sp, #176]",
    "stp q4, q5, [sp, #208]", "stp q6, q7, [sp, #240]",
    "stp q8, q9, [sp, #272]", "stp q10, q11, [sp, #304]",
    "stp q12, q13, [sp, #336]", "stp q14, q15, [sp, #368]",
    "stp q16, q17, [sp, #400]", "stp q18, q19, [sp, #432]",
    "stp q20, q21, [sp, #464]", "stp q22, q23, [sp, #496]",
    "stp q24, q25, [sp, #528]", "stp q26, q27, [sp, #560]",
    "stp q28, q29, [sp, #592]", "stp q30, q31, [sp, #624]",
    "bl {resolve}",
    "ldp q0, q1, [sp, #144]", "ldp q2, q3, [sp, #176]",
    "ldp q4, q5, [sp, #208]", "ldp q6, q7, [sp, #240]",
    "ldp q8, q9, [sp, #272]", "ldp q10, q11, [sp, #304]",
    "ldp q12, q13, [sp, #336]", "ldp q14, q15, [sp, #368]",
    "ldp q16, q17, [sp, #400]", "ldp q18, q19, [sp, #432]",
    "ldp q20, q21, [sp, #464]", "ldp q22, q23, [sp, #496]",
    "ldp q24, q25, [sp, #528]", "ldp q26, q27, [sp, #560]",
    "ldp q28, q29, [sp, #592]", "ldp q30, q31, [sp, #624]",
    "ldp x1, x2, [sp]", "ldp x3, x4, [sp, #16]",
    "ldp x5, x6, [sp, #32]", "ldp x7, x8, [sp, #48]",
    "ldp x9, x10, [sp, #64]", "ldp x11, x12, [sp, #80]",
    "ldp x13, x14, [sp, #96]", "ldp x15, x16, [sp, #112]",
    "ldp x17, x18, [sp, #128]",
    "mov sp, x29",
    "ldp x29, x30, [sp], #16",
    "ret",
    resolve = sym resolve,
);

#[cfg(target_arch = "aarch64")]
unsafe extern "C" fn resolve(descriptor: *const usize) -> usize {
    let slot = *descriptor.add(1);
    let offset = *descriptor.add(2);
    let block = match pthread::slot(slot) {
        0 => allocate(slot),
        block => block,
    };
    block.wrapping_add(offset)
}

extern "C" {
    pub fn mxe_tlv_get();
}

/// First use of an image's variables in this thread.
unsafe extern "C" fn allocate(slot: usize) -> usize {
    let (start, size) = {
        let templates = TEMPLATES.lock().unwrap();
        let t = &templates[slot - FIRST_SLOT];
        (t.start, t.size)
    };
    let mut block = std::ptr::null_mut();
    if libc::posix_memalign(&mut block, 64, size.max(1)) != 0 {
        crate::fail(format_args!("out of memory"));
    }
    std::ptr::copy_nonoverlapping(start as *const u8, block as *mut u8, size);
    pthread::set_slot(slot, block as usize);
    block as usize
}

/// Frees the blocks of a finished thread.
pub unsafe fn release() {
    for slot in FIRST_SLOT..FIRST_SLOT + SLOTS {
        libc::free(pthread::slot(slot) as *mut _);
        pthread::set_slot(slot, 0);
    }
}

/// Finds the variables from translated code, which has no use for the function above.
pub unsafe extern "C" fn mxe_tlv_allocate(slot: usize) -> usize {
    allocate(slot)
}

pub fn register(loaded: &Loaded, get: usize) -> Result<(), String> {
    let of = |kinds: &[u32]| {
        let v: Vec<_> = loaded.image.sections.iter().filter(|s| s.size != 0 && kinds.contains(&s.kind())).collect();
        v
    };
    let descriptors = of(&[Section::TLV_DESCRIPTORS]);
    if descriptors.is_empty() {
        return Ok(());
    }
    let data = of(&[Section::TLV_REGULAR, Section::TLV_ZEROFILL]);
    let start = data.iter().map(|s| s.addr).min().unwrap_or(0);
    let end = data.iter().map(|s| s.addr + s.size).max().unwrap_or(0);
    let mut templates = TEMPLATES.lock().unwrap();
    if templates.len() == SLOTS {
        return Err("too many libraries with thread-local variables".into());
    }
    let slot = FIRST_SLOT + templates.len();
    templates.push(Template { start: loaded.slide.wrapping_add(start as usize), size: (end - start) as usize });
    for s in descriptors {
        let at = loaded.slide.wrapping_add(s.addr as usize) as *mut usize;
        for i in 0..s.size as usize / 24 {
            unsafe {
                at.add(i * 3).write(get);
                at.add(i * 3 + 1).write(slot);
            }
        }
    }
    Ok(())
}
