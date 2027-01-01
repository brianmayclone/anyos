// SPDX-License-Identifier: MIT
//! Host calls to the display driver's registry exports, through the Win64 ABI.
//! rustc --edition 2021 --test tests/drivers/nt/wddm_keys.rs -o build/keys && build/keys
extern crate alloc;

mod registry_host;
use registry_host::{memory, trace};
#[path = "../../../drivers/nt/registry.rs"]
mod registry;
use std::ptr::{from_ref, null_mut};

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
#[macro_export]
macro_rules! serial_println {
    ($($arg:tt)*) => { println!($($arg)*) };
}
mod storport {
    pub unsafe fn field<T: Copy>(p: *const u8, offset: usize) -> T {
        p.add(offset).cast::<T>().read_unaligned()
    }
    pub unsafe fn set<T: Copy>(p: *mut u8, offset: usize, value: T) {
        p.add(offset).cast::<T>().write_unaligned(value);
    }
}
mod objects {
    use super::storport::field;
    pub unsafe fn unicode(name: *const u8) -> String {
        if name.is_null() {
            return String::new();
        }
        let count = usize::from(field::<u16>(name, 0)) / 2;
        let p: *const u16 = field(name, 8);
        (0..count)
            .map(|i| p.add(i).read_unaligned())
            .map(|c| if c < 128 { c as u8 as char } else { '?' })
            .collect()
    }
}

#[path = "../../../drivers/nt/parameters.rs"]
mod parameters;

mod wdf {
    pub(crate) use crate::registry_host::call;
    use std::cell::UnsafeCell;
    pub struct Host {
        pub values: UnsafeCell<Vec<(String, String)>>,
        pub parameters: crate::parameters::Parameters,
    }
    pub fn host() -> &'static Host {
        thread_local! {
            static HOST: &'static Host = Box::leak(Box::new(Host {
                parameters: crate::parameters::Parameters::new(),
                values: UnsafeCell::new(vec![("Größe".into(),"9".into())])
            }));
        }
        HOST.with(|host| *host)
    }
    pub fn setting(text: &str) -> (u32, Vec<u8>) {
        (4, text.parse::<u32>().unwrap().to_le_bytes().to_vec())
    }
}
mod system {
    pub unsafe fn interface_id(_: *const u8) -> Result<u64, u32> { Err(0xc000_0034) }
    pub fn owner() -> usize { 1 }
}
mod wdm {
    pub const KEY: u64 = 0x5e77_1000;
    pub unsafe fn show_value(_: &str, _: &str, _: u32, _: *mut u8, _: u32, _: *mut u32) -> u32 {
        unreachable!()
    }
}

#[path = "../../../drivers/nt/wddm"]
mod wddm {
    pub mod pcilist {
        pub fn own_pdo() -> Option<(u64, usize)> { None }
    }
    #[path = "keys.rs"]
    pub mod keys;
}

macro_rules! resolve {
    ($name:expr, $($arg:ty),*) => {{
        unsafe { std::mem::transmute::<u64, unsafe extern "win64" fn($($arg),*) -> u32>(
            wddm::keys::find($name).expect($name)
        ) }
    }};
}

const KEYS: &str = "ZwEnumerateKey";
const VALUES: &str = "ZwEnumerateValueKey";
const SMALL: u32 = 0xc0000023;
const OVERFLOW: u32 = 0x80000005;
const END: u32 = 0x8000001a;
const BAD_HANDLE: u32 = 0xc0000008;
const INVALID: u32 = 0xc000000d;

fn wide(text: &str) -> Vec<u8> {
    text.encode_utf16().flat_map(u16::to_le_bytes).collect()
}
fn named<T>(name: &str, f: impl FnOnce(*const u8) -> T) -> T {
    let utf16: Vec<_> = name.encode_utf16().collect();
    let len = (2 * utf16.len()) as u64;
    let descriptor = [len | len << 16, utf16.as_ptr() as u64];
    f(descriptor.as_ptr().cast())
}
fn create(parent: u64, name: &str) -> u64 {
    let create = resolve!(
        "ZwCreateKey",
        *mut u64,
        u32,
        *const u8,
        u32,
        u64,
        u32,
        *mut u32
    );
    named(name, |p| {
        let attr = [48u64, parent, p as u64, 0, 0, 0];
        let mut h = 0;
        assert_eq!(
            unsafe { create(&mut h, 0, attr.as_ptr().cast(), 0, 0, 0, null_mut()) },
            0
        );
        h
    })
}
fn change(h: u64, name: &str, number: u32) {
    let set = resolve!("ZwSetValueKey", u64, *const u8, u32, u32, *const u8, u32);
    named(name, |p| {
        assert_eq!(unsafe { set(h, p, 0, 4, from_ref(&number).cast(), 4) }, 0)
    });
}

