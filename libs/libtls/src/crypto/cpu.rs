//! Which instructions of the processor the ciphers may use. Asked once,
//! CPUID leaves a virtual machine every time.

use core::arch::x86_64::{__cpuid, __cpuid_count};
use core::sync::atomic::{AtomicU8, Ordering};

const KNOWN: u8 = 1;
const AES: u8 = 2;
const AVX2: u8 = 4;
static FOUND: AtomicU8 = AtomicU8::new(0);

// Newer compilers call CPUID safe.
#[allow(unused_unsafe)]
fn found() -> u8 {
    let known = FOUND.load(Ordering::Relaxed);
    if known != 0 {
        return known;
    }
    let (top, one) = unsafe { (__cpuid(0).eax, __cpuid(1).ecx) };
    let mut found = KNOWN;
    // PCLMULQDQ, SSSE3, SSE4.1 and AES
    let aes = 1 << 1 | 1 << 9 | 1 << 19 | 1 << 25;
    if one & aes == aes {
        found |= AES;
    }
    // AVX also needs the system to keep the wide registers.
    let avx = 1 << 27 | 1 << 28;
    if one & avx == avx && top >= 7 && unsafe { __cpuid_count(7, 0) }.ebx & 1 << 5 != 0 {
        let kept: u32;
        unsafe {
            core::arch::asm!("xgetbv", in("ecx") 0, out("eax") kept, out("edx") _,
                options(nomem, nostack, preserves_flags));
        }
        if kept & 6 == 6 {
            found |= AVX2;
        }
    }
    FOUND.store(found, Ordering::Relaxed);
    found
}

/// AES together with the carry-less multiplication for GCM.
pub(crate) fn aes() -> bool {
    found() & AES != 0
}

pub(crate) fn avx2() -> bool {
    found() & AVX2 != 0
}
