// Short copies and fills without a string instruction, which needs some tens
// of cycles to start. The kernel includes this file too.
//
// Everything is loaded before anything is stored, so both directions of an
// overlap are fine. The accesses are unaligned and allow padding.
use core::mem::MaybeUninit;

/// Up to this length [`copy`] and [`fill`] do all the work.
pub const MOST: usize = 64;
/// Up to this length [`copy_forward`] works in steps of 32 bytes.
pub const STEPS: usize = 256;

#[inline(always)]
unsafe fn load<T: Copy>(from: *const u8, at: usize) -> MaybeUninit<T> {
    from.add(at).cast::<MaybeUninit<T>>().read_unaligned()
}

#[inline(always)]
unsafe fn store<T: Copy>(to: *mut u8, at: usize, value: MaybeUninit<T>) {
    to.add(at).cast::<MaybeUninit<T>>().write_unaligned(value)
}

/// Two accesses from both ends cover every length from one to two of them.
#[inline(always)]
unsafe fn ends<T: Copy>(to: *mut u8, from: *const u8, n: usize) {
    let size = core::mem::size_of::<T>();
    let (a, b) = (load::<T>(from, 0), load::<T>(from, n - size));
    store(to, 0, a);
    store(to, n - size, b);
}

/// Copy `n <= MOST` bytes, overlapping or not.
#[inline(always)]
pub unsafe fn copy(to: *mut u8, from: *const u8, n: usize) {
    if n >= 16 {
        if n > 32 {
            let (a, b) = (load::<[u64; 4]>(from, 0), load::<[u64; 4]>(from, n - 32));
            store(to, 0, a);
            store(to, n - 32, b);
        } else {
            ends::<[u64; 2]>(to, from, n);
        }
    } else if n >= 8 {
        ends::<u64>(to, from, n);
    } else if n >= 4 {
        ends::<u32>(to, from, n);
    } else if n >= 2 {
        ends::<u16>(to, from, n);
    } else if n == 1 {
        let byte = load::<u8>(from, 0);
        store(to, 0, byte);
    }
}

/// Copy `MOST < n <= STEPS` bytes. If the areas overlap, `to` is below `from`.
#[inline(always)]
pub unsafe fn copy_forward(to: *mut u8, from: *const u8, n: usize) {
    let end = load::<[u64; 4]>(from, n - 32);
    let mut at = 0;
    while at + 32 < n {
        let step = load::<[u64; 4]>(from, at);
        store(to, at, step);
        at += 32;
    }
    store(to, n - 32, end);
}

/// Copy more than `STEPS` bytes forward. Processors that announce fast byte
/// strings are best with `rep movsb`, the others need whole words.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub unsafe fn copy_long(to: *mut u8, from: *const u8, n: usize, fast_bytes: bool) {
    // Aligning the words writes ahead of the string instruction. That would
    // destroy what is still to be read when the areas are close.
    if fast_bytes || (from as usize).wrapping_sub(to as usize) < 16 {
        core::arch::asm!("rep movsb", inout("rcx") n => _, inout("rsi") from => _,
            inout("rdi") to => _, options(nostack, preserves_flags));
        return;
    }
    let (start, end) = (load::<u64>(from, 0), load::<u64>(from, n - 8));
    let skip = (to as usize).wrapping_neg() & 7;
    core::arch::asm!("rep movsq", inout("rcx") (n - skip) / 8 => _, inout("rsi") from.add(skip) => _,
        inout("rdi") to.add(skip) => _, options(nostack, preserves_flags));
    store(to, 0, start);
    store(to, n - 8, end);
}

/// Fill more than `MOST` bytes.
#[cfg(target_arch = "x86_64")]
#[inline(always)]
pub unsafe fn fill_long(to: *mut u8, byte: u8, n: usize, fast_bytes: bool) {
    if fast_bytes {
        core::arch::asm!("rep stosb", inout("rcx") n => _, in("al") byte,
            inout("rdi") to => _, options(nostack, preserves_flags));
        return;
    }
    let word = u64::from_ne_bytes([byte; 8]);
    store(to, 0, MaybeUninit::new(word));
    let skip = (to as usize).wrapping_neg() & 7;
    core::arch::asm!("rep stosq", inout("rcx") (n - skip) / 8 => _, in("rax") word,
        inout("rdi") to.add(skip) => _, options(nostack, preserves_flags));
    store(to, n - 8, MaybeUninit::new(word));
}

/// Fill `n <= MOST` bytes.
#[inline(always)]
pub unsafe fn fill(to: *mut u8, byte: u8, n: usize) {
    let word = MaybeUninit::new(u64::from_ne_bytes([byte; 8]));
    if n >= 8 {
        let mut at = 0;
        while at + 8 < n {
            store::<u64>(to, at, word);
            at += 8;
        }
        store::<u64>(to, n - 8, word);
    } else if n >= 4 {
        let half = MaybeUninit::new(u32::from_ne_bytes([byte; 4]));
        store::<u32>(to, 0, half);
        store::<u32>(to, n - 4, half);
    } else if n != 0 {
        let one = MaybeUninit::new(byte);
        store::<u8>(to, 0, one);
        store::<u8>(to, n / 2, one);
        store::<u8>(to, n - 1, one);
    }
}
