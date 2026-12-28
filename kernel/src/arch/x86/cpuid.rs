//! CPUID feature detection for x86-64 processors.
//!
//! Queries CPU feature flags at boot time and stores the results in a global
//! `CpuFeatures` struct. Used to verify mandatory features (FPU, SSE, SSE2,
//! FXSR) and to log available optional features.

use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};

static DETECTED: AtomicBool = AtomicBool::new(false);
/// Set once at boot after detect(). Read by the idle loop for MONITOR/MWAIT.
pub static HAS_MWAIT: AtomicBool = AtomicBool::new(false);
/// Flushes many cache lines at the same time. See [`super::cache`].
pub static HAS_CLFLUSHOPT: AtomicBool = AtomicBool::new(false);
/// Set once at boot after enable_xsave(). Checked by the scheduler to choose
/// between XSAVE/XRSTOR (AVX-capable) and FXSAVE/FXRSTOR (legacy fallback).
pub static HAS_XSAVE: AtomicBool = AtomicBool::new(false);
static mut FEATURES: CpuFeatures = CpuFeatures::empty();
/// 12-byte vendor string from CPUID leaf 0 (e.g. "GenuineIntel"), null-padded to 16.
static mut CPU_VENDOR: [u8; 16] = [0; 16];
/// 48-byte brand string from CPUID leaves 0x80000002-4 (e.g. "QEMU Virtual CPU...").
static mut CPU_BRAND: [u8; 48] = [0; 48];

/// CPU feature flags detected via CPUID.
#[derive(Debug, Clone, Copy)]
pub struct CpuFeatures {
    // Leaf 1 EDX
    pub fpu: bool,
    pub fxsr: bool,
    pub sse: bool,
    pub sse2: bool,
    // Leaf 1 ECX
    pub sse3: bool,
    pub ssse3: bool,
    pub sse4_1: bool,
    pub sse4_2: bool,
    pub aes_ni: bool,
    pub avx: bool,
    pub xsave: bool,
    pub rdrand: bool,
    pub pcid: bool,
    pub mwait: bool,
    pub vmx: bool,
    // Extended leaf 0x80000001 EDX
    pub nx: bool,
    pub syscall: bool,
    // Extended leaf 0x80000001 ECX
    pub svm: bool,
    // Leaf 7 EBX
    pub avx2: bool,
    pub erms: bool,
    pub fsgsbase: bool,
    pub bmi1: bool,
    pub bmi2: bool,
    // Leaf 7 ECX
    pub rdpid: bool,
    // Leaf 7 EBX (supervisor-mode protection)
    pub smep: bool,
    /// Leaf 7 ECX bit 2: programs cannot read the addresses of kernel tables.
    pub umip: bool,
    /// Leaf 7 EBX bit 10: INVPCID instruction (targeted PCID invalidation).
    pub invpcid: bool,
    // Leaf 0xD: XSAVE area size (bytes) for all enabled components.
    // 0 if XSAVE is not supported.
    pub xsave_size: u32,
}

impl CpuFeatures {
    const fn empty() -> Self {
        CpuFeatures {
            fpu: false,
            fxsr: false,
            sse: false,
            sse2: false,
            sse3: false,
            ssse3: false,
            sse4_1: false,
            sse4_2: false,
            aes_ni: false,
            avx: false,
            xsave: false,
            rdrand: false,
            pcid: false,
            mwait: false,
            vmx: false,
            nx: false,
            syscall: false,
            svm: false,
            avx2: false,
            erms: false,
            fsgsbase: false,
            bmi1: false,
            bmi2: false,
            rdpid: false,
            smep: false,
            umip: false,
            invpcid: false,
            xsave_size: 0,
        }
    }
}

/// Execute CPUID instruction.
#[inline]
pub(crate) fn cpuid(leaf: u32, subleaf: u32) -> (u32, u32, u32, u32) {
    let info = core::arch::x86_64::__cpuid_count(leaf, subleaf);
    (info.eax, info.ebx, info.ecx, info.edx)
}

