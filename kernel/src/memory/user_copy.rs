//! Copies from and to memory of a program that another of its threads can
//! unmap at any time. A page fault that nothing else resolves ends the copy
//! instead of the program.

#[cfg(target_arch = "aarch64")]
include!("user_copy/arm64.rs");
#[cfg(target_arch = "x86_64")]
include!("user_copy/x86.rs");

extern "C" {
    fn user_copy(to: *mut u8, from: *const u8, n: usize) -> u32;
    fn user_copy_end();
}

/// Copy `n` bytes. False if a page was missing or closed on the way, what
/// `to` holds is open then.
///
/// # Safety
/// The side of the kernel is valid for `n` bytes, the other side lies in the
/// lower half. The areas do not overlap.
pub unsafe fn copy(to: *mut u8, from: *const u8, n: usize) -> bool {
    user_copy(to, from, n) == 0
}

/// Where the kernel continues after a page fault at `rip` for `addr`, if that
/// was a copy from or to a program.
pub fn after_fault(rip: u64, addr: u64) -> Option<u64> {
    let end = user_copy_end as usize as u64;
    (addr < 1 << 47 && (user_copy as usize as u64..end).contains(&rip)).then_some(end)
}

/// KUnit hook: every length up to the string instructions, and copies whose
/// other side has no page. Returns the first length that went wrong.
#[cfg(feature = "kunit")]
pub fn kunit_check() -> Option<usize> {
    const NOTHING: usize = 0x7000_0000_0000;
    let fresh: alloc::vec::Vec<u8> = (0..700).map(|i| (i * 7 + i / 256) as u8).collect();
    (0..=600).find(|&n| {
        let mut to = alloc::vec![0xA5u8; 702];
        let done = unsafe { copy(to.as_mut_ptr().add(1), fresh.as_ptr().add(3), n) };
        let right = done && to[1..=n] == fresh[3..n + 3] && to[0] == 0xA5 && to[n + 1] == 0xA5;
        let missing = n != 0 && unsafe {
            copy(to.as_mut_ptr(), NOTHING as *const u8, n) || copy(NOTHING as *mut u8, fresh.as_ptr(), n)
        };
        !right || missing
    })
}
