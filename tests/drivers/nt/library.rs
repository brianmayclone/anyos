// SPDX-License-Identifier: MIT
//! Runtime functions that Windows drivers import, on the host
#![allow(dead_code)]
extern crate alloc;
/// Wrong addresses stop the driver in the kernel. Here nothing guards them.
mod context {
    pub fn moving<T>(_: *const u8, _: *const u8, _: usize, run: impl FnOnce() -> T) -> T {
        run()
    }
}
mod memory {
    pub const BUILD: u32 = 19041;
    pub fn allocate(bytes: usize) -> *mut u8 {
        // Never freed, the tests are short.
        vec![0u128; bytes / 16 + 1].leak().as_mut_ptr().cast()
    }
    pub unsafe fn free(_: *mut u8) {}
}
mod storport {
    pub unsafe fn field<T: Copy>(base: *const u8, at: usize) -> T {
        base.add(at).cast::<T>().read_unaligned()
    }
    pub unsafe fn set<T>(base: *mut u8, at: usize, value: T) {
        base.add(at).cast::<T>().write_unaligned(value)
    }
}
#[path = "../../../drivers/nt/library.rs"]
mod library;
use library::*;

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
/// A counted string with room for more
struct Counted([u64; 2], Vec<u16>);
impl Counted {
    fn new(text: &str, room: usize) -> Self {
        let mut v = wide(text);
        let n = v.len() - 1;
        v.resize(room.max(n), 0x5a5a);
        let p = v.as_mut_ptr() as u64;
        Self([n as u64 * 2 | (v.len() as u64 * 2) << 16, p], v)
    }
    fn ptr(&mut self) -> *mut u8 {
        self.0.as_mut_ptr().cast()
    }
    fn text(&self) -> String {
        String::from_utf16_lossy(&self.1[..(self.0[0] & 0xffff) as usize / 2])
    }
}
fn c(p: *const u8) -> Option<String> {
    (!p.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(p.cast()) }.to_str().unwrap().into())
}

