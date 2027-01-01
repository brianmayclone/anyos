// SPDX-License-Identifier: MIT
//! Host tests of the runtime routines for Windows drivers (x86-64), called as
//! a driver calls them.
#[path = "../../../drivers/nt/rtl.rs"]
mod rtl;
use std::ptr::{null, null_mut};
/// Wrong addresses stop the driver in the kernel. Here nothing guards them.
mod context {
    pub fn moving<T>(_: *const u8, _: *const u8, _: usize, run: impl FnOnce() -> T) -> T {
        run()
    }
}

macro_rules! run {
    ($name:literal, ($($t:ty),*) $(-> $r:ty)?, $($a:expr),*) => {{
        let f: unsafe extern "win64" fn($($t),*) $(-> $r)? =
            unsafe { std::mem::transmute(rtl::find($name).expect($name)) };
        unsafe { f($($a),*) }
    }};
}
type P = *const u8;
type M = *mut u8;

#[repr(C)]
struct Map { bits: u32, words: *mut u32 }

#[test]
fn bit_maps() {
    let mut words = [0u32; 3];
    let map = Map { bits: 70, words: words.as_mut_ptr() };
    let m = &map as *const Map as P;
    run!("RtlSetBits", (P, u32, u32), m, 30, 4);
    run!("RtlSetBit", (P, u32), m, 69);
    run!("RtlSetBit", (P, u32), m, 70); // outside
    assert_eq!(words, [0xc000_0000, 3, 1 << 5]);
    assert_eq!(run!("RtlAreBitsClear", (P, u32, u32) -> u8, m, 34, 35), 1);
    assert_eq!(run!("RtlAreBitsClear", (P, u32, u32) -> u8, m, 34, 36), 0);
    assert_eq!(run!("RtlAreBitsClear", (P, u32, u32) -> u8, m, 68, 9), 0);
    let mut start = 0u32;
    assert_eq!(run!("RtlFindNextForwardRunClear", (P, u32, *mut u32) -> u32, m, 31, &mut start), 35);
    assert_eq!(start, 34);
    // Behind the hint is no room, so the search starts again.
    assert_eq!(run!("RtlFindClearBitsAndSet", (P, u32, u32) -> u32, m, 30, 50), 0);
    assert_eq!(run!("RtlFindClearBitsAndSet", (P, u32, u32) -> u32, m, 36, 0), u32::MAX);
    run!("RtlClearAllBits", (P), m);
    assert_eq!(words, [0; 3]);
}

#[test]
fn text() {
    let mut wide = [0u16; 4];
    let mut used = 0u32;
    let status = run!("RtlMultiByteToUnicodeN", (*mut u16, u32, *mut u32, P, u32) -> u32, wide.as_mut_ptr(), 8, &mut used, b"abcde".as_ptr(), 5);
    assert_eq!((status, used, wide), (0x8000_0005, 8, [97, 98, 99, 100]));
    let mut bytes = [0u8; 4];
    let source = [0x41u16, 0xe4, 0x20ac];
    run!("RtlUnicodeToMultiByteN", (M, u32, *mut u32, *const u16, u32) -> u32, bytes.as_mut_ptr(), 4, &mut used, source.as_ptr(), 6);
    assert_eq!((used, bytes), (3, [0x41, 0xe4, b'?', 0]));
    let mut number = 0u32;
    for (text, base, value) in [(" 0x1fz\0", 0, 31), ("-12\0", 0, 12u32.wrapping_neg()), ("77\0", 8, 63), ("\0", 0, 0)] {
        assert_eq!(run!("RtlCharToInteger", (P, u32, *mut u32) -> u32, text.as_ptr(), base, &mut number), 0);
        assert_eq!(number, value, "{text}");
    }
    let mut out = [b'a' as u16, 0, 9, 9];
    let more = [98u16, 99, 100, 0];
    let append = |out: &mut [u16; 4], n| run!("wcsncat_s", (*mut u16, usize, *const u16, usize) -> i32, out.as_mut_ptr(), 4, more.as_ptr(), n);
    assert_eq!((append(&mut out, 2), out), (0, [97, 98, 99, 0]));
    assert_eq!((append(&mut out, 1), out[0]), (34, 0));
    let mut out = [b'a' as u16, 0, 9, 9];
    assert_eq!((append(&mut out, usize::MAX), out), (0, [97, 98, 99, 0]));
}

