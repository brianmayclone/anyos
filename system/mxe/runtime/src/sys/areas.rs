//! The calls for memory, with a record of the last ones if messages are
//! wanted. A report of a crash names those that had to do with its address.
use libc::{c_int, c_void, off_t, size_t};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};

const ROOM: usize = 1 << 16;
/// Kind and thread, address, length, rights and flags, the three last callers.
static LAST: [[AtomicUsize; 7]; ROOM] = [const { [const { AtomicUsize::new(0) }; 7] }; ROOM];
static NEXT: AtomicUsize = AtomicUsize::new(0);
const KINDS: [&str; 5] = ["", "mmap", "munmap", "mprotect", "madvise"];

fn note(kind: usize, at: usize, len: usize, how: usize) {
    if !crate::debug() {
        return;
    }
    let entry = &LAST[NEXT.fetch_add(1, Relaxed) % ROOM];
    let from = crate::arm64::callers();
    let thread = unsafe { libc::gettid() } as usize;
    for (slot, value) in entry.iter().zip([kind | thread << 8, at, len, how, from[0], from[1], from[2]]) {
        slot.store(value, Relaxed);
    }
}
/// The recorded calls that touched this address, oldest first.
pub fn about(address: usize) -> String {
    let next = NEXT.load(Relaxed);
    let mut text = String::new();
    for i in next.saturating_sub(ROOM)..next {
        let [kind, at, len, how, from @ ..] = [0, 1, 2, 3, 4, 5, 6].map(|n| LAST[i % ROOM][n].load(Relaxed));
        if at <= address && address - at < len {
            text += &format!("mxe:   {} of {len:#x} bytes at {at:#x} by thread {}: {how:#x}\n", KINDS[(kind & 0xff).min(4)], kind >> 8);
            for from in from.into_iter().take_while(|from: &usize| *from != 0) {
                text += &format!("mxe:     called from {}\n", crate::arm64::place(from));
            }
        }
    }
    text
}

pub unsafe fn mmap(at: *mut c_void, len: size_t, prot: c_int, flags: c_int, fd: c_int, offset: off_t) -> *mut c_void {
    let p = libc::mmap(at, len, prot, flags, fd, offset);
    if p != libc::MAP_FAILED {
        note(1, p as usize, len, prot as usize | (flags as usize) << 4);
    }
    p
}
pub unsafe fn munmap(at: *mut c_void, len: size_t) -> c_int {
    note(2, at as usize, len, 0);
    libc::munmap(at, len)
}
pub unsafe fn mprotect(at: *mut c_void, len: size_t, prot: c_int) -> c_int {
    note(3, at as usize, len, prot as usize);
    libc::mprotect(at, len, prot)
}
pub unsafe fn madvise(at: *mut c_void, len: size_t, advice: c_int) -> c_int {
    note(4, at as usize, len, advice as usize);
    libc::madvise(at, len, advice)
}