#[test]
fn searches_text() {
    unsafe {
        assert_eq!(c(strstr(b"driver.sys\0".as_ptr(), b"er\0".as_ptr())).unwrap(), "er.sys");
        assert_eq!(c(strstr(b"abc\0".as_ptr(), b"\0".as_ptr())).unwrap(), "abc");
        assert_eq!(c(strstr(b"ab\0".as_ptr(), b"abc\0".as_ptr())), None);
        assert_eq!(c(strrchr(b"a/b/c\0".as_ptr(), b'/'.into())).unwrap(), "/c");
        assert_eq!(c(strrchr(b"abc\0".as_ptr(), 0)).unwrap(), "");
        let mut text = *b",,one,two;;three\0";
        let mut rest = core::ptr::null_mut();
        let marks = b",;\0".as_ptr();
        assert_eq!(c(strtok_s(text.as_mut_ptr(), marks, &mut rest)).unwrap(), "one");
        assert_eq!(c(strtok_s(core::ptr::null_mut(), marks, &mut rest)).unwrap(), "two");
        assert_eq!(c(strtok_s(core::ptr::null_mut(), marks, &mut rest)).unwrap(), "three");
        assert_eq!(c(strtok_s(core::ptr::null_mut(), marks, &mut rest)), None);
        assert_eq!(atoi(b"  -42x\0".as_ptr()), -42);
        assert_eq!(atoi(b"99999999999\0".as_ptr()), i32::MAX);
        assert_eq!(stricmp(b"AbC\0".as_ptr(), b"aBc\0".as_ptr()), 0);
        assert!(stricmp(b"ab\0".as_ptr(), b"abc\0".as_ptr()) < 0);
        assert_eq!(strnicmp(b"abX\0".as_ptr(), b"ABy\0".as_ptr(), 2), 0);
    }
}
#[test]
fn splits_paths() {
    let split = |path: &str| unsafe {
        let mut p = [[0u16; 32]; 4];
        let [a, b, c, d] = &mut p;
        let path = wide(path);
        let result = wsplitpath_s(
            path.as_ptr(), a.as_mut_ptr(), 32, b.as_mut_ptr(), 32, c.as_mut_ptr(), 32, d.as_mut_ptr(), 32,
        );
        assert_eq!(result, 0);
        p.map(|t| String::from_utf16_lossy(&t[..t.iter().position(|c| *c == 0).unwrap()]))
    };
    assert_eq!(split(r"C:\Windows\a.b\file.tar.gz"), ["C:", r"\Windows\a.b\", "file.tar", ".gz"]);
    assert_eq!(split(r"\SystemRoot\drivers\qc"), ["", r"\SystemRoot\drivers\", "qc", ""]);
    let mut small = [7u16; 2];
    let long = wide("name.sys");
    let null = core::ptr::null_mut();
    let result = unsafe {
        wsplitpath_s(long.as_ptr(), null, 0, null, 0, small.as_mut_ptr(), 2, null, 0)
    };
    assert_ne!(result, 0);
}
#[test]
fn converts_counted_strings() {
    unsafe {
        let mut a = Counted::new("Ab", 6);
        assert_eq!(append_text(a.ptr(), wide("cd").as_ptr()), 0);
        assert_eq!(a.text(), "Abcd");
        assert_eq!(append_text(a.ptr(), wide("toolong").as_ptr()), 0xc000_0023);
        assert_eq!(a.text(), "Abcd");
        let mut b = Counted::new("aBCD", 4);
        assert_eq!(compare_unicode(a.ptr(), b.ptr(), 1), 0);
        assert!(compare_unicode(a.ptr(), b.ptr(), 0) < 0);
        let mut ansi = [0u64; 2];
        assert_eq!(unicode_to_ansi(ansi.as_mut_ptr().cast(), a.ptr(), 1), 0);
        assert_eq!((ansi[0], c(ansi[1] as *const u8).unwrap()), (4 | 5 << 16, "Abcd".into()));
        // Too small: cut, terminated, and reported
        let mut room = [9u8; 3];
        let mut cut = [3u64 << 16, room.as_mut_ptr() as u64];
        assert_eq!(unicode_to_ansi(cut.as_mut_ptr().cast(), a.ptr(), 0), 0x8000_0005);
        assert_eq!(room, *b"Ab\0");
        let number = |text: &str, base| {
            let mut n = 0;
            assert_eq!(unicode_to_integer(Counted::new(text, 0).ptr(), base, &mut n), 0);
            n
        };
        assert_eq!(number(" 0x1Fz", 0), 0x1f);
        assert_eq!(number("-5", 10), (-5i32) as u32);
        assert_eq!(number("ff", 16), 255);
        assert_eq!(number("", 0), 0);
        let mut out = Counted::new("", 8);
        assert_eq!(integer_to_unicode(48879, 16, out.ptr()), 0);
        assert_eq!(out.text(), "BEEF");
        assert_eq!(integer_to_unicode(123_456_789, 10, out.ptr()), 0x8000_0005);
    }
}
#[test]
fn splits_time() {
    let fields = |time: i64| {
        let mut out = [0i16; 8];
        unsafe { time_fields(&time, out.as_mut_ptr().cast()) };
        out
    };
    assert_eq!(fields(0), [1601, 1, 1, 0, 0, 0, 0, 1]);
    // 1 January 1970, a Thursday, and a leap day
    assert_eq!(fields(116_444_736_000_000_000), [1970, 1, 1, 0, 0, 0, 0, 4]);
    let leap = (951_827_696i64 + 11_644_473_600) * 10_000_000 + 1_230_000;
    assert_eq!(fields(leap), [2000, 2, 29, 12, 34, 56, 123, 2]);
}
#[test]
fn compares_versions() {
    let info = |major: u32, minor: u32, build: u32| {
        let mut v = [0u32; 71];
        v[..5].copy_from_slice(&[284, major, minor, build, 2]);
        v
    };
    let check = |v: [u32; 71], fields, how| unsafe {
        verify_version(v.as_ptr().cast(), fields, condition_mask(0, fields, how))
    };
    assert_eq!(check(info(10, 0, 0), 3, 3), 0);
    assert_eq!(check(info(6, 3, 0), 3, 3), 0);
    assert_eq!(check(info(10, 1, 0), 3, 3), 0xc000_0059);
    assert_eq!(check(info(10, 0, 22000), 7, 3), 0xc000_0059);
    assert_eq!(check(info(10, 0, 17763), 7, 3), 0);
    assert_eq!(check(info(10, 0, 19041), 4, 1), 0);
}
#[test]
fn keeps_lists() {
    #[repr(align(16))]
    struct Node([u64; 2]);
    let mut head = Node([1, 1]);
    let mut nodes = [const { Node([0; 2]) }; 3];
    unsafe {
        let h = head.0.as_mut_ptr();
        list_init(h);
        assert_eq!(list_pop(h), 0);
        for n in &mut nodes {
            list_push(h, n.0.as_mut_ptr());
        }
        assert_eq!(*h & 0xffff, 3);
        for n in nodes.iter().rev() {
            assert_eq!(list_pop(h), n.0.as_ptr() as u64);
        }
        assert_eq!((list_pop(h), *h & 0xffff), (0, 0));
    }
}
#[test]
fn unpacks_lznt1() {
    // Example of the format description, MS-XCA 3.3
    let packed = [
        0x38, 0xb0, 0x88, 0x46, 0x23, 0x20, 0x00, 0x20, 0x47, 0x20, 0x41, 0x00, 0x10, 0xa2, 0x47,
        0x01, 0xa0, 0x45, 0x20, 0x44, 0x00, 0x08, 0x45, 0x01, 0x50, 0x79, 0x00, 0xc0, 0x45, 0x20,
        0x05, 0x24, 0x13, 0x88, 0x05, 0xb4, 0x02, 0x4a, 0x44, 0xef, 0x03, 0x58, 0x02, 0x8c, 0x09,
        0x16, 0x01, 0x48, 0x45, 0x00, 0xbe, 0x00, 0x9e, 0x00, 0x04, 0x01, 0x18, 0x90, 0x00,
    ];
    let plain = "F# F# G A A G F# E D D E F# F# E E F# F# G A A G F# E D D E F# E D D \
                 E E F# D E F# G F# D E F# G F# E D E A F# F# G A A G F# E D D E F# E D D\0";
    let text = unpack(&packed, 4096).map(|v| String::from_utf8(v).unwrap());
    assert_eq!(text.as_deref(), Some(plain));
    assert_eq!(unpack(&packed, 10), None);
    // Damaged data ends without a panic.
    let mut seed = 7u32;
    for _ in 0..200_000 {
        let mut p = packed;
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        p[(seed >> 8) as usize % p.len()] = (seed >> 24) as u8;
        unpack(&p, 65536);
    }
    assert_eq!(unpack(&[2, 0x30, 1, 2, 3], 10), Some(vec![1, 2, 3]));
}