#[test]
fn security() {
    let mut admins = [0u8; 16];
    run!("RtlInitializeSid", (M, P, u8) -> u32, admins.as_mut_ptr(), [0, 0, 0, 0, 0, 5].as_ptr(), 2);
    for (i, v) in [32u32, 544].into_iter().enumerate() {
        let part = run!("RtlSubAuthoritySid", (M, u32) -> *mut u32, admins.as_mut_ptr(), i as u32);
        unsafe { part.write_unaligned(v) };
    }
    let sid = admins.as_ptr();
    assert_eq!(run!("RtlLengthSid", (P) -> u32, sid), 16);
    let mut acl = [0u8; 40];
    let a = acl.as_mut_ptr();
    assert_eq!(run!("RtlCreateAcl", (M, u32, u32) -> u32, a, 40, 2), 0);
    let allow = |mask: u32| run!("RtlAddAccessAllowedAce", (M, u32, u32, P) -> u32, a, 2, mask, sid);
    assert_eq!((allow(0x1f_0000), allow(1)), (0, 0xc000_0099));
    let mut descriptor = [0u64; 5];
    let d = descriptor.as_mut_ptr() as M;
    assert_eq!(run!("RtlCreateSecurityDescriptor", (M, u32) -> u32, d, 1), 0);
    assert_eq!(run!("RtlSetDaclSecurityDescriptor", (M, u8, P, u8) -> u32, d, 1, a as P, 0), 0);
    let (mut flat, mut room) = ([0u8; 64], 10u32);
    let flatten = |flat: &mut [u8; 64], room: &mut u32| run!("RtlAbsoluteToSelfRelativeSD", (P, M, *mut u32) -> u32, d as P, flat.as_mut_ptr(), room);
    assert_eq!((flatten(&mut flat, &mut room), room), (0xc000_0023, 60));
    assert_eq!(flatten(&mut flat, &mut room), 0);
    assert_eq!(run!("RtlLengthSecurityDescriptor", (P) -> u32, flat.as_ptr()), 60);
    let (mut there, mut list, mut plain) = (0u8, null(), 9u8);
    run!("RtlGetDaclSecurityDescriptor", (P, M, *mut P, M) -> u32, flat.as_ptr(), &mut there, &mut list, &mut plain);
    assert_eq!((there, plain, unsafe { list.offset_from(flat.as_ptr()) }), (1, 0, 20));
    assert_eq!(flat[20..60], acl);
    assert_eq!(run!("RtlEqualSid", (P, P) -> u8, sid, flat[36..].as_ptr()), 1);
}

#[test]
fn ranges_beyond_four_gigabytes() {
    for (bytes, kind) in [(0x1000u64, 3u8), (0xffff_f000, 3), (1 << 32, 7), (32 << 30, 7), (1 << 50, 7)] {
        let mut entry = [0u8; 20];
        assert_eq!(run!("RtlCmEncodeMemIoResource", (M, u8, u64, u64) -> u32, entry.as_mut_ptr(), 3, bytes, 0x40_0000_0000), 0);
        let mut start = 0u64;
        assert_eq!(run!("RtlCmDecodeMemIoResource", (P, *mut u64) -> u64, entry.as_ptr(), &mut start), bytes);
        assert_eq!((entry[0], start), (kind, 0x40_0000_0000));
    }
    assert_eq!(rtl::range((1 << 40) + 1), None);
}

