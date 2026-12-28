//! Random byte helpers for cryptographic and security-sensitive kernel code.

/// Fill `buf` with the best entropy the kernel can provide.
pub fn fill_random(buf: &mut [u8]) {
    let mut filled = fill_from_rng(buf);
    if filled < buf.len() {
        let mut state = counter_entropy();
        state ^= crate::arch::hal::timer_current_ticks() as u64;
        state ^= buf.len() as u64;
        while filled < buf.len() {
            state = xorshift64(state);
            let bytes = state.to_ne_bytes();
            let chunk = (buf.len() - filled).min(8);
            buf[filled..filled + chunk].copy_from_slice(&bytes[..chunk]);
            filled += chunk;
        }
    }
}

/// Return the number of bytes sourced from a hardware or paravirtual RNG.
/// Key generation must fail closed if this is less than the requested size.
pub fn fill_from_rng(buf: &mut [u8]) -> usize {
    let mut filled = 0usize;
    #[cfg(target_arch = "aarch64")] { filled = crate::arch::arm64::entropy::fill(buf); }
    #[cfg(target_arch = "x86_64")]
    {
        filled = crate::drivers::virtio::rng::fill_random(buf);
    }

    if filled < buf.len() && has_hw_rng() {
        for chunk in buf[filled..].chunks_mut(8) {
            let Some(word) = (0..10).find_map(|_| hw_random_u64()) else {
                break;
            };
            chunk.copy_from_slice(&word.to_ne_bytes()[..chunk.len()]);
            filled += chunk.len();
        }
    }

    filled
}

#[inline]
fn has_hw_rng() -> bool {
    #[cfg(target_arch = "x86_64")]
    {
        crate::arch::x86::cpuid::features().rdrand
    }
    #[cfg(target_arch = "aarch64")]
    {
        crate::arch::arm64::cpu_features::HAS_RNG.load(core::sync::atomic::Ordering::Relaxed)
    }
}

#[inline]
pub(crate) fn hw_random_u64() -> Option<u64> {
    #[cfg(target_arch = "x86_64")]
    {
        let val: u64;
        let ok: u8;
        unsafe {
            core::arch::asm!(
                "rdrand {val}",
                "setc {ok}",
                val = out(reg) val,
                ok = out(reg_byte) ok,
            );
        }
        if ok != 0 {
            Some(val)
        } else {
            None
        }
    }
    #[cfg(target_arch = "aarch64")]
    {
        let val: u64;
        unsafe {
            core::arch::asm!("mrs {}, s3_3_c2_c4_0", out(reg) val, options(nomem, nostack));
        }
        if val != 0 {
            Some(val)
        } else {
            None
        }
    }
}

#[inline]
fn counter_entropy() -> u64 {
    #[cfg(target_arch = "x86_64")]
    {
        let lo: u32;
        let hi: u32;
        unsafe {
            core::arch::asm!("rdtsc", out("eax") lo, out("edx") hi, options(nomem, nostack));
        }
        ((hi as u64) << 32) | lo as u64
    }
    #[cfg(target_arch = "aarch64")]
    {
        let cnt: u64;
        unsafe {
            core::arch::asm!("mrs {}, cntvct_el0", out(reg) cnt, options(nomem, nostack));
        }
        cnt
    }
}

#[inline]
fn xorshift64(mut x: u64) -> u64 {
    if x == 0 {
        x = 0x1234_5678_9ABC_DEF0;
    }
    x ^= x << 13;
    x ^= x >> 7;
    x ^= x << 17;
    x
}