/// Detect CPU features via CPUID and store globally.
/// Panics if mandatory features (FPU, SSE, SSE2, FXSR) are missing.
pub fn detect() {
    let mut f = CpuFeatures::empty();

    // Leaf 0: vendor string (EBX-EDX-ECX = 12 bytes, e.g. "GenuineIntel")
    let (_max_leaf0, vbx, vcx, vdx) = cpuid(0, 0);
    unsafe {
        CPU_VENDOR[0..4].copy_from_slice(&vbx.to_le_bytes());
        CPU_VENDOR[4..8].copy_from_slice(&vdx.to_le_bytes());
        CPU_VENDOR[8..12].copy_from_slice(&vcx.to_le_bytes());
        // bytes 12..16 stay zero (null padding)
    }

    // Leaf 1: basic feature flags
    let (_eax, _ebx, ecx, edx) = cpuid(1, 0);
    f.fpu = edx & (1 << 0) != 0;
    f.fxsr = edx & (1 << 24) != 0;
    f.sse = edx & (1 << 25) != 0;
    f.sse2 = edx & (1 << 26) != 0;

    f.sse3 = ecx & (1 << 0) != 0;
    f.ssse3 = ecx & (1 << 9) != 0;
    f.sse4_1 = ecx & (1 << 19) != 0;
    f.sse4_2 = ecx & (1 << 20) != 0;
    f.aes_ni = ecx & (1 << 25) != 0;
    f.avx = ecx & (1 << 28) != 0;
    f.xsave = ecx & (1 << 26) != 0;
    f.rdrand = ecx & (1 << 30) != 0;
    f.pcid = ecx & (1 << 17) != 0;
    f.mwait = ecx & (1 << 3) != 0;
    f.vmx = ecx & (1 << 5) != 0;

    // Extended leaf 0x80000001: NX, SYSCALL, SVM
    let max_ext = cpuid(0x80000000, 0).0;
    if max_ext >= 0x80000001 {
        let (_eax, _ebx, ecx_ext, edx) = cpuid(0x80000001, 0);
        f.nx = edx & (1 << 20) != 0;
        f.syscall = edx & (1 << 11) != 0;
        f.svm = ecx_ext & (1 << 2) != 0;
    }

    // Extended leaves 0x80000002-4: brand string (3 × 16 = 48 bytes)
    if max_ext >= 0x80000004 {
        unsafe {
            for i in 0u32..3 {
                let (a, b, c, d) = cpuid(0x80000002 + i, 0);
                let off = (i as usize) * 16;
                CPU_BRAND[off..off + 4].copy_from_slice(&a.to_le_bytes());
                CPU_BRAND[off + 4..off + 8].copy_from_slice(&b.to_le_bytes());
                CPU_BRAND[off + 8..off + 12].copy_from_slice(&c.to_le_bytes());
                CPU_BRAND[off + 12..off + 16].copy_from_slice(&d.to_le_bytes());
            }
        }
    }

    // Leaf 7 subleaf 0: structured extended features
    let max_leaf = cpuid(0, 0).0;
    if max_leaf >= 7 {
        let (_eax, ebx, ecx, _edx) = cpuid(7, 0);
        f.fsgsbase = ebx & (1 << 0) != 0;
        f.bmi1 = ebx & (1 << 3) != 0;
        f.smep = ebx & (1 << 7) != 0;
        f.invpcid = ebx & (1 << 10) != 0;
        f.avx2 = ebx & (1 << 5) != 0;
        f.bmi2 = ebx & (1 << 8) != 0;
        f.erms = ebx & (1 << 9) != 0;
        HAS_CLFLUSHOPT.store(ebx & (1 << 23) != 0, Ordering::Relaxed);
        f.umip = ecx & (1 << 2) != 0;
        f.rdpid = ecx & (1 << 22) != 0;
    }

    // Leaf 0xD subleaf 0: XSAVE area size for all XCR0-enabled components
    if f.xsave && max_leaf >= 0xD {
        let (_eax, ebx, ecx, _edx) = cpuid(0xD, 0);
        // ECX = maximum size for all supported components (including supervisor)
        // EBX = size for currently enabled components in XCR0
        // Before enable_xsave() sets XCR0, EBX may only reflect x87+SSE (576).
        // Use ECX (max possible) so the buffer is large enough after XCR0 is set.
        f.xsave_size = ecx;
    }

    // Store and mark detected
    unsafe {
        FEATURES = f;
    }
    DETECTED.store(true, Ordering::Release);
    HAS_MWAIT.store(f.mwait, Ordering::Release);

    // Log vendor and brand
    let vendor_str = unsafe {
        let len = CPU_VENDOR.iter().position(|&b| b == 0).unwrap_or(16);
        core::str::from_utf8_unchecked(&CPU_VENDOR[..len])
    };
    let brand_str = unsafe {
        let len = CPU_BRAND.iter().position(|&b| b == 0).unwrap_or(48);
        core::str::from_utf8_unchecked(&CPU_BRAND[..len])
    };
    crate::serial_verbose_println!("  CPU: {} / {}", vendor_str, brand_str);

    // Log results
    crate::serial_verbose_println!("[OK] CPUID features detected:");
    crate::serial_verbose_println!(
        "  FPU={} SSE={} SSE2={} FXSR={}",
        f.fpu,
        f.sse,
        f.sse2,
        f.fxsr
    );
    crate::serial_verbose_println!(
        "  SSE3={} SSSE3={} SSE4.1={} SSE4.2={}",
        f.sse3,
        f.ssse3,
        f.sse4_1,
        f.sse4_2
    );
    crate::serial_verbose_println!(
        "  AVX={} AVX2={} AES-NI={} XSAVE={}",
        f.avx,
        f.avx2,
        f.aes_ni,
        f.xsave
    );
    crate::serial_verbose_println!(
        "  NX={} SYSCALL={} PCID={} RDRAND={} MWAIT={}",
        f.nx,
        f.syscall,
        f.pcid,
        f.rdrand,
        f.mwait
    );
    crate::serial_verbose_println!(
        "  ERMS={} FSGSBASE={} BMI1={} BMI2={} SMEP={}",
        f.erms,
        f.fsgsbase,
        f.bmi1,
        f.bmi2,
        f.smep
    );
    crate::serial_verbose_println!("  VMX(VT-x)={} SVM(AMD-V)={}", f.vmx, f.svm);

    // Assert mandatory features for x86_64
    assert!(f.fpu, "CPU lacks FPU support (mandatory for x86_64)");
    assert!(f.fxsr, "CPU lacks FXSR support (mandatory for x86_64)");
    assert!(f.sse, "CPU lacks SSE support (mandatory for x86_64)");
    assert!(f.sse2, "CPU lacks SSE2 support (mandatory for x86_64)");
}