#[test]
fn wishes_beyond_four_gigabytes() {
    for (bytes, align, kind) in [(0x1000u64, 0x1000u64, 3u8), (32 << 30, 32 << 30, 7), (1 << 32, 1 << 20, 7)] {
        let mut entry = [0u8; 32];
        let status = run!("RtlIoEncodeMemIoResource", (M, u8, u64, u64, u64, u64) -> u32, entry.as_mut_ptr(), 3, bytes, align, 5, 9);
        let mut out = [0u64; 3];
        let [a, low, high] = out.each_mut().map(|p| p as *mut u64);
        let found = run!("RtlIoDecodeMemIoResource", (P, *mut u64, *mut u64, *mut u64) -> u64, entry.as_ptr(), a, low, high);
        assert_eq!((status, entry[1], found, out), (0, kind, bytes, [align, 5, 9]));
    }
}

unsafe extern "win64" fn order(_: M, a: P, b: P) -> u32 {
    let (a, b) = (a.cast::<u32>().read_unaligned(), b.cast::<u32>().read_unaligned());
    if a < b { 0 } else if a > b { 1 } else { 2 }
}
unsafe extern "win64" fn get_memory(_: M, bytes: u32) -> M {
    Box::leak(vec![0u64; bytes as usize / 8 + 1].into_boxed_slice()).as_mut_ptr().cast()
}
unsafe extern "win64" fn drop_memory(_: M, _: M) {}

#[test]
fn sorted_tables() {
    let mut table = [0u64; 9];
    let t = table.as_mut_ptr() as M;
    run!("RtlInitializeGenericTable", (M, u64, u64, u64, u64), t, order as *const () as u64, get_memory as *const () as u64, drop_memory as *const () as u64, 0);
    let insert = |v: u32| {
        let mut new = 9u8;
        let p = run!("RtlInsertElementGenericTable", (M, *const u32, u32, M) -> *mut u32, t, &v, 4, &mut new);
        assert_eq!(unsafe { p.read() }, v);
        new
    };
    assert_eq!([5, 1, 9, 5, 3].map(insert), [1, 1, 1, 0, 1]);
    let all = || {
        let (mut from, mut found) = (null_mut::<u8>(), Vec::new());
        loop {
            let p = run!("RtlEnumerateGenericTableWithoutSplaying", (M, *mut M) -> *mut u32, t, &mut from);
            if p.is_null() { return found; }
            found.push(unsafe { p.read() });
        }
    };
    assert_eq!(all(), [1, 3, 5, 9]);
    let remove = |v: u32| run!("RtlDeleteElementGenericTable", (M, *const u32) -> u8, t, &v);
    assert_eq!([1, 9, 4].map(remove), [1, 1, 0]);
    assert_eq!(all(), [3, 5]);
    assert!(run!("RtlLookupElementGenericTable", (M, *const u32) -> P, t, &9).is_null());
    assert_eq!([3, 5].map(remove), [1, 1]);
    assert_eq!(table[0], 0);
}

#[repr(C)]
struct Text { bytes: u16, room: u16, at: *const u16 }
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}
fn held(s: &[u16]) -> Text {
    Text { bytes: s.len() as u16 * 2, room: s.len() as u16 * 2, at: s.as_ptr() }
}

#[test]
fn counts_bits() {
    let mut words = [0xf0u32, 1];
    let map = Map { bits: 33, words: words.as_mut_ptr() };
    let map = &raw const map as P;
    assert_eq!(run!("RtlNumberOfSetBits", (P) -> u32, map), 5);
    assert_eq!(run!("RtlNumberOfClearBits", (P) -> u32, map), 28);
    for (first, count, good) in [(4, 4, 1), (3, 4, 0), (32, 1, 1), (32, 2, 0), (4, 0, 0)] {
        assert_eq!(run!("RtlAreBitsSet", (P, u32, u32) -> u8, map, first, count), good, "{first} {count}");
    }
}

