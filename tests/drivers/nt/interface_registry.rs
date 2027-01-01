// SPDX-License-Identifier: MIT
//! Real device interface names and display registry, with a host domain per test.
use super::{counted, storport::field, wddm, wdf, wdm, wide};
use std::ptr::{null, null_mut};

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const NOT_FOUND: u32 = 0xc000_0034;
const NO_MEMORY: u32 = 0xc000_009a;

#[path = "../../../drivers/nt/system/bugcheck.rs"]
#[allow(dead_code)]
mod bugcheck;
#[path = "../../../drivers/nt/system/interfaces.rs"]
#[allow(dead_code)]
mod interfaces;
pub(crate) use interfaces::{interface_id, owner};

fn later(run: unsafe extern "win64" fn(u64)) {
    unsafe { run(0) }
}

unsafe fn set<T>(p: *mut u8, at: usize, value: T) {
    p.add(at).cast::<T>().write_unaligned(value)
}

mod memory {
    pub fn allocate(bytes: usize) -> *mut u8 {
        vec![0xaaaa_u16; bytes / 2].leak().as_mut_ptr().cast()
    }
    pub unsafe fn free(_: *mut u8) {}
}

#[path = "../../../drivers/nt/system/notifications.rs"]
#[allow(dead_code)]
mod notifications;
#[path = "system_context.rs"]
#[allow(dead_code)]
mod context;
use context::thread_number;
const UNSUPPORTED: u32 = 0xc000_00bb;
#[path = "../../../drivers/nt/system/pnp.rs"]
#[allow(dead_code)]
mod pnp;

fn register(device: u64, suffix: &str) -> [u64; 2] {
    let text = wide(suffix);
    let name = counted(&text);
    let mut result = [0; 2];
    let status = unsafe {
        interfaces::register(device, [0x55; 16].as_ptr(), name.as_ptr().cast(), result.as_mut_ptr().cast())
    };
    assert_eq!(status, OK);
    result
}

fn open(name: &[u64; 2]) -> u64 {
    let mut key = 0;
    unsafe {
        let open = import!("IoOpenDeviceInterfaceRegistryKey", *const u8, u32, *mut u64);
        assert_eq!(open(name.as_ptr().cast(), 3, &mut key), OK);
    }
    assert_ne!(key, 0);
    assert_ne!(key, wdm::KEY);
    key
}

fn mode(key: u64) -> Option<u32> {
    let text = wide("Mode");
    let name = counted(&text);
    let mut data = [0u32; 4];
    let mut used = 0;
    let status = unsafe {
        let query = import!("ZwQueryValueKey", u64, *const u8, u32, *mut u8, u32, *mut u32);
        query(key, name.as_ptr().cast(), 2, data.as_mut_ptr().cast(), 16, &mut used)
    };
    if status == NOT_FOUND { return None; }
    assert_eq!((status, used, data[1], data[2]), (OK, 16, 4, 4));
    Some(data[3])
}

#[test]
fn inactive_and_repeated_registrations_share_only_the_same_interface() {
    let first = register(14, "Bildschirmä");
    let key = open(&first);
    assert_eq!(mode(key), None);
    let text = wide("Mode");
    let name = counted(&text);
    unsafe {
        let set = import!("ZwSetValueKey", u64, *const u8, u32, u32, *const u8, u32);
        assert_eq!(set(key, name.as_ptr().cast(), 0, 4, 42u32.to_le_bytes().as_ptr(), 4), OK);
        assert_eq!(interfaces::enable(first.as_ptr().cast(), 1), OK);
        assert_eq!(mode(open(&register(14, "Bildschirmä"))), Some(42));
        assert_eq!(interfaces::enable(first.as_ptr().cast(), 0), OK);
        assert_eq!(mode(open(&first)), Some(42));
        assert_eq!(mode(open(&register(15, "Bildschirmä"))), None);
        assert_eq!(mode(open(&register(14, "Bildschirmö"))), None);
        assert_eq!(&*wdf::host().values.get(), &[("Mode".into(), "17".into())]);
    }
}

#[test]
fn interface_keys_are_domain_local() {
    let name = register(19, "Output");
    let original = open(&name);
    let old = context::CURRENT.replace(Some(Default::default()));
    let other = open(&register(19, "Output"));
    assert_ne!(original, other);
    unsafe {
        let open = import!("IoOpenDeviceInterfaceRegistryKey", *const u8, u32, *mut u64);
        let mut key = 0;
        assert_eq!(open(name.as_ptr().cast(), 3, &mut key), NOT_FOUND);
        context::CURRENT.set(None);
        assert_eq!(open(name.as_ptr().cast(), 3, &mut key), INVALID);
        context::CURRENT.set(old.clone());
        old.as_ref().unwrap().stopped.store(true, std::sync::atomic::Ordering::Release);
        assert_eq!(open(name.as_ptr().cast(), 3, &mut key), NOT_FOUND);
        old.unwrap().stopped.store(false, std::sync::atomic::Ordering::Release);
    }
    assert_eq!(open(&name), original);
}