/// Features in the words of Linux, for programs that read /proc/cpuinfo.
/// Vector extensions only count once the kernel saves their registers.
pub fn linux_flags(out: &mut impl core::fmt::Write) {
    const LEAF1_EDX: [&str; 32] = [
        "fpu", "vme", "de", "pse", "tsc", "msr", "pae", "mce", "cx8", "apic", "", "sep", "mtrr", "pge", "mca", "cmov",
        "pat", "pse36", "pn", "clflush", "", "dts", "acpi", "mmx", "fxsr", "sse", "sse2", "ss", "ht", "tm", "ia64", "pbe",
    ];
    const LEAF1_ECX: [&str; 32] = [
        "pni", "pclmulqdq", "dtes64", "monitor", "ds_cpl", "vmx", "smx", "est", "tm2", "ssse3", "cid", "sdbg", "fma",
        "cx16", "xtpr", "pdcm", "", "pcid", "dca", "sse4_1", "sse4_2", "x2apic", "movbe", "popcnt",
        "tsc_deadline_timer", "aes", "xsave", "", "avx", "f16c", "rdrand", "hypervisor",
    ];
    const LEAF7_EBX: [&str; 32] = [
        "fsgsbase", "tsc_adjust", "", "bmi1", "hle", "avx2", "", "smep", "bmi2", "erms", "invpcid", "rtm", "", "", "",
        "", "", "", "rdseed", "adx", "smap", "", "", "clflushopt", "clwb", "", "", "", "", "sha_ni", "", "",
    ];
    let (_, _, ecx, edx) = cpuid(1, 0);
    let ebx7 = if cpuid(0, 0).0 >= 7 { cpuid(7, 0).1 } else { 0 };
    let (ext_ecx, ext_edx) = if cpuid(0x8000_0000, 0).0 >= 0x8000_0001 {
        let (_, _, c, d) = cpuid(0x8000_0001, 0);
        (c, d)
    } else {
        (0, 0)
    };
    // OSXSAVE is set and XCR0 covers the upper halves of the registers.
    let avx = ecx & (1 << 27) != 0 && unsafe { core::arch::x86_64::_xgetbv(0) } & 6 == 6;
    for (names, bits) in [(&LEAF1_EDX, edx), (&LEAF1_ECX, ecx), (&LEAF7_EBX, ebx7)] {
        for (i, name) in names.iter().enumerate() {
            let vector = matches!(*name, "avx" | "avx2" | "fma" | "f16c");
            if bits & (1 << i) != 0 && !name.is_empty() && (avx || !vector) {
                let _ = write!(out, " {}", name);
            }
        }
    }
    for (name, set) in [
        ("syscall", ext_edx & (1 << 11) != 0), ("nx", ext_edx & (1 << 20) != 0),
        ("rdtscp", ext_edx & (1 << 27) != 0), ("lm", ext_edx & (1 << 29) != 0),
        ("lahf_lm", ext_ecx & 1 != 0), ("svm", ext_ecx & (1 << 2) != 0),
        ("abm", ext_ecx & (1 << 5) != 0), ("sse4a", ext_ecx & (1 << 6) != 0),
    ] {
        if set {
            let _ = write!(out, " {}", name);
        }
    }
}

