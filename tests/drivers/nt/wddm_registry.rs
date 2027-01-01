// SPDX-License-Identifier: MIT
//! Host model of the display driver's registry imports.
//! rustc +stable --edition 2021 --test tests/drivers/nt/wddm_registry.rs -o build/wddm-registry
extern crate alloc;

mod registry_host;
use registry_host::{memory, trace};
#[path = "../../../drivers/nt/registry.rs"]
mod registry;

#[path = "."]
mod wddm {
    pub mod pcilist {
        use std::cell::Cell;
        thread_local! { static PDO: Cell<u64> = const { Cell::new(0x2244) }; }
        pub fn select(object: u64) { PDO.set(object); }
        pub fn own_pdo() -> Option<(u64, usize)> {
            let object = PDO.get();
            (object != 0).then_some((object, (object & 7) as usize))
        }
    }
    #[path = "../../../drivers/nt/wddm/keys.rs"]
    pub mod keys;
}

pub use std::println as serial_println;
mod sync {
    pub mod spinlock {
        use std::sync::{Mutex, MutexGuard};
        pub struct Spinlock<T>(Mutex<T>);
        impl<T> Spinlock<T> {
            pub const fn new(value: T) -> Self { Self(Mutex::new(value)) }
            pub fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
        }
    }
}
mod storport {
    pub unsafe fn set<T: Copy>(base: *mut u8, at: usize, value: T) {
        base.add(at).cast::<T>().write_unaligned(value);
    }
    pub unsafe fn field<T: Copy>(base: *const u8, at: usize) -> T {
        base.add(at).cast::<T>().read_unaligned()
    }
}
mod objects {
    use super::storport::field;
    pub unsafe fn unicode(p: *const u8) -> String {
        if p.is_null() { return String::new(); }
        let count = usize::from(field::<u16>(p, 0)) / 2;
        String::from_utf16(std::slice::from_raw_parts(field(p, 8), count)).unwrap()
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
    thread_local! {
        static PACKAGE: &'static Host = {
            let parameters = crate::parameters::Parameters::new();
            parameters.bind(0x1234, &[("Mode".into(), "17".into())]);
            Box::leak(Box::new(Host {
                parameters,
                values: UnsafeCell::new(vec![("Mode".into(), "17".into())]),
            }))
        };
    }
    pub fn host() -> &'static Host { PACKAGE.with(|p| *p) }
    pub fn setting(text: &str) -> (u32, Vec<u8>) {
        (4, text.parse::<u32>().unwrap().to_le_bytes().to_vec())
    }
}
mod wdm {
    pub const KEY: u64 = 0x5e77_1000;
    pub unsafe fn show_value(_: &str, text: &str, class: u32, out: *mut u8, room: u32, used: *mut u32) -> u32 {
        // Only the DWORD partial-information case is used by these tests.
        assert_eq!((class, room), (2, 16));
        let words = [0u32, 4, 4, text.parse().unwrap()];
        used.write(16);
        out.copy_from_nonoverlapping(words.as_ptr().cast(), 16);
        0
    }
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn counted(text: &[u16]) -> [u64; 2] {
    let len = (text.len() - 1) as u64 * 2;
    [len | ((len + 2) << 16), text.as_ptr() as u64]
}
macro_rules! import {
    ($name:literal, $($arg:ty),+) => {
        std::mem::transmute::<u64, unsafe extern "win64" fn($($arg),+) -> u32>(
            wddm::keys::find($name).expect($name))
    };
}

mod registry_operations;
mod registry_handle;
#[path = "interface_registry.rs"]
mod system;

#[test]
fn rtl_and_zw_share_keys_and_keep_package_values_separate() {
    const MISSING: u32 = 0xc000_0034;
    const INVALID: u32 = 0xc000_000d;
    const SERVICES: u32 = 1;
    const HANDLE: u32 = 0x4000_0000;
    let path = wide(r"\Registry\Machine\System\CurrentControlSet\Services\Monitor\Settings");
    let relative = wide(r"monitor\SETTINGS");
    let name = wide("mOdE");
    let missing = wide("Absent");
    let value_name = wide("Mode");
    let value = counted(&value_name);
    let key_name = counted(&path);
    let attrs = [48u64, 0, key_name.as_ptr() as u64, 0x40, 0, 0];
    let mut key = 0;
    unsafe {
        let create = import!("RtlCreateRegistryKey", u32, *const u16);
        let check = import!("RtlCheckRegistryKey", u32, *const u16);
        let delete = import!("RtlDeleteRegistryValue", u32, *const u16, *const u16);
        let open = import!("ZwOpenKey", *mut u64, u32, *const u8);
        let set = import!("ZwSetValueKey", u64, *const u8, u32, u32, *const u8, u32);
        assert_eq!(create(6, relative.as_ptr()), INVALID);
        assert_eq!(check(6, relative.as_ptr()), INVALID);
        assert_eq!(delete(6, relative.as_ptr(), name.as_ptr()), INVALID);
        assert_eq!(check(0, path.as_ptr()), MISSING);
        assert_eq!(delete(SERVICES, relative.as_ptr(), name.as_ptr()), MISSING);
        assert_eq!(create(SERVICES, relative.as_ptr()), 0);
        assert_eq!(check(0, path.as_ptr()), 0);
        assert_eq!(open(&mut key, 3, attrs.as_ptr().cast()), 0);
        assert_ne!(key, wdm::KEY);
        let put = || set(key, value.as_ptr().cast(), 0, 4, 42u32.to_le_bytes().as_ptr(), 4);
        assert_eq!(put(), 0);
        assert_eq!(create(0, path.as_ptr()), 0);
        assert_eq!(delete(0, path.as_ptr(), missing.as_ptr()), MISSING);
        assert_eq!(delete(SERVICES, relative.as_ptr(), name.as_ptr()), 0);
        assert_eq!(delete(0, path.as_ptr(), name.as_ptr()), MISSING);
        assert_eq!(put(), 0);
        assert_eq!(delete(HANDLE, key as *const u16, name.as_ptr()), 0);
        assert_eq!(delete(0, path.as_ptr(), name.as_ptr()), MISSING);
        assert_eq!(check(SERVICES, relative.as_ptr()), 0);
        assert_eq!(&*wdf::host().values.get(), &[("Mode".into(), "17".into())]);
    }
}

#[test]
fn relative_roots_match_their_own_absolute_names() {
    let relative = wide(r"\Screen");
    unsafe {
        let create = import!("RtlCreateRegistryKey", u32, *const u16);
        let check = import!("RtlCheckRegistryKey", u32, *const u16);
        for (root, path) in [
            (2, r"\Registry\Machine\System\CurrentControlSet\Control\Screen"),
            (3, r"\Registry\Machine\Software\Microsoft\Windows NT\CurrentVersion\Screen"),
            (4, r"\Registry\Machine\Hardware\DeviceMap\Screen"),
            (5, r"\Registry\User\.Default\Screen"),
        ] {
            let path = wide(path);
            assert_eq!(check(root, relative.as_ptr()), 0xc000_0034);
            assert_eq!(create(root, relative.as_ptr()), 0);
            assert_eq!(check(0, path.as_ptr()), 0);
        }
    }
}

#[test]
fn unsupported_names_and_foreign_handles_do_not_select_package_settings() {
    let key = wide("Panel");
    let other = wide("Möde");
    let name = wide("Mode");
    unsafe {
        let create = import!("RtlCreateRegistryKey", u32, *const u16);
        let check = import!("RtlCheckRegistryKey", u32, *const u16);
        let delete = import!("RtlDeleteRegistryValue", u32, *const u16, *const u16);
        assert_eq!(create(1, other.as_ptr()), 0xc000_00bb);
        assert_eq!(check(1, other.as_ptr()), 0xc000_00bb);
        assert_eq!(check(1, wide("M?de").as_ptr()), 0xc000_0034);
        assert_eq!(create(1, key.as_ptr()), 0);
        assert_eq!(delete(1, key.as_ptr(), other.as_ptr()), 0xc000_00bb);
        for handle in [wdm::KEY, 0x5e78_0ff0] {
            assert_eq!(delete(0x4000_0000, handle as *const u16, name.as_ptr()), 0xc000_0008);
        }
        assert_eq!(&*wdf::host().values.get(), &[("Mode".into(), "17".into())]);
    }
}

#[test]
fn zw_creation_reports_disposition_and_is_visible_to_rtl() {
    let path = wide(r"\Registry\Machine\System\CurrentControlSet\Services\DisplayKey");
    let name = counted(&path);
    let attrs = [48u64, 0, name.as_ptr() as u64, 0x40, 0, 0];
    let relative = wide("displaykey");
    let mut key = 0;
    let mut disposition = 0;
    unsafe {
        let create = import!("ZwCreateKey", *mut u64, u32, *const u8, u32, u64, u32, *mut u32);
        let check = import!("RtlCheckRegistryKey", u32, *const u16);
        assert_eq!(check(1, relative.as_ptr()), 0xc000_0034);
        for expected in [1, 2] {
            assert_eq!(create(&mut key, 3, attrs.as_ptr().cast(), 0, 0, 0, &mut disposition), 0);
            assert_eq!(disposition, expected);
            assert_eq!(check(1, relative.as_ptr()), 0);
        }
    }
}
