// SPDX-License-Identifier: MIT
//! What a display driver learns about a monitor, on the host. The monitor is made up.
extern crate alloc;
mod sync {
    pub mod spinlock {
        pub struct Spinlock<T>(std::sync::Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self {
                Self(std::sync::Mutex::new(value))
            }
            pub fn lock(&self) -> std::sync::MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}
mod adapter {
    /// Adapters of the tests have small numbers.
    pub fn own(handle: u64) -> Option<()> {
        (handle < 100).then_some(())
    }
}
#[path = "../../../drivers/nt/wddm/edid_modes.rs"]
mod edid_modes;
#[path = "../../../drivers/nt/wddm/monitor_modes.rs"]
mod monitor_modes;
use monitor_modes::{connected, end, gone, query};

const EMPTY: u32 = 0x401e_034b;
const NO_MORE: u32 = 0x401e_034c;
const NO_MONITOR: u32 = 0xc01e_0338;
const BAD_MODES: u32 = 0xc01e_0321;

macro_rules! call {
    (@slot $a:expr) => { u64 };
    ($table:expr, $i:expr $(, $a:expr)*) => {{
        let f: unsafe extern "win64" fn($(call!(@slot $a)),*) -> u32 =
            unsafe { std::mem::transmute(($table as *const u64).add($i).read()) };
        unsafe { f($($a as u64),*) }
    }};
}
fn word(at: u64, offset: u64) -> u32 {
    unsafe { ((at + offset) as *const u32).read() }
}
fn write(at: u64, offset: u64, value: u32) {
    unsafe { ((at + offset) as *mut u32).write(value) }
}
fn table(version: u32) -> u64 {
    let mut out = std::ptr::null();
    assert_eq!(unsafe { query(version, &mut out) }, 0);
    assert_eq!(word(out as u64, 0), version);
    out as u64
}
fn timing(khz: u32, width: u32, blank: u32, height: u32, lines: u32) -> [u8; 18] {
    let mut t = [0; 18];
    t[..2].copy_from_slice(&((khz / 10) as u16).to_le_bytes());
    (t[2], t[3], t[4]) = (width as u8, blank as u8, (width >> 8 << 4 | blank >> 8) as u8);
    (t[5], t[6], t[7]) = (height as u8, lines as u8, (height >> 8 << 4 | lines >> 8) as u8);
    t[17] = 0x18;
    t
}
/// 2560x1440 at 60 Hz first, 10 bits for each colour, 48 to 144 Hz, and 1920x1080 in an extension
fn monitor() -> Vec<u8> {
    let mut b = vec![0u8; 256];
    b[..8].copy_from_slice(&[0, 255, 255, 255, 255, 255, 255, 0]);
    (b[18], b[19], b[20]) = (1, 4, 0xb5);
    (b[35], b[36]) = (0x21, 0x08);
    b[38..54].fill(1);
    (b[38], b[39]) = (0x81, 0x80); // 1280x1024 at 60 Hz
    (b[40], b[41]) = (0x81, 0x8f); // and at 75 Hz, which is not in the table
    b[54..72].copy_from_slice(&timing(241_500, 2560, 160, 1440, 41));
    b[72..83].copy_from_slice(&[0, 0, 0, 0xfd, 0, 48, 144, 30, 222, 60, 0]);
    b[90..95].copy_from_slice(&[0, 0, 0, 0xfc, 0]);
    b[126] = 1;
    (b[128], b[129], b[130]) = (2, 3, 4);
    b[132..150].copy_from_slice(&timing(148_500, 1920, 280, 1080, 45));
    let mut interlaced = timing(74_250, 1920, 280, 540, 22);
    interlaced[17] |= 0x80;
    b[150..168].copy_from_slice(&interlaced);
    b
}
fn modes(interface: u64, adapter: u64, output: u32) -> (u64, u64) {
    let (mut set, mut list) = (0u64, 0u64);
    assert_eq!(call!(interface, 1, adapter, output, &raw mut set, &raw mut list), 0);
    (set, list)
}
/// Every mode of a list, the way a driver walks through it: width, height, preference
fn walk(set: u64, list: u64) -> Vec<(u32, u32, u32)> {
    let (mut all, mut mode, mut number) = (Vec::new(), 0u64, 0u64);
    let mut status = call!(list, 2, set, &raw mut mode);
    while status == 0 {
        all.push((word(mode, 20), word(mode, 24), word(mode, 88)));
        let now = mode;
        status = call!(list, 3, set, now, &raw mut mode);
        assert_eq!(call!(list, 6, set, now), 0);
    }
    assert_eq!((status, mode), (if all.is_empty() { EMPTY } else { NO_MORE }, 0));
    assert_eq!(call!(list, 0, set, &raw mut number), 0);
    assert_eq!(number as usize, all.len());
    all
}

#[test]
fn a_driver_learns_what_the_monitor_can_show() {
    connected(1, 7, &monitor());
    let interface = table(2);
    let (set, list) = modes(interface, 1, 7);
    let sizes = [(2560, 1440, 1), (1920, 1080, 2), (640, 480, 2), (800, 600, 2), (1024, 768, 2), (1280, 1024, 2)];
    assert_eq!(walk(set, list), sizes);
    let mut best = 0u64;
    assert_eq!(call!(list, 1, set, &raw mut best), 0);
    // Standard, whole size, visible size
    assert_eq!([8, 12, 16, 20, 24].map(|at| word(best, at)), [255, 2720, 1481, 2560, 1440]);
    assert_eq!([28, 32, 36, 40].map(|at| word(best, at)), [241_500_000, 2720 * 1481, 241_500_000, 2720]);
    // Clock, order of lines, colours with 10 bits, origin and preference
    assert_eq!([48, 52, 56, 64].map(|at| word(best, at)), [241_500_000, 0, 1, 2]);
    assert_eq!([68, 72, 76, 80, 84, 88].map(|at| word(best, at)), [10, 10, 10, 0, 2, 1]);
    assert_eq!(call!(interface, 2, 1, set), 0);
    assert_eq!(call!(interface, 2, 1, set), BAD_MODES, "given back twice");
    end(1);
}

#[test]
fn descriptor_and_limits_are_readable() {
    let text = monitor();
    connected(2, 7, &text);
    let interface = table(1);
    let (mut set, mut list, mut entry, mut number) = (0u64, 0u64, 0u64, 0u64);
    assert_eq!(call!(interface, 4, 2, 7, &raw mut set, &raw mut list), 0);
    assert_eq!(call!(list, 0, set, &raw mut number), 0);
    assert_eq!(number, 2);
    assert_eq!(call!(list, 1, set, &raw mut entry), 0);
    assert_eq!([word(entry, 4), word(entry, 8), word(entry, 24)], [1, 128, 2]);
    let data = unsafe { std::slice::from_raw_parts(((entry + 16) as *const *const u8).read(), 128) };
    assert_eq!(data, &text[..128]);
    assert_eq!(call!(list, 2, set, entry, &raw mut entry), 0);
    assert_eq!(call!(list, 2, set, entry, &raw mut entry), NO_MORE);
    assert_eq!(call!(interface, 3, 2, 7, &raw mut set, &raw mut list), 0);
    assert_eq!(call!(list, 1, set, &raw mut entry), 0);
    let limits = [4, 12, 20, 28].map(|at| (word(entry, at), word(entry, at + 4)));
    assert_eq!(limits, [(48, 1), (144, 1), (30_000, 1), (222_000, 1)]);
    assert_eq!([word(entry, 36), word(entry, 40)], [2, 600_000_000]);
    assert_eq!(call!(list, 3, set, entry), 0);
    assert_eq!(call!(list, 2, set, entry, &raw mut entry), EMPTY);
    end(2);
}

#[test]
fn a_silent_monitor_gets_common_sizes_and_a_free_output_none() {
    connected(3, 7, &[]);
    let interface = table(2);
    let (set, list) = modes(interface, 3, 7);
    let all = walk(set, list);
    assert!(all.contains(&(1024, 768, 1)) && all.contains(&(1600, 1200, 2)) && !all.contains(&(1920, 1080, 2)));
    let (mut other, mut table, mut number) = (0u64, 0u64, 9u64);
    assert_eq!(call!(interface, 1, 3, 8, &raw mut other, &raw mut table), NO_MONITOR);
    assert_eq!(call!(interface, 1, 300, 7, &raw mut other, &raw mut table), 0xc01e_0002);
    assert_eq!(call!(interface, 1, 3, 7, 0, 0), 0xc000_000d);
    assert_eq!(call!(interface, 5, 3, 7, &raw mut number, &raw mut table), 0xc000_0225);
    assert_eq!(number as u32, 0);
    assert_eq!(call!(interface, 4, 3, 7, &raw mut other, &raw mut table), 0);
    assert_eq!(call!(table, 1, other, &raw mut number), EMPTY);
    end(3);
    assert_eq!(call!(list, 0, set, &raw mut number), BAD_MODES);
}

#[test]
fn a_monitor_of_zeros_counts_as_a_silent_one() {
    connected(6, 7, &[0; 128]);
    let (set, list) = modes(table(2), 6, 7);
    let all = walk(set, list);
    assert!(all.len() > 5 && all.contains(&(1024, 768, 1)));
    end(6);
}

#[test]
fn lists_stay_readable_after_the_monitor_is_gone() {
    connected(4, 7, &monitor());
    let interface = table(2);
    let (set, list) = modes(interface, 4, 7);
    connected(4, 7, &monitor());
    assert_eq!(modes(interface, 4, 7).0, set, "the same monitor is the same list");
    gone(4, Some(7));
    let (mut other, mut table) = (0u64, 0u64);
    assert_eq!(call!(interface, 1, 4, 7, &raw mut other, &raw mut table), NO_MONITOR);
    assert_eq!(call!(interface, 2, 4, set), 0);
    assert_eq!(walk(set, list).len(), 6);
    assert_eq!(call!(interface, 2, 4, set), 0);
    assert_eq!(call!(list, 0, set, &raw mut other), BAD_MODES);
}

#[test]
fn a_driver_may_add_a_mode_once() {
    connected(5, 7, &monitor());
    let interface = table(2);
    let (set, list) = modes(interface, 5, 7);
    let (mut new, mut best) = (0u64, 0u64);
    assert_eq!(call!(list, 4, set, &raw mut new), 0);
    assert_eq!(call!(list, 5, set, new), 0xc01e_0322, "without a size");
    for (at, value) in [(20, 3000), (24, 2000), (88, 1)] {
        write(new, at, value);
    }
    assert_eq!(call!(list, 5, set, new), 0);
    assert_eq!(call!(list, 1, set, &raw mut best), 0);
    assert_eq!((best, word(best, 0)), (new, 6));
    assert_eq!(walk(set, list).iter().filter(|m| m.2 == 1).count(), 1);
    assert_eq!(call!(list, 4, set, &raw mut new), 0);
    for (at, value) in [(20, 3000), (24, 2000)] {
        write(new, at, value);
    }
    assert_eq!(call!(list, 5, set, new), 0xc01e_0314);
    assert_eq!(call!(list, 6, set, new), 0);
    end(5);
}

#[test]
fn damaged_text_does_not_stop_the_kernel() {
    let mut seed = 1u32;
    for _ in 0..20_000 {
        let mut text = monitor();
        for _ in 0..40 {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            text[(seed >> 8) as usize % 256] = (seed >> 24) as u8;
        }
        assert!(!edid_modes::modes(&text).is_empty());
        edid_modes::range(&text);
    }
}