/// Get the detected CPU features. Panics if `detect()` has not been called.
pub fn features() -> CpuFeatures {
    assert!(DETECTED.load(Ordering::Acquire), "CPUID not yet detected");
    unsafe { FEATURES }
}

/// 12-byte vendor string from CPUID leaf 0, null-padded to 16 bytes.
pub fn vendor() -> &'static [u8; 16] {
    unsafe { &CPU_VENDOR }
}

/// 48-byte brand string from CPUID leaves 0x80000002-4.
pub fn brand() -> &'static [u8; 48] {
    unsafe { &CPU_BRAND }
}

/// Try to get the TSC frequency from hypervisor CPUID leaves.
///
/// Hypervisors expose the TSC frequency via synthetic CPUID leaves:
/// - **VirtualBox**: leaf 0x40000010, EAX = TSC freq in kHz
/// - **VMware**: leaf 0x40000010, EAX = TSC freq in kHz
/// - **Hyper-V**: leaf 0x40000003, EAX = TSC freq in Hz (10 MHz units)
/// - **CPUID leaf 0x15**: standard Intel TSC/crystal ratio (QEMU, bare metal)
///
/// Returns `Some(hz)` if a valid frequency was found, `None` otherwise.
pub fn hypervisor_tsc_hz() -> Option<u64> {
    // Check if a hypervisor is present (CPUID.1:ECX bit 31)
    let (_, _, ecx1, _) = cpuid(1, 0);
    let hypervisor_present = ecx1 & (1 << 31) != 0;

    if hypervisor_present {
        // Read hypervisor vendor string from leaf 0x40000000
        let (max_hv_leaf, hbx, hcx, hdx) = cpuid(0x40000000, 0);
        let mut hv_vendor = [0u8; 12];
        hv_vendor[0..4].copy_from_slice(&hbx.to_le_bytes());
        hv_vendor[4..8].copy_from_slice(&hcx.to_le_bytes());
        hv_vendor[8..12].copy_from_slice(&hdx.to_le_bytes());

        let hv_str = core::str::from_utf8(&hv_vendor).unwrap_or("???");
        crate::serial_verbose_println!(
            "  Hypervisor: \"{}\" (max leaf {:#x})",
            hv_str,
            max_hv_leaf
        );

        // VirtualBox: leaf 0x40000010 → EAX = TSC freq in kHz
        if &hv_vendor == b"VBoxVBoxVBox" && max_hv_leaf >= 0x40000010 {
            let (tsc_khz, apic_khz, _, _) = cpuid(0x40000010, 0);
            if tsc_khz > 0 {
                crate::serial_verbose_println!(
                    "  VBox CPUID: TSC={}kHz, APIC={}kHz",
                    tsc_khz,
                    apic_khz
                );
                return Some(tsc_khz as u64 * 1000);
            }
        }

        // VMware: leaf 0x40000010 → EAX = TSC freq in kHz
        if &hv_vendor == b"VMwareVMware" && max_hv_leaf >= 0x40000010 {
            let (tsc_khz, _, _, _) = cpuid(0x40000010, 0);
            if tsc_khz > 0 {
                crate::serial_verbose_println!("  VMware CPUID: TSC={}kHz", tsc_khz);
                return Some(tsc_khz as u64 * 1000);
            }
        }

        // Hyper-V / Microsoft Hv: leaf 0x40000003 → EAX = TSC freq in Hz
        if &hv_vendor == b"Microsoft Hv" && max_hv_leaf >= 0x40000003 {
            let (tsc_hz, _, _, _) = cpuid(0x40000003, 0);
            if tsc_hz > 0 {
                crate::serial_verbose_println!("  Hyper-V CPUID: TSC={}Hz", tsc_hz);
                return Some(tsc_hz as u64);
            }
        }

        // KVM: leaf 0x40000010 → EAX = kHz (KVM also supports this leaf)
        if &hv_vendor[0..4] == b"KVMK" && max_hv_leaf >= 0x40000010 {
            let (tsc_khz, _, _, _) = cpuid(0x40000010, 0);
            if tsc_khz > 0 {
                crate::serial_verbose_println!("  KVM CPUID: TSC={}kHz", tsc_khz);
                return Some(tsc_khz as u64 * 1000);
            }
        }
    }

    // Standard CPUID leaf 0x15: TSC / Core Crystal Clock ratio
    // Available on newer Intel CPUs and some QEMU configurations.
    let max_leaf = cpuid(0, 0).0;
    if max_leaf >= 0x15 {
        let (denom, numer, crystal_hz, _) = cpuid(0x15, 0);
        if denom > 0 && numer > 0 && crystal_hz > 0 {
            let tsc_hz = crystal_hz as u64 * numer as u64 / denom as u64;
            crate::serial_verbose_println!(
                "  CPUID 0x15: crystal={}Hz, ratio={}/{}, TSC={}Hz",
                crystal_hz,
                numer,
                denom,
                tsc_hz
            );
            return Some(tsc_hz);
        }
    }

    None
}

