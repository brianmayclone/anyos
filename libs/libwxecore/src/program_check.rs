//! Says in plain words why a Windows program cannot start, before it is
//! tried. Reads only headers and trusts none of the sizes in the file.

pub const UNREADABLE: &str = "This program cannot be read. Check that the file still exists and that you may open it.";
const NO_PROGRAM: &str = "This file is not a Windows program, or it is damaged. Download it again.";
const INCOMPLETE: &str = "A part of this program is missing. The download was probably interrupted. Download it again.";
const OLD: &str = "This program is made for DOS or 16-bit Windows. Windows programs with 32 and 64 bits work here.";
const ARM: &str = "This program is made for Windows on ARM. Download the version for x64 or x86, often called \"64-bit\" or \"32-bit\".";
const OTHER_PROCESSOR: &str = "This program is made for another processor. Download the version for x64 or x86.";
const LIBRARY: &str = "This file is a part of a Windows program and cannot start by itself.";
const NO_APPLICATION: &str = "This program does not run on the desktop of Windows, but for example as a driver or before the start.";

fn word(data: &[u8], at: usize) -> u64 {
    data.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as u64)
}

fn long(data: &[u8], at: usize) -> u64 {
    word(data, at) | word(data, at + 2) << 16
}

/// `read` fills the buffer from a place in the file, or returns false. `size`
/// is that of the file.
pub fn problem(size: u64, mut read: impl FnMut(u64, &mut [u8]) -> bool) -> Option<&'static str> {
    let mut dos = [0; 64];
    if size == 0 {
        return Some(INCOMPLETE);
    }
    if size < 64 || !read(0, &mut dos) || dos[..2] != *b"MZ" {
        return Some(NO_PROGRAM);
    }
    let at = long(&dos, 0x3c);
    let mut head = [0; 24 + 70];
    // Programs of DOS have their own table where newer ones name their header.
    let newer = word(&dos, 0x18) >= 0x40 && at >= 64;
    if at + head.len() as u64 > size {
        return Some(if newer { INCOMPLETE } else { OLD });
    }
    if !read(at, &mut head) {
        return Some(UNREADABLE);
    }
    if head[..4] != *b"PE\0\0" {
        return Some(if matches!(&head[..2], b"NE" | b"LE" | b"LX") || !newer { OLD } else { NO_PROGRAM });
    }
    match word(&head, 4) {
        0x14c | 0x8664 => {}
        0xaa64 | 0xa641 | 0x1c0 | 0x1c2 | 0x1c4 => return Some(ARM),
        _ => return Some(OTHER_PROCESSOR),
    }
    if word(&head, 22) & 0x2000 != 0 {
        return Some(LIBRARY);
    }
    if !matches!(word(&head, 24 + 68), 2 | 3) {
        return Some(NO_APPLICATION);
    }
    // Each section names its place in the file.
    let table = at + 24 + word(&head, 20);
    for number in 0..word(&head, 6).min(96) {
        let mut section = [0; 40];
        let place = table + number * 40;
        if place + 40 > size {
            return Some(INCOMPLETE);
        }
        if !read(place, &mut section) {
            return Some(UNREADABLE);
        }
        let (bytes, start) = (long(&section, 16).min(long(&section, 8).max(1)), long(&section, 20));
        if start != 0 && long(&section, 16) != 0 && start + bytes > size {
            return Some(INCOMPLETE);
        }
    }
    // The signature stands behind everything else, also behind the packed
    // files of an installer.
    let entry = if word(&head, 24) == 0x20b { 112 } else { 96 } + 4 * 8;
    let mut signature = [0; 8];
    if entry + 8 <= word(&head, 20) && read(at + 24 + entry, &mut signature) {
        let (start, bytes) = (long(&signature, 0), long(&signature, 4));
        if start != 0 && start + bytes > size {
            return Some(INCOMPLETE);
        }
    }
    None
}
