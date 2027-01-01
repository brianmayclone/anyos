// SPDX-License-Identifier: MIT
//! Functions that Windows drivers look up while they run, called on the host as a driver
//! calls them
extern crate alloc;
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};

thread_local! {
    static IMAGES: RefCell<Vec<(u64, u64)>> = const { RefCell::new(Vec::new()) };
    static MODE: Cell<u8> = const { Cell::new(0) };
    static BELOW: Cell<u64> = const { Cell::new(0) };
}
fn boot_mode() -> u8 {
    MODE.get()
}
mod memory {
    pub fn allocate(bytes: usize) -> *mut u8 {
        // Never freed, the tests are short.
        vec![0u128; bytes / 16 + 1].leak().as_mut_ptr().cast()
    }
    pub fn images() -> Vec<(u64, u64)> {
        super::IMAGES.with_borrow(|i| i.clone())
    }
}
mod images {
    pub fn name(at: u64) -> Option<String> {
        (at == 0x1000).then(|| "nvlddmkm".into())
    }
}
mod storport {
    pub unsafe fn field<T: Copy>(base: *const u8, at: usize) -> T {
        base.add(at).cast::<T>().read_unaligned()
    }
    pub unsafe fn set<T>(base: *mut u8, at: usize, value: T) {
        base.add(at).cast::<T>().write_unaligned(value)
    }
}
mod objects {
    unsafe extern "win64" fn attach(_: u64, _: u64) -> u64 {
        super::BELOW.get()
    }
    pub fn find(name: &str) -> Option<u64> {
        (name == "IoAttachDeviceToDeviceStack").then_some(attach as *const () as u64)
    }
}
mod system {
    pub fn find(name: &str) -> Option<u64> {
        (name == "ZwQuerySystemInformation").then_some(77)
    }
}
#[path = "../../../drivers/nt/asked.rs"]
mod asked;

macro_rules! run {
    ($name:literal, ($($t:ty),*) $(-> $r:ty)?, $($a:expr),*) => {{
        let f: unsafe extern "win64" fn($($t),*) $(-> $r)? =
            unsafe { std::mem::transmute(asked::find($name).expect($name)) };
        unsafe { f($($a),*) }
    }};
}
#[repr(C)]
struct Text { used: u16, room: u16, at: *mut u8 }
type T = *mut Text;

fn convert(from: &[u8], room: usize, allocate: u8) -> (u32, Text, Vec<u16>) {
    let mut target = vec![0x5a5au16; room / 2 + 1];
    let mut source = Text { used: from.len() as u16, room: from.len() as u16, at: from.as_ptr() as *mut u8 };
    let mut out = Text { used: 9, room: room as u16, at: target.as_mut_ptr().cast() };
    let status = run!("RtlUTF8StringToUnicodeString", (T, T, u8) -> u32, &mut out, &mut source, allocate);
    (status, out, target)
}

#[test]
fn utf8_becomes_utf16() {
    let text = "Grafik ü 😀";
    let wide: Vec<u16> = text.encode_utf16().collect();
    let (status, out, target) = convert(text.as_bytes(), 64, 0);
    assert_eq!((status, out.used as usize, out.room), (0, wide.len() * 2, 64));
    assert_eq!(target[..wide.len()], wide);
    assert_eq!(target[wide.len()], 0);
    // Room for the text and not for the zero: no zero, and nothing behind is touched
    let (status, _, target) = convert(text.as_bytes(), wide.len() * 2, 0);
    assert_eq!((status, target[wide.len()]), (0, 0x5a5a));
    let (status, out, target) = convert(text.as_bytes(), wide.len() * 2 - 2, 0);
    assert_eq!((status, out.used, target[0]), (0x8000_0005, 9, 0x5a5a));
    let (status, out, _) = convert(text.as_bytes(), 0, 1);
    assert_eq!((status, out.room as usize), (0, wide.len() * 2 + 2));
    let made = unsafe { std::slice::from_raw_parts(out.at.cast::<u16>(), wide.len() + 1) };
    assert_eq!((&made[..wide.len()], made[wide.len()]), (&wide[..], 0));
    let (status, _, target) = convert(b"a\xffb", 16, 0);
    assert_eq!((status, &target[..4]), (0x107, &[97, 0xfffd, 98, 0][..]));
    assert_eq!(convert(&[b'a'; 32_767], 65_534, 1).0, 0xc000_00f0);
    assert_eq!(convert(b"", 16, 0).1.used, 0);
}