#[test]
fn missing_interface_and_invalid_parameters_never_open_the_package() {
    let name = register(22, "Screen");
    let mut odd = name;
    odd[0] -= 1;
    let unknown = wide(r"\??\not-registered");
    let mut result = 0;
    unsafe {
        let open = import!("IoOpenDeviceInterfaceRegistryKey", *const u8, u32, *mut u64);
        assert_eq!(open(counted(&unknown).as_ptr().cast(), 3, &mut result), NOT_FOUND);
        assert_eq!(open(odd.as_ptr().cast(), 3, &mut result), INVALID);
        assert_eq!(open(null(), 3, &mut result), INVALID);
        assert_eq!(open(name.as_ptr().cast(), 3, null_mut()), INVALID);
        assert_eq!(open(name.as_ptr().cast(), 0x800, &mut result), INVALID);
        assert_eq!(open(name.as_ptr().cast(), 0x100, &mut result), 0xc000_00bb);
        assert_eq!(open(name.as_ptr().cast(), 0x300, &mut result), INVALID);
        assert_eq!(result, 0);
        assert_eq!(&*wdf::host().values.get(), &[("Mode".into(), "17".into())]);
    }
}

#[test]
fn the_private_interface_root_is_not_a_zw_parent() {
    unsafe {
        let create = import!("ZwCreateKey", *mut u64, u32, *const u8, u32, u64, u32, *mut u32);
        let open = import!("ZwOpenKey", *mut u64, u32, *const u8);
        for path in ["Interface", r"INTERFACE\0000000000000001"] {
            let text = wide(path);
            let name = counted(&text);
            let attrs = [48u64, 0, name.as_ptr() as u64, 0x40, 0, 0];
            let mut key = 0;
            assert_eq!(create(&mut key, 3, attrs.as_ptr().cast(), 0, 0, 0, null_mut()), INVALID);
            assert_eq!(open(&mut key, 3, attrs.as_ptr().cast()), INVALID);
            assert_eq!(key, 0);
        }
    }
}

#[test]
fn missing_interface_child_does_not_open_package_values() {
    let root = open(&register(23, "Display"));
    let text = wide("Settings");
    let name = counted(&text);
    let attrs = [48u64, root, name.as_ptr() as u64, 0x40, 0, 0];
    let mut key = 0;
    unsafe {
        let open = import!("ZwOpenKey", *mut u64, u32, *const u8);
        let create = import!("ZwCreateKey", *mut u64, u32, *const u8, u32, u64, u32, *mut u32);
        assert_eq!(open(&mut key, 3, attrs.as_ptr().cast()), NOT_FOUND);
        assert_eq!(key, 0);
        assert_eq!(create(&mut key, 3, attrs.as_ptr().cast(), 0, 0, 0, null_mut()), OK);
        let mut again = 0;
        assert_eq!(open(&mut again, 3, attrs.as_ptr().cast()), OK);
        assert_eq!(again, key);
        assert_ne!(again, wdm::KEY);
        assert_ne!(again, root);
    }
}

fn make(path: &str) -> u64 {
    let text = wide(path);
    let name = counted(&text);
    let attrs = [48u64, 0, name.as_ptr() as u64, 0x40, 0, 0];
    let mut key = 0;
    unsafe {
        let create = import!("ZwCreateKey", *mut u64, u32, *const u8, u32, u64, u32, *mut u32);
        assert_eq!(create(&mut key, 3, attrs.as_ptr().cast(), 0, 0, 0, null_mut()), OK);
    }
    key
}

#[test]
fn the_end_of_a_driver_makes_room_but_keeps_its_settings() {
    const DELETED: u32 = 0xc000_017c;
    let delete = |key| unsafe { import!("ZwDeleteKey", u64)(key) };
    let check = |path: &str| unsafe { import!("RtlCheckRegistryKey", u32, *const u16)(0, wide(path).as_ptr()) };
    let (settings, shared) = (r"\Registry\Machine\RoomSettings", r"\Registry\Machine\RoomShared");
    make(settings);
    let first = context::CURRENT.with_borrow(Clone::clone);
    let common = make(shared);
    // More starts than there are places
    for _ in 0..300 {
        context::CURRENT.set(Some(Default::default()));
        let gone = make(r"\Registry\Machine\RoomGone");
        open(&register(31, "Output"));
        assert_eq!(delete(gone), OK);
        assert_eq!(delete(gone), DELETED);
        wddm::keys::end(owner());
    }
    assert_eq!(check(settings), OK);
    // The handle of a key that two drivers have is never used again.
    assert_eq!(make(shared), common);
    assert_eq!(delete(common), OK);
    wddm::keys::end(owner());
    context::CURRENT.set(first);
    wddm::keys::end(owner());
    assert_ne!(make(shared), common);
    assert_eq!(delete(common), DELETED);
    assert_eq!(check(settings), OK);
}