/// Enable SMEP (Supervisor Mode Execution Prevention) if the CPU supports it.
///
/// Sets CR4 bit 20. After this, any attempt by ring-0 code to execute
/// instructions at a user-mode (non-canonical, < 0x8000_0000_0000) virtual
/// address raises a #PF, preventing privilege-escalation exploits that hijack
/// ring-0 control flow by redirecting it to user-space shellcode.
///
/// Safe to call from both BSP and AP initialization paths.
pub fn enable_smep() {
    if !features().smep {
        return;
    }
    unsafe {
        let cr4: u64;
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nostack, nomem, preserves_flags));
        core::arch::asm!("mov cr4, {}", in(reg) cr4 | (1u64 << 20), options(nostack, nomem, preserves_flags));
    }
    crate::serial_verbose_println!("  SMEP enabled (CR4.SMEP=1)");
}

/// Enable UMIP if the CPU has it, see `umip`.
pub fn enable_umip() {
    if !features().umip {
        return;
    }
    unsafe {
        let cr4: u64;
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nostack, nomem, preserves_flags));
        core::arch::asm!("mov cr4, {}", in(reg) cr4 | (1u64 << 11), options(nostack, nomem, preserves_flags));
    }
    crate::serial_verbose_println!("  UMIP enabled (CR4.UMIP=1)");
}

/// Enable CR0.WP (Write Protect, bit 16).
///
/// With WP=0 ring-0 writes ignore the R/W bit of page table entries. Copy-on-
/// write fork depends on the kernel faulting when it writes to a write-
/// protected user page (e.g. `read(2)` filling a COW buffer) — without WP the
/// write would silently land in the frame still shared with the other process.
///
/// Safe to call from both BSP and AP initialization paths.
pub fn enable_write_protect() {
    unsafe {
        let cr0: u64;
        core::arch::asm!("mov {}, cr0", out(reg) cr0, options(nostack, nomem, preserves_flags));
        core::arch::asm!("mov cr0, {}", in(reg) cr0 | (1u64 << 16), options(nostack, nomem, preserves_flags));
    }
    crate::serial_verbose_println!("  Write protect enabled (CR0.WP=1)");
}

