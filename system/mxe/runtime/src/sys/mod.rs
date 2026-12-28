//! C level of `libSystem`. Functions with the same meaning and layout on
//! both systems come from musl directly, see `symbols.rs`. These modules
//! hold the ones where constants or structures differ.
pub mod areas;
#[cfg(target_arch = "x86_64")]
pub mod commpage;
pub mod confine;
pub mod catalog;
pub mod certificates;
pub mod digest;
pub mod ending;
pub mod errno;
pub mod exception;
pub mod extra;
pub mod names;
pub mod fork;
pub mod fs;
pub mod given;
pub mod group;
pub mod image;
pub mod kqueue;
pub mod locale;
pub mod mach;
pub mod misc;
pub mod net;
pub mod pages;
pub mod pdf;
pub mod picture;
pub mod pixels;
pub mod place;
pub mod regex;
pub mod port;
pub mod proc;
pub mod pthread;
pub mod share;
pub mod signal;
pub mod stream;
pub mod sync;
pub mod sysctl;
pub mod time;
pub mod tlv;
pub mod tty;
pub mod watch;
pub mod zones;

/// Prepares the calling thread as the main thread.
pub fn init() {
    locale::init();
    misc::init();
    pthread::init_main();
}

/// Writes a field of a structure in the memory of the program.
pub unsafe fn put<T>(base: *mut u8, offset: usize, value: T) {
    (base.add(offset) as *mut T).write_unaligned(value)
}

pub unsafe fn get<T: Copy>(base: *const u8, offset: usize) -> T {
    (base.add(offset) as *const T).read_unaligned()
}

/// Translates single bits between two flag layouts.
pub fn bits(value: u32, table: &[(u32, u32)]) -> u32 {
    table.iter().filter(|(from, _)| value & from == *from).fold(0, |acc, (_, to)| acc | to)
}

pub fn bits_back(value: u32, table: &[(u32, u32)]) -> u32 {
    table.iter().filter(|(_, to)| value & to == *to).fold(0, |acc, (from, _)| acc | from)
}

// Part of musl, not declared by the libc crate.
extern "C" {
    pub fn strlcpy(to: *mut libc::c_char, from: *const libc::c_char, room: usize) -> usize;
    pub fn strlcat(to: *mut libc::c_char, from: *const libc::c_char, room: usize) -> usize;
}
