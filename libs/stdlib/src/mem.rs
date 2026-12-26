//! Compiler runtime entry points. Do not call slice fill/copy here as LLVM
//! can lower them back to these symbols. Win32 and SysV x86-64 ABIs both
//! require DF to be clear on entry and exit.

// The path also holds when a test includes this file.
#[path = "mem/small.rs"]
mod small;

/// Whether the processor announces fast byte strings (ERMS). Asked once.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
fn fast_bytes() -> bool {
    use core::sync::atomic::{AtomicU8, Ordering::Relaxed};
    static KNOWN: AtomicU8 = AtomicU8::new(0);
    #[cold]
    fn ask() -> u8 {
        #[allow(unused_unsafe)]
        let erms = unsafe {
            use core::arch::x86_64::__cpuid_count;
            __cpuid_count(0, 0).eax >= 7 && __cpuid_count(7, 0).ebx & 1 << 9 != 0
        };
        let answer = 1 + erms as u8;
        KNOWN.store(answer, Relaxed);
        answer
    }
    match KNOWN.load(Relaxed) {
        0 => ask() == 2,
        known => known == 2,
    }
}

// Forward overlap is valid for memmove. Avoid invoking the memcpy
// symbol for it, since compilers can assume its operands are disjoint.
#[inline(always)]
unsafe fn copy_forward(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    if n <= small::MOST {
        small::copy(dest, src, n);
    } else if n <= small::STEPS {
        small::copy_forward(dest, src, n);
    } else {
        #[cfg(target_arch = "x86_64")]
        small::copy_long(dest, src, n, fast_bytes());
        #[cfg(not(target_arch = "x86_64"))]
        for i in 0..n {
            let byte = src
                .add(i)
                .cast::<core::mem::MaybeUninit<u8>>()
                .read_volatile();
            dest.add(i)
                .cast::<core::mem::MaybeUninit<u8>>()
                .write_volatile(byte);
        }
    }
    dest
}

#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "C" fn memcpy(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    copy_forward(dest, src, n)
}

#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "C" fn memmove(dest: *mut u8, src: *const u8, n: usize) -> *mut u8 {
    let dst = dest as usize;
    let from = src as usize;
    if n <= small::MOST {
        small::copy(dest, src, n);
        return dest;
    }
    if dst == from {
        return dest;
    }
    if dst < from || dst - from >= n {
        return copy_forward(dest, src, n);
    }
    let mut i = n;
    // Load before each store, even for one-byte overlaps. Keep DF clear
    // across asynchronous interrupts and allow uninitialised padding.
    #[cfg(target_arch = "x86_64")]
    while i >= 8 {
        i -= 8;
        let word = src
            .add(i)
            .cast::<core::mem::MaybeUninit<u64>>()
            .read_unaligned();
        dest.add(i)
            .cast::<core::mem::MaybeUninit<u64>>()
            .write_unaligned(word);
    }
    while i != 0 {
        i -= 1;
        let byte = src
            .add(i)
            .cast::<core::mem::MaybeUninit<u8>>()
            .read_volatile();
        dest.add(i)
            .cast::<core::mem::MaybeUninit<u8>>()
            .write_volatile(byte);
    }
    dest
}

#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "C" fn memset(dest: *mut u8, value: i32, n: usize) -> *mut u8 {
    let byte = value as u8;
    if n <= small::MOST {
        small::fill(dest, byte, n);
        return dest;
    }
    #[cfg(target_arch = "x86_64")]
    small::fill_long(dest, byte, n, fast_bytes());
    #[cfg(not(target_arch = "x86_64"))]
    for i in 0..n {
        dest.add(i).write_volatile(byte);
    }
    dest
}

#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "C" fn memcmp(left: *const u8, right: *const u8, n: usize) -> i32 {
    let mut i = 0;
    #[cfg(target_arch = "x86_64")]
    while n - i >= 8 {
        let a = left.add(i).cast::<u64>().read_unaligned();
        let b = right.add(i).cast::<u64>().read_unaligned();
        if a != b {
            let shift = (a ^ b).trailing_zeros() & !7;
            return (a >> shift) as u8 as i32 - (b >> shift) as u8 as i32;
        }
        i += 8;
    }
    while i < n {
        let a = *left.add(i);
        let b = *right.add(i);
        if a != b {
            return a as i32 - b as i32;
        }
        i += 1;
    }
    0
}

#[cfg_attr(not(test), no_mangle)]
pub unsafe extern "C" fn bcmp(left: *const u8, right: *const u8, n: usize) -> i32 {
    memcmp(left, right, n)
}
