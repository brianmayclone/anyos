//! Architecture-specific operations for programs compiled with anyrc.
#[cfg(target_arch = "x86_64")]
pub mod x86_64 {
    pub struct CpuidResult {
        pub eax: u32,
        pub ebx: u32,
        pub ecx: u32,
        pub edx: u32,
    }

    /// Query one CPUID leaf and subleaf. The caller interprets supported leaves.
    pub fn __cpuid_count(leaf: u32, sub_leaf: u32) -> CpuidResult {
        let eax: u32;
        let ebx: u32;
        let ecx: u32;
        let edx: u32;
        // CPUID writes EBX. Copy it to a caller-saved register before restoring RBX.
        unsafe {
            asm!(
                "push rbx",
                "cpuid",
                "mov rsi, rbx",
                "pop rbx",
                inout("eax") leaf => eax,
                inout("ecx") sub_leaf => ecx,
                out("esi") ebx,
                out("edx") edx,
            );
        }
        CpuidResult { eax, ebx, ecx, edx }
    }
}
