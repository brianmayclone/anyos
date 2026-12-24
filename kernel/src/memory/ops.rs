//! `memcpy`, `memmove` and `memset` of the kernel. They replace the versions
//! of the compiler library, which start up to three string instructions even
//! for a few bytes.
#[path = "../../../libs/stdlib/src/mem/small.rs"]
mod small;

use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

/// The processor announces fast byte strings (ERMS). Whole words until then.
static FAST_BYTES: AtomicBool = AtomicBool::new(false);

pub fn init() {
    let fast = crate::arch::x86::cpuid::cpuid(0, 0).0 >= 7
        && crate::arch::x86::cpuid::cpuid(7, 0).1 & 1 << 9 != 0;
    FAST_BYTES.store(fast, Relaxed);
}

#[no_mangle]
pub unsafe extern "C" fn memcpy(to: *mut u8, from: *const u8, n: usize) -> *mut u8 {
    if n <= small::MOST {
        small::copy(to, from, n);
    } else if n <= small::STEPS {
        small::copy_forward(to, from, n);
    } else {
        small::copy_long(to, from, n, FAST_BYTES.load(Relaxed));
    }
    to
}

#[no_mangle]
pub unsafe extern "C" fn memmove(to: *mut u8, from: *const u8, n: usize) -> *mut u8 {
    if n <= small::MOST {
        small::copy(to, from, n);
    } else if (to as usize).wrapping_sub(from as usize) >= n {
        // `to` is below or behind everything that is read.
        return memcpy(to, from, n);
    } else {
        backward(to, from, n);
    }
    to
}

/// `to` lies within what is read: start at the end.
#[inline(always)]
unsafe fn backward(to: *mut u8, from: *const u8, mut n: usize) {
    while n > small::MOST {
        n -= small::MOST;
        small::copy(to.add(n), from.add(n), small::MOST);
    }
    small::copy(to, from, n);
}

#[no_mangle]
pub unsafe extern "C" fn memset(to: *mut u8, byte: i32, n: usize) -> *mut u8 {
    if n <= small::MOST {
        small::fill(to, byte as u8, n);
    } else {
        small::fill_long(to, byte as u8, n, FAST_BYTES.load(Relaxed));
    }
    to
}

/// KUnit hook: every way against copying byte by byte, with both kinds of
/// long copies. Returns the first length that went wrong.
#[cfg(feature = "kunit")]
pub fn kunit_check() -> Option<usize> {
    const SIZE: usize = 1200;
    let was = FAST_BYTES.load(Relaxed);
    let mut wrong = None;
    let fresh: alloc::vec::Vec<u8> = (0..SIZE).map(|i| (i * 7 + i / 256) as u8).collect();
    for fast in [false, was] {
        FAST_BYTES.store(fast, Relaxed);
        for n in (0..140).chain([255, 256, 257, 300, 511, 700]) {
            for (to, from) in [(0, 400), (3, 5), (5, 3), (9, 9), (100, 0), (0, 100), (17, 1), (1, 17), (8, 0)] {
                let mut data = fresh.clone();
                let base = data.as_mut_ptr();
                unsafe { memmove(base.add(to), base.add(from), core::hint::black_box(n)) };
                let right = (0..SIZE).all(|i| {
                    data[i] == if (to..to + n).contains(&i) { fresh[i - to + from] } else { fresh[i] }
                });
                unsafe { memset(base.add(to), 0xA5, core::hint::black_box(n)) };
                let filled = (0..SIZE).all(|i| !(to..to + n).contains(&i) || data[i] == 0xA5)
                    && (to == 0 || data[to - 1] == fresh[to - 1]);
                if !(right && filled) && wrong.is_none() {
                    wrong = Some(n);
                }
            }
        }
    }
    FAST_BYTES.store(was, Relaxed);
    wrong
}