#[test]
fn lists_the_drivers_in_memory() {
    IMAGES.set(vec![(0x1000, 0x6000), (0x9000, 0xa000)]);
    let mut bytes = 5u32;
    type F = *mut u32;
    assert_eq!(run!("RtlQueryModuleInformation", (F, u32, *mut u8) -> u32, &mut bytes, 272, null_mut()), 0);
    assert_eq!(bytes, 544);
    let mut out = vec![0xaau8; 560];
    bytes = 543;
    assert_eq!(run!("RtlQueryModuleInformation", (F, u32, *mut u8) -> u32, &mut bytes, 272, out.as_mut_ptr()), 0xc000_0023);
    assert_eq!((bytes, out[0]), (544, 0xaa));
    assert_eq!(run!("RtlQueryModuleInformation", (F, u32, *mut u8) -> u32, &mut bytes, 272, out.as_mut_ptr()), 0);
    assert_eq!(out[544], 0xaa);
    let entry = |i: usize| {
        let e = &out[i * 272..][..272];
        let path = std::ffi::CStr::from_bytes_until_nul(&e[14..]).unwrap().to_str().unwrap().to_string();
        let start = u16::from_le_bytes([e[12], e[13]]) as usize;
        (u64::from_le_bytes(e[..8].try_into().unwrap()), u32::from_le_bytes(e[8..12].try_into().unwrap()), path[start..].to_string())
    };
    assert_eq!(entry(0), (0x1000, 0x5000, "nvlddmkm.sys".into()));
    assert_eq!(entry(1), (0x9000, 0x1000, "driver.sys".into()));
    assert_eq!(run!("RtlQueryModuleInformation", (F, u32, *mut u8) -> u32, &mut bytes, 8, out.as_mut_ptr()), 0);
    assert_eq!((bytes, u64::from_le_bytes(out[8..16].try_into().unwrap())), (16, 0x9000));
    assert_eq!(run!("RtlQueryModuleInformation", (F, u32, *mut u8) -> u32, &mut bytes, 16, null_mut()), 0xc000_000d);
}

#[test]
fn small_answers() {
    for (mode, kind) in [(0, 1), (1, 2)] {
        MODE.set(mode);
        assert_eq!(run!("ExGetFirmwareType", () -> u32,), kind);
    }
    assert_eq!(asked::find("NtQuerySystemInformation"), Some(77));
    assert_eq!(asked::find("NoSuchFunction"), None);
    assert_eq!(run!("PsGetCurrentThreadTeb", () -> u64,), 0);
    let mut text = *b"ab\0....";
    assert_eq!(run!("strcat", (*mut u8, *const u8) -> *mut u8, text.as_mut_ptr(), b"cd\0".as_ptr()), text.as_mut_ptr());
    assert_eq!(&text, b"abcd\0..");
}

#[test]
fn a_file_without_a_cache_is_flushed_and_no_other() {
    type F = (u64, u64);
    let mut status: F = (9, 9);
    let mut ask = |sections: *const u64| {
        run!("CcCoherencyFlushAndPurgeCache", (*const u64, *const i64, u32, *mut F, u32), sections, null(), 0, &mut status, 0);
        status
    };
    assert_eq!(ask(null()), (0, 0));
    assert_eq!(ask([0, 0, 0].as_ptr()), (0, 0));
    assert_eq!(ask([0, 5, 0].as_ptr()), (0xc000_00bb, 0));
}

#[test]
fn attaching_tells_whether_it_worked() {
    let mut below = 9u64;
    let mut ask = |lower: u64, target: u64| {
        BELOW.set(lower);
        let status = run!("IoAttachDeviceToDeviceStackSafe", (u64, u64, *mut u64) -> u32, 1, target, &mut below);
        (status, below)
    };
    assert_eq!(ask(6, 5), (0, 6));
    assert_eq!(ask(0, 5), (0xc000_000e, 0));
    assert_eq!(ask(6, 0), (0xc000_000e, 0));
}

#[test]
fn wide_text() {
    let wide = |t: &str| t.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let compare = |a: &str, b: &str| run!("wcscmp", (*const u16, *const u16) -> i32, wide(a).as_ptr(), wide(b).as_ptr());
    assert_eq!([compare("ab", "ab"), compare("a", "ab"), compare("b", "ab"), compare("", "")], [0, -1, 1, 0]);
    let lower = |t: &mut Vec<u16>, room| run!("_wcslwr_s", (*mut u16, usize) -> i32, t.as_mut_ptr(), room);
    let mut text = wide("PCI\\VEN_Ä[z");
    assert_eq!((lower(&mut text, 12), &text), (0, &wide("pci\\ven_Ä[z")));
    assert_eq!((lower(&mut text, 11), text[0]), (22, 0));
    let number = |value, room, base| {
        let mut out = [7u16; 40];
        let status = run!("_ultow_s", (u32, *mut u16, usize, i32) -> i32, value, out.as_mut_ptr(), room, base);
        (status, String::from_utf16_lossy(&out[..out.iter().position(|c| *c == 0).unwrap()]))
    };
    assert_eq!(number(0, 2, 10), (0, "0".into()));
    assert_eq!(number(u32::MAX, 33, 2), (0, "1".repeat(32)));
    assert_eq!(number(0xbeef, 5, 16), (0, "beef".into()));
    assert_eq!(number(0xbeef, 4, 16), (34, "".into()));
    assert_eq!(number(1, 9, 1), (22, "".into()));
    let mut text = Text { used: 5, room: 9, at: null_mut() };
    assert_eq!(run!("RtlxAnsiStringToUnicodeSize", (T) -> u32, &mut text), 12);
}