fn call(which: &str, h: u64, index: u32, class: u32, room: usize, status: u32) -> (Vec<u8>, usize) {
    let enumerate = resolve!(which, u64, u32, u32, *mut u8, u32, *mut u32);
    let mut buffer = vec![0xadu8; room + 8];
    let mut used = 0;
    let p = if room == 0 {
        null_mut()
    } else {
        buffer.as_mut_ptr()
    };
    assert_eq!(
        unsafe { enumerate(h, index, class, p, room as u32, &mut used) },
        status,
        "{which} handle {h:#x} index {index} class {class} room {room}"
    );
    assert_eq!(&buffer[room..], &[0xad; 8]);
    buffer.truncate(room);
    (buffer, used as usize)
}

fn record(which: &str, h: u64, index: u32, class: u32, header: usize) -> Vec<u8> {
    let (_, need) = call(which, h, index, class, 0, SMALL);
    assert!((header + 1..=128).contains(&need));
    let (short, used) = call(which, h, index, class, header - 1, SMALL);
    assert_eq!(used, need);
    assert_eq!(short, vec![0xad; header - 1]);
    let (full, used) = call(which, h, index, class, need, 0);
    assert_eq!(used, need);
    for n in [header, need - 1] {
        let (part, used) = call(which, h, index, class, n, OVERFLOW);
        assert_eq!(used, need);
        assert_eq!(part, &full[..n]);
    }
    full
}
fn number(b: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(b[at..at + 4].try_into().unwrap())
}

#[test]
fn direct_subkeys() {
    let root = create(wdm::KEY, "Adapter");
    let child = create(root, "Screen");
    create(child, "Nested");
    let output = create(root, "Output");
    let one = record(KEYS, wdm::KEY, 0, 0, 16);
    assert_eq!(number(&one, 12) as usize, wide("adapter").len());
    assert_eq!(&one[16..], wide("adapter"));
    call(KEYS, wdm::KEY, 1, 0, 64, END);
    let mut actual = vec![];
    for idx in 0..2 {
        let item = record(KEYS, root, idx, 0, 16);
        assert_eq!(number(&item, 12) as usize, item.len() - 16);
        actual.push(item[16..].to_vec());
    }
    actual.sort();
    assert_eq!(actual, [wide("output"), wide("screen")]);
    let nested = record(KEYS, child, 0, 0, 16);
    assert_eq!(&nested[16..], wide("nested"));
    call(KEYS, root, 2, 0, 64, END);
    let delete = resolve!("ZwDeleteKey", u64);
    assert_eq!(unsafe { delete(output) }, 0);
    call(KEYS, root, 1, 0, 64, END);
    assert_ne!(create(root, "Output"), output);
    call(KEYS, root, 1, 0, 64, 0);
    for which in [KEYS, VALUES] {
        call(which, output, 0, 0, 64, 0xc000017c);
    }
    call(KEYS, root, 0, 7, 64, INVALID);
    call(KEYS, 0xdeadbeef, 0, 0, 64, BAD_HANDLE);
}

#[test]
fn values_and_updates() {
    let item = record(VALUES, wdm::KEY, 0, 0, 12);
    assert_eq!(number(&item, 4), 4);
    assert_eq!(number(&item, 8) as usize, wide("Größe").len());
    assert_eq!(&item[12..], wide("Größe"));
    call(VALUES, wdm::KEY, 1, 0, 64, END);
    let key = create(0, "Private");
    change(key, "Mode", 5);
    let full = record(VALUES, key, 0, 1, 20);
    assert_eq!(number(&full, 4), 4);
    let offset = number(&full, 8) as usize;
    assert!(offset >= 28 && offset % 4 == 0);
    assert_eq!(number(&full, 12), 4);
    assert_eq!(number(&full, 16), 8);
    assert_eq!(&full[20..28], wide("Mode"));
    assert_eq!(&full[offset..], 5u32.to_le_bytes());
    change(key, "MODE", 17);
    let part = record(VALUES, key, 0, 2, 12);
    assert_eq!(number(&part, 4), 4);
    assert_eq!(number(&part, 8), 4);
    assert_eq!(&part[12..], 17u32.to_le_bytes());
    call(VALUES, key, 1, 2, 64, END);
    call(VALUES, key, 0, 8, 64, INVALID);
    call(VALUES, 0xdeadbeef, 0, 0, 64, BAD_HANDLE);
}