#[test]
fn texts_of_the_amd_driver() {
    assert_eq!(run!("RtlDowncaseUnicodeChar", (u16) -> u16, 0xc4), 0xe4);
    assert_eq!(run!("RtlDowncaseUnicodeChar", (u16) -> u16, 0xd7), 0xd7);
    assert_eq!((run!("tolower", (i32) -> i32, 0x41), run!("tolower", (i32) -> i32, -1)), (0x61, -1));
    let (long, short, other) = (wide("Device\\Card"), wide("DEVICE"), wide("Dex"));
    let begins = |a: &[u16], b: &[u16], any| {
        let (a, b) = (held(a), held(b));
        run!("RtlPrefixUnicodeString", (P, P, u8) -> u8, &raw const a as P, &raw const b as P, any)
    };
    assert_eq!((begins(&short, &long, 1), begins(&short, &long, 0)), (1, 0));
    assert_eq!((begins(&long, &short, 1), begins(&other, &long, 1), begins(&[], &long, 0)), (0, 0, 1));
    let size = held(&long);
    assert_eq!(run!("RtlxUnicodeStringToAnsiSize", (P) -> u32, &raw const size as P), 12);
    let mut room = [0xffffu16; 6];
    let mut out = Text { bytes: 0, room: 12, at: room.as_mut_ptr() };
    let mut number = |v: u64, base: u32| {
        let status = run!("RtlInt64ToUnicodeString", (u64, u32, M) -> u32, v, base, &raw mut out as M);
        (status, String::from_utf16_lossy(&room[..usize::from(out.bytes) / 2]))
    };
    assert_eq!(number(0, 0), (0, "0".into()));
    assert_eq!(number(0xBEEF, 16), (0, "BEEF".into()));
    assert_eq!(number(123_456, 10), (0, "123456".into()));
    assert_eq!(number(1_234_567, 10).0, 0x8000_0005);
    assert_eq!(number(1, 7).0, 0xc000_000d);
    let mut name = wide("abc\0z");
    let p = name.as_mut_ptr();
    assert_eq!(run!("_wcsnset_s", (*mut u16, usize, u16, usize) -> i32, p, 5, 0x78, 9), 0);
    assert_eq!(name, wide("xxx\0z"));
    assert_eq!(run!("_wcsnset_s", (*mut u16, usize, u16, usize) -> i32, p, 3, 0x78, 1), 22);
}

#[test]
fn takes_paths_and_formats_apart() {
    let parts = |s: &str| {
        let w = wide(s);
        let (from, end, rest) = rtl::first_name(&w);
        (String::from_utf16_lossy(&w[from..end]), String::from_utf16_lossy(&w[rest..]))
    };
    assert_eq!(parts("\\Device\\Card\\0"), ("Device".into(), "Card\\0".into()));
    assert_eq!(parts("Card"), ("Card".into(), "".into()));
    assert_eq!(parts("Card\\"), ("Card".into(), "".into()));
    assert_eq!((parts(""), parts("\\")), (("".into(), "".into()), ("".into(), "".into())));
    assert!(!rtl::scans_text(b"%d.%4x %I64u%%\0%s"));
    for bad in [&b"%s"[..], b"%d %ls", b"%[a-z]", b"%", b"%n"] {
        assert!(rtl::scans_text(bad), "{bad:?}");
    }
}

#[test]
fn find_bits_without_changing_the_bitmap() {
    // The only five matching bits straddle both a word boundary and the hint.
    for set in [false, true] {
        let mut words = [0xc000_0001u32, 0xffff_fff7];
        if !set { words = words.map(|w| !w); }
        let before = words;
        let map = Map { bits: 37, words: words.as_mut_ptr() };
        let map = &raw const map as P;
        for (count, hint, expected) in [
            (5, 0, 30), (5, 31, 30), (5, 35, 30), (3, 32, 32),
            (1, 36, 36), (1, 37, 0), (1, u32::MAX, 0), (2, 36, 30),
            (6, 0, u32::MAX), (u32::MAX, 1, u32::MAX), (0, 34, 32),
        ] {
            let at = if set {
                run!("RtlFindSetBits", (P, u32, u32) -> u32, map, count, hint)
            } else {
                run!("RtlFindClearBits", (P, u32, u32) -> u32, map, count, hint)
            };
            assert_eq!(at, expected, "set={set}, count={count}, hint={hint}");
            assert_eq!(words, before);
        }
    }
}
