//! Optional power registers can fault even when CPUID advertises the feature.
//! Both leaves keep the return address at RSP through the register access.
//! On #GP(0), IRET resumes at the failure return without writing the output.

core::arch::global_asm!(
    ".pushsection .text",
    ".global anyos_power_msr_read",
    "anyos_power_msr_read:",
    "mov ecx, edi",
    ".global anyos_power_msr_read_site",
    "anyos_power_msr_read_site:",
    "rdmsr",
    "shl rdx, 32",
    "or rax, rdx",
    "mov [rsi], rax",
    "mov eax, 1",
    "ret",
    ".global anyos_power_msr_write",
    "anyos_power_msr_write:",
    "mov ecx, edi",
    "mov eax, esi",
    "mov rdx, rsi",
    "shr rdx, 32",
    ".global anyos_power_msr_write_site",
    "anyos_power_msr_write_site:",
    "wrmsr",
    "mov eax, 1",
    "ret",
    ".global anyos_power_msr_unavailable",
    "anyos_power_msr_unavailable:",
    "xor eax, eax",
    "ret",
    ".popsection",
);

unsafe extern "sysv64" {
    fn anyos_power_msr_read(index: u32, result: *mut u64) -> u32;
    fn anyos_power_msr_write(index: u32, value: u64) -> u32;
    static anyos_power_msr_read_site: u8;
    static anyos_power_msr_write_site: u8;
    static anyos_power_msr_unavailable: u8;
}

#[inline]
pub(crate) fn recover(vector: u64, cs: u64, error: u64, rip: &mut u64) -> bool {
    if vector != 13 || cs != 0x08 || error != 0 {
        return false;
    }
    if *rip != core::ptr::addr_of!(anyos_power_msr_read_site) as u64
        && *rip != core::ptr::addr_of!(anyos_power_msr_write_site) as u64
    {
        return false;
    }
    *rip = core::ptr::addr_of!(anyos_power_msr_unavailable) as u64;
    true
}

/// # Safety
/// The IDT must be active and the register safe to read on this processor.
pub(crate) unsafe fn read(index: u32) -> Option<u64> {
    let mut value = 0;
    let ok = unsafe { anyos_power_msr_read(index, &mut value) };
    (ok != 0).then_some(value)
}

/// # Safety
/// The caller must validate the register and value before writing, with IDT active.
pub(in crate::arch::x86) unsafe fn write(index: u32, value: u64) -> bool {
    unsafe { anyos_power_msr_write(index, value) != 0 }
}