/// Enable XSAVE/XRSTOR and set XCR0 to enable x87 + SSE + AVX state.
///
/// Keep the OS-enabled component mask in lockstep with the standard
/// (non-compacted) FxState layout, independently of firmware XCR0. CPUID
/// 0xD:0 ECX is the *maximum* area including components we never enable.
pub const USER_XSTATE_MASK: u32 = 0b111;
/// The mask registers and upper halves of AVX-512, as well as ZMM16 to ZMM31.
pub const AVX512_XSTATE_MASK: u32 = 0xe0;

/// What programs may use, the same on all CPUs. [`enable_xsave`] sets it.
static XSTATE: AtomicU32 = AtomicU32::new(USER_XSTATE_MASK);
/// Where AVX-512 ends, 0 without it. Intel and AMD place its parts differently.
static AVX512_END: AtomicU32 = AtomicU32::new(0);
/// XSAVEOPT leaves out what did not change since it was loaded.
pub static HAS_XSAVEOPT: AtomicBool = AtomicBool::new(false);

#[inline]
pub fn user_xstate_mask() -> u32 {
    XSTATE.load(Ordering::Relaxed)
}

/// Bytes of the register state that hold something.
pub fn user_xstate_size() -> usize {
    AVX512_END.load(Ordering::Relaxed).max(832) as usize
}

/// The end of the AVX-512 state if all of its parts fit into the buffer, one
/// behind the other.
fn avx512_end() -> Option<u32> {
    if cpuid(7, 0).1 & 1 << 16 == 0 || cpuid(0xd, 0).0 & AVX512_XSTATE_MASK != AVX512_XSTATE_MASK {
        return None;
    }
    let mut end = 832;
    for (part, size) in [(5, 64), (6, 512), (7, 1024)] {
        let (len, at, flags, _) = cpuid(0xd, part);
        if len != size || at < end || flags & 1 != 0 {
            return None;
        }
        end = at + len;
    }
    (end as usize <= crate::task::thread::FPU_STATE_SIZE).then_some(end)
}

pub fn enable_xsave() -> bool {
    let (_, _, features, _) = cpuid(1, 0);
    let required = (1 << 26) | (1 << 28); // XSAVE + AVX
    if features & required != required || cpuid(0, 0).0 < 0xd
        || cpuid(0xd, 0).0 & USER_XSTATE_MASK != USER_XSTATE_MASK {
        return false;
    }
    let (len, offset, flags, _) = cpuid(0xd, 2);
    if flags & 1 != 0 || offset != 576 || len != 256
        || (offset + len) as usize > crate::task::thread::FPU_STATE_SIZE {
        return false;
    }
    // The first CPU decides. The others have to offer the same.
    let first = !HAS_XSAVE.load(Ordering::Acquire);
    let avx512 = avx512_end();
    if first {
        if let Some(end) = avx512 {
            AVX512_END.store(end, Ordering::Relaxed);
            XSTATE.store(USER_XSTATE_MASK | AVX512_XSTATE_MASK, Ordering::Relaxed);
        }
    } else if user_xstate_mask() & AVX512_XSTATE_MASK != 0
        && avx512 != Some(AVX512_END.load(Ordering::Relaxed))
    {
        return false;
    }
    let saves_changes = cpuid(0xd, 1).0 & 1 != 0;
    if first || !saves_changes {
        HAS_XSAVEOPT.store(saves_changes, Ordering::Relaxed);
    }
    unsafe {
        let cr4: u64;
        core::arch::asm!("mov {}, cr4", out(reg) cr4, options(nostack, nomem, preserves_flags));
        core::arch::asm!("mov cr4, {}", in(reg) cr4 | (1u64 << 18), options(nostack, nomem, preserves_flags));
        core::arch::asm!(
            "xsetbv",
            in("ecx") 0u32,
            in("eax") user_xstate_mask(),
            in("edx") 0u32,
            options(nostack, nomem, preserves_flags),
        );
    }
    HAS_XSAVE.store(true, Ordering::Release);
    true
}
