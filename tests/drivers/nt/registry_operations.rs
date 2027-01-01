// SPDX-License-Identifier: MIT
//! Cross-check the display driver's model through the RTL and Zw entry points.
use super::*;

const BASIC: u32 = 0;
const FULL: u32 = 2;
const NAME: u32 = 3;
const SERVICES: u32 = 1;
const HANDLE: u32 = 0x4000_0000;
const DWORD: u32 = 4;
const INVALID_HANDLE: u32 = 0xc000_0008;
const INVALID: u32 = 0xc000_000d;
const SMALL: u32 = 0xc000_0023;
const MISSING: u32 = 0xc000_0034;
const CANNOT_DELETE: u32 = 0xc000_0121;
const DELETED: u32 = 0xc000_017c;

fn create(path: &str) -> u64 {
    let path = wide(path);
    let name = counted(&path);
    let attrs = [48u64, 0, name.as_ptr() as u64, 0x40, 0, 0];
    let (mut key, mut made) = (0, 0);
    unsafe {
        let create = import!("ZwCreateKey", *mut u64, u32, *const u8, u32, u64, u32, *mut u32);
        assert_eq!(create(&mut key, 3, attrs.as_ptr().cast(), 0, 0, 0, &mut made), 0);
    }
    assert_eq!(made, 1);
    assert_ne!(key, wdm::KEY);
    key
}

fn word(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn query(key: u64, class: u32, length: usize) -> Vec<u8> {
    let mut buffer = vec![0xa5; length + 8];
    let mut used = 0;
    unsafe {
        let get = import!("ZwQueryKey", u64, u32, *mut u8, u32, *mut u32);
        assert_eq!(get(key, class, core::ptr::null_mut(), 0, &mut used), SMALL);
        assert_eq!(used as usize, length);
        used = 0;
        assert_eq!(get(key, class, buffer.as_mut_ptr(), 1, &mut used), SMALL);
        assert_eq!(used as usize, length);
        assert!(buffer.iter().all(|&b| b == 0xa5));
        used = 0;
        assert_eq!(get(key, class, buffer.as_mut_ptr(), length as u32, &mut used), 0);
    }
    assert_eq!(used as usize, length);
    assert_eq!(buffer[length..], [0xa5; 8]);
    buffer.truncate(length);
    buffer
}

fn check_name(key: u64, class: u32, text: &str) {
    let header = if class == BASIC { 16 } else { 4 };
    let expected: Vec<_> = text.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let data = query(key, class, header + expected.len());
    assert_eq!(word(&data, header - 4) as usize, expected.len());
    assert_eq!(data[header..], expected);
}

#[test]
fn basic_name_is_the_leaf_and_name_is_the_full_path_without_terminator() {
    let key = create(r"\Registry\Machine\VideoProbe\MiXeD");
    check_name(key, BASIC, "mixed");
    check_name(key, NAME, r"\registry\machine\videoprobe\mixed");
}

#[test]
fn full_information_counts_direct_children_and_ignores_matching_prefixes() {
    let key = create(r"\Registry\Machine\PanelGroup");
    create(r"\Registry\Machine\PanelGroup\Gpu");
    create(r"\Registry\Machine\PanelGroup\Gpu\DisplayLink");
    create(r"\Registry\Machine\PanelGroup\Output");
    create(r"\Registry\Machine\PanelGroup2\NotAChild");
    let full = query(key, FULL, 44);
    assert_eq!(word(&full, 20), 2);
    assert_eq!(word(&full, 24), 12); // Output in UTF-16
    assert_eq!(word(&full, 32), 0);
}

#[test]
fn delete_rejects_children_and_recreation_never_revives_an_old_handle() {
    let path = r"\Registry\Machine\AdapterBranch";
    let key = create(path);
    let child = create(r"\Registry\Machine\AdapterBranch\Child");
    let sibling = create(r"\Registry\Machine\AdapterBranchOther");
    unsafe {
        let delete = import!("ZwDeleteKey", u64);
        let check = import!("RtlCheckRegistryKey", u32, *const u16);
        let get = import!("ZwQueryKey", u64, u32, *mut u8, u32, *mut u32);
        assert_eq!(delete(key), CANNOT_DELETE);
        assert_eq!(check(0, wide(path).as_ptr()), 0);
        assert_eq!(delete(child), 0);
        assert_eq!(word(&query(key, FULL, 44), 20), 0);
        assert_eq!(delete(key), 0);
        assert_eq!(check(0, wide(path).as_ptr()), MISSING);
        let fresh = create(path);
        assert_ne!(key, fresh);
        let mut data = [0; 128];
        let mut used = 0;
        for old in [key, child] {
            assert_eq!(get(old, NAME, data.as_mut_ptr(), 128, &mut used), DELETED);
        }
        check_name(fresh, BASIC, "adapterbranch");
        check_name(sibling, BASIC, "adapterbranchother");
    }
}

#[test]
fn rtl_writes_by_path_and_handle_update_the_same_dword() {
    let key = create(r"\Registry\Machine\System\CurrentControlSet\Services\DwordProbe");
    let relative = wide("DWORDprobe");
    let name = wide("MoDe");
    let changed = wide("mode");
    let counted_name = counted(&changed);
    unsafe {
        let write = import!("RtlWriteRegistryValue", u32, *const u16, *const u16, u32, *const u8, u32);
        let remove = import!("ZwDeleteValueKey", u64, *const u8);
        for (root, path, value_name, value) in [
            (SERVICES, relative.as_ptr(), name.as_ptr(), 17u32),
            (HANDLE, key as *const u16, changed.as_ptr(), 0xfedc_ba98),
        ] {
            assert_eq!(write(root, path, value_name, DWORD, value.to_le_bytes().as_ptr(), 4), 0);
            let read = import!("ZwQueryValueKey", u64, *const u8, u32, *mut u8, u32, *mut u32);
            let mut buf = [0; 16];
            let mut used = 0;
            assert_eq!(read(key, counted_name.as_ptr().cast(), 2, buf.as_mut_ptr(), 16, &mut used), 0);
            assert_eq!((used, word(&buf, 12)), (16, value));
            let full = query(key, FULL, 44);
            assert_eq!(word(&full, 32), 1);
            assert_eq!(word(&full, 36), 8); // MoDe in UTF-16
            assert_eq!(word(&full, 40), 4);
        }
        assert_eq!(remove(key, counted_name.as_ptr().cast()), 0);
        assert_eq!(remove(key, counted_name.as_ptr().cast()), MISSING);
        let full = query(key, FULL, 44);
        assert_eq!(&full[32..44], &[0; 12]);
        assert_eq!(&*wdf::host().values.get(), &[("Mode".into(), "17".into())]);
    }
}

#[test]
fn invalid_requests_leave_private_and_package_keys_unchanged() {
    let key = create(r"\Registry\Machine\InvalidProbe");
    let path = wide("InvalidProbe");
    let name = wide("Mode");
    let bytes = 7u32.to_le_bytes();
    unsafe {
        let write = import!("RtlWriteRegistryValue", u32, *const u16, *const u16, u32, *const u8, u32);
        let delete = import!("ZwDeleteKey", u64);
        let get = import!("ZwQueryKey", u64, u32, *mut u8, u32, *mut u32);
        let mut data = [0; 64];
        let mut used = 0;
        let foreign = 0xdead_beef;
        assert_eq!(delete(foreign), INVALID_HANDLE);
        assert_eq!(get(foreign, FULL, data.as_mut_ptr(), 64, &mut used), INVALID_HANDLE);
        assert_eq!(write(HANDLE, foreign as *const u16, name.as_ptr(), DWORD, bytes.as_ptr(), 4), INVALID_HANDLE);
        assert_eq!(write(6, path.as_ptr(), name.as_ptr(), DWORD, bytes.as_ptr(), 4), INVALID);
        assert_eq!(write(HANDLE, key as *const u16, name.as_ptr(), DWORD, core::ptr::null(), 4), INVALID);
        assert_eq!(word(&query(key, FULL, 44), 32), 0);
        assert_eq!(&*wdf::host().values.get(), &[("Mode".into(), "17".into())]);
    }
}

#[test]
fn short_node_result_and_non_integer_value_lengths() {
    let key = create(r"\Registry\Machine\PartialNode");
    let name = wide("Value");
    let mut buffer = [0xaa; 32];
    let mut used = 0;
    unsafe {
        let get = import!("ZwQueryKey", u64, u32, *mut u8, u32, *mut u32);
        assert_eq!(get(key, 1, buffer.as_mut_ptr(), 27, &mut used), 0x8000_0005);
        assert_eq!(used, 24 + 22);
        assert_eq!(word(&buffer, 20), 22);
        assert_eq!(&buffer[24..], &[b'p', 0, b'a', 0xaa, 0xaa, 0xaa, 0xaa, 0xaa]);
        let write = import!("RtlWriteRegistryValue", u32, *const u16, *const u16, u32, *const u8, u32);
        let put = |kind, data: &[u8]| write(HANDLE, key as *const u16, name.as_ptr(), kind,
                                            data.as_ptr(), data.len() as u32);
        assert_eq!(put(3, &[0, 0xff, 7]), 0);
        assert_eq!(word(&query(key, FULL, 44), 40), 3);
        assert_eq!(put(1, b"a\0b\0\0\0"), 0);
        assert_eq!(word(&query(key, FULL, 44), 40), 6);
        assert_eq!(put(1, b"1\0\0\0"), 0xc000_00bb);
        assert_eq!(put(1, b"a\0"), INVALID);
        assert_eq!(put(4, &[1, 2]), INVALID);
        assert_eq!(word(&query(key, FULL, 44), 40), 6);
    }
}

#[test]
fn deleted_parents_cannot_be_reopened_or_used_for_relative_creation() {
    let path = r"\Registry\Machine\GapProbe";
    let key = create(path);
    let deep = create(r"\Registry\Machine\GapProbe\Missing\Deep");
    let full = wide(path);
    let full_name = counted(&full);
    let attrs = [48u64, 0, full_name.as_ptr() as u64, 0x40, 0, 0];
    let child = wide("Another");
    let leaf = counted(&child);
    let relative = [48u64, key, leaf.as_ptr() as u64, 0x40, 0, 0];
    let mut result = 0;
    unsafe {
        let delete = import!("ZwDeleteKey", u64);
        let open = import!("ZwOpenKey", *mut u64, u32, *const u8);
        let make = import!("ZwCreateKey", *mut u64, u32, *const u8, u32, u64, u32, *mut u32);
        let write = import!("RtlWriteRegistryValue", u32, *const u16, *const u16, u32, *const u8, u32);
        assert_eq!(delete(key), CANNOT_DELETE);
        assert_eq!(delete(deep), 0);
        assert_eq!(delete(key), 0);
        assert_eq!(open(&mut result, 3, attrs.as_ptr().cast()), MISSING);
        let replacement = create(path);
        assert_eq!(make(&mut result, 3, relative.as_ptr().cast(), 0, 0, 0, core::ptr::null_mut()), INVALID);
        assert_eq!(write(HANDLE, key as *const u16, child.as_ptr(), DWORD, [0; 4].as_ptr(), 4), DELETED);
        assert_eq!(result, 0);
        assert_eq!(word(&query(replacement, FULL, 44), 32), 0);
    }
}

#[test]
fn rtl_write_makes_a_missing_key_but_only_for_a_right_value() {
    let path = r"\Registry\Machine\System\CurrentControlSet\Services\FreshProbe";
    let (relative, name) = (wide("FreshProbe"), wide("Mode"));
    unsafe {
        let write = import!("RtlWriteRegistryValue", u32, *const u16, *const u16, u32, *const u8, u32);
        let check = import!("RtlCheckRegistryKey", u32, *const u16);
        let delete = import!("RtlDeleteRegistryValue", u32, *const u16, *const u16);
        let put = |bytes| write(SERVICES, relative.as_ptr(), name.as_ptr(), DWORD, 5u32.to_le_bytes().as_ptr(), bytes);
        assert_eq!(put(2), INVALID);
        assert_eq!(delete(SERVICES, relative.as_ptr(), name.as_ptr()), MISSING);
        assert_eq!(check(0, wide(path).as_ptr()), MISSING);
        assert_eq!(put(4), 0);
        assert_eq!(check(0, wide(path).as_ptr()), 0);
        let full = wide(path);
        let full_name = counted(&full);
        let attrs = [48u64, 0, full_name.as_ptr() as u64, 0x40, 0, 0];
        let mut key = 0;
        assert_eq!(import!("ZwOpenKey", *mut u64, u32, *const u8)(&mut key, 3, attrs.as_ptr().cast()), 0);
        assert_eq!(word(&query(key, FULL, 44), 32), 1);
    }
}

const DRIVER: u64 = 0x1234;
const KEY_READ: u32 = 0x20019;
const DENIED: u32 = 0xc000_0022;
const UNSUPPORTED: u32 = 0xc000_00bb;

#[test]
fn driver_key_rejects_bad_requests_without_publishing_a_handle() {
    unsafe {
        let open = import!("IoOpenDriverRegistryKey", u64, u32, u32, u32, *mut u64);
        assert_eq!(open(DRIVER, 0, KEY_READ, 0, core::ptr::null_mut()), INVALID);
        for (driver, kind, access, flags, status) in [
            (DRIVER, 1, KEY_READ, 0, UNSUPPORTED),
            (DRIVER, 2, KEY_READ, 0, UNSUPPORTED),
            (DRIVER, 3, KEY_READ, 0, INVALID),
            (DRIVER, 0, KEY_READ, 1, INVALID),
            (DRIVER + 1, 0, KEY_READ, 0, INVALID),
            (0, 0, KEY_READ, 0, INVALID),
            (DRIVER, 0, 0, 0, UNSUPPORTED),
            (DRIVER, 0, 8, 0, UNSUPPORTED),
            (DRIVER, 0, KEY_READ | 0x100, 0, UNSUPPORTED),
            (DRIVER, 0, KEY_READ | 0x300, 0, INVALID),
            (DRIVER, 0, 2, 0, DENIED), // KEY_SET_VALUE
            (DRIVER, 0, KEY_READ | 4, 0, DENIED), // KEY_CREATE_SUB_KEY
            (DRIVER, 0, 0x10000, 0, DENIED), // DELETE
        ] {
            let mut out = 0xfeed_beef_1234_5678;
            assert_eq!(open(driver, kind, access, flags, &mut out), status,
                       "driver={driver:x}, kind={kind}, access={access:x}, flags={flags}");
            assert_eq!(out, 0xfeed_beef_1234_5678);
        }
    }
}

#[test]
fn driver_parameters_remain_readable_and_unchanged_after_denied_writes() {
    let name = wide("mOdE");
    let counted_name = counted(&name);
    let value = counted_name.as_ptr().cast();
    let data = 42u32.to_le_bytes();
    unsafe {
        let open = import!("IoOpenDriverRegistryKey", u64, u32, u32, u32, *mut u64);
        let read = import!("ZwQueryValueKey", u64, *const u8, u32, *mut u8, u32, *mut u32);
        let set = import!("ZwSetValueKey", u64, *const u8, u32, u32, *const u8, u32);
        let remove = import!("ZwDeleteValueKey", u64, *const u8);
        let delete = import!("ZwDeleteKey", u64);
        let rtl_set = import!("RtlWriteRegistryValue", u32, *const u16, *const u16, u32, *const u8, u32);
        let rtl_remove = import!("RtlDeleteRegistryValue", u32, *const u16, *const u16);
        let mut key = 0;
        assert_eq!(open(DRIVER, 0, KEY_READ, 0, &mut key), 0);
        assert_ne!(key, 0);
        assert_ne!(key, wdm::KEY);
        let attrs = [48u64, key, value as u64, 0x40, 0, 0];
        let mut sub = 0;
        let create = import!("ZwCreateKey", *mut u64, u32, *const u8, u32, u64, u32, *mut u32);
        assert_eq!(create(&mut sub, 3, attrs.as_ptr().cast(), 0, 0, 0, core::ptr::null_mut()), DENIED);
        assert_eq!(sub, 0);
        let check_mode = || {
            let mut buf = [0; 16];
            let mut used = 0;
            assert_eq!(read(key, value, 2, buf.as_mut_ptr(), 16, &mut used), 0);
            assert_eq!((used, word(&buf, 4), word(&buf, 8), word(&buf, 12)), (16, DWORD, 4, 17));
        };
        check_mode();
        assert_eq!(set(key, value, 0, DWORD, data.as_ptr(), 4), DENIED);
        assert_eq!(remove(key, value), DENIED);
        assert_eq!(delete(key), DENIED);
        let handle = key as *const u16;
        assert_eq!(rtl_set(HANDLE, handle, name.as_ptr(), DWORD, data.as_ptr(), 4), DENIED);
        assert_eq!(rtl_remove(HANDLE, handle, name.as_ptr()), DENIED);
        check_mode();
        assert_eq!(&*wdf::host().values.get(), &[("Mode".into(), "17".into())]);
        // A later write to the legacy package view leaves the initial values intact.
        assert_eq!(set(wdm::KEY, value, 0, DWORD, data.as_ptr(), 4), 0);
        check_mode();
        let original = wdf::host().parameters.rtl(HANDLE, key).unwrap().unwrap();
        assert_eq!(original, [("Mode".into(), "17".into())]);
        assert_eq!(wdf::host().parameters.rtl(HANDLE, wdm::KEY), Ok(None));
        let enumerate = import!("ZwEnumerateValueKey", u64, u32, u32, *mut u8, u32, *mut u32);
        let mut buf = [0; 16];
        let mut used = 0;
        assert_eq!(enumerate(key, 0, 2, buf.as_mut_ptr(), 16, &mut used), 0);
        assert_eq!((used, word(&buf, 12)), (16, 17));
        assert_eq!(set(wdm::KEY, value, 0, DWORD, 17u32.to_le_bytes().as_ptr(), 4), 0);
    }
}

const PDO: u64 = 0x2244;

#[test]
fn device_key_errors_leave_output_untouched() {
    unsafe {
        let open = import!("IoOpenDeviceRegistryKey", u64, u32, u32, *mut u64);
        assert_eq!(open(PDO, 1, KEY_READ, core::ptr::null_mut()), INVALID);
        let mut unchanged = 92;
        crate::wddm::pcilist::select(0);
        assert_eq!(open(PDO, 1, KEY_READ, &mut unchanged), INVALID);
        crate::wddm::pcilist::select(PDO);
        assert_eq!(open(PDO, 1, KEY_READ | 0x300, &mut unchanged), INVALID);
        assert_eq!(open(PDO, 2, KEY_READ | 0x100, &mut unchanged), UNSUPPORTED);
        assert_eq!(unchanged, 92);
        for (device, kind, status) in [
            (PDO, 0, INVALID),
            (PDO, 3, INVALID),
            (PDO, 4, INVALID),
            (PDO, 7, INVALID),
            (PDO, 8, INVALID),
            (PDO, 5, UNSUPPORTED),
            (PDO, 6, UNSUPPORTED),
            (PDO + 1, 1, INVALID),
            (PDO + 1, 2, INVALID),
            (0, 1, INVALID),
        ] {
            let mut out = 0xfeed_beef_1234_5678;
            assert_eq!(open(device, kind, KEY_READ, &mut out), status,
                       "device={device:x}, kind={kind}");
            assert_eq!(out, 0xfeed_beef_1234_5678);
        }
    }
}

#[test]
fn device_roots_start_with_package_values_then_diverge_by_pdo_and_kind() {
    let name = wide("Mode");
    let counted_name = counted(&name);
    let value = counted_name.as_ptr().cast();
    let probe = wide("DeviceMarker");
    let probe_name = counted(&probe);
    let marker_name = probe_name.as_ptr().cast();
    let child = wide("Child");
    let leaf = counted(&child);
    unsafe {
        let open = import!("IoOpenDeviceRegistryKey", u64, u32, u32, *mut u64);
        let create = import!("ZwCreateKey", *mut u64, u32, *const u8, u32, u64, u32, *mut u32);
        let reopen = import!("ZwOpenKey", *mut u64, u32, *const u8);
        let read = import!("ZwQueryValueKey", u64, *const u8, u32, *mut u8, u32, *mut u32);
        let set = import!("ZwSetValueKey", u64, *const u8, u32, u32, *const u8, u32);
        for access in [3, KEY_READ] {
            for device in [PDO, PDO + 1] {
                crate::wddm::pcilist::select(device);
                for kind in [1, 2] {
                    let (mut root, mut sub) = (0, 0);
                    assert_eq!(open(device, kind, access, &mut root), 0);
                    assert_ne!(root, 0);
                    assert_ne!(root, wdm::KEY);
                    let attrs = [48u64, root, leaf.as_ptr() as u64, 0x40, 0, 0];
                    let path = attrs.as_ptr().cast();
                    if access == 3 {
                        let mut made = 0;
                        assert_eq!(create(&mut sub, access, path, 0, 0, 0, &mut made), 0);
                        assert_eq!(made, 1);
                    } else {
                        assert_eq!(reopen(&mut sub, access, path), 0);
                    }
                    let marker = (device as u32) * 100 + kind * 10;
                    for (key, expected) in [(root, marker), (sub, marker + 1)] {
                        let mut buf = [0; 16];
                        let mut used = 0;
                        let mode = read(key, value, 2, buf.as_mut_ptr(), 16, &mut used);
                        if key == root {
                            assert_eq!(mode, 0);
                            assert_eq!((used, word(&buf, 12)), (16, 17));
                        } else {
                            assert_eq!(mode, MISSING);
                        }
                        let status = read(key, marker_name, 2, buf.as_mut_ptr(), 16, &mut used);
                        if access == 3 {
                            assert_eq!(status, MISSING);
                            let data = expected.to_le_bytes();
                            assert_eq!(set(key, marker_name, 0, DWORD, data.as_ptr(), 4), 0);
                        } else {
                            assert_eq!(status, 0);
                            assert_eq!((used, word(&buf, 4), word(&buf, 8), word(&buf, 12)),
                                       (16, DWORD, 4, expected));
                        }
                    }
                }
            }
        }
        crate::wddm::pcilist::select(PDO);
        assert_eq!(&*wdf::host().values.get(), &[("Mode".into(), "17".into())]);
    }
}

#[test]
fn absolute_software_root_and_pdo_refer_to_the_same_settings() {
    crate::wddm::pcilist::select(PDO + 2);
    let path = wide(r"\Registry\Machine\System\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}\0006");
    let full = counted(&path);
    let attrs = [48u64, 0, full.as_ptr() as u64, 0x40, 0, 0];
    let child = wide("Absent");
    let leaf = counted(&child);
    let mut named = 0;
    let mut device_key = 0;
    unsafe {
        let open = import!("IoOpenDeviceRegistryKey", u64, u32, u32, *mut u64);
        let reopen = import!("ZwOpenKey", *mut u64, u32, *const u8);
        assert_eq!(reopen(&mut named, KEY_READ, attrs.as_ptr().cast()), 0);
        assert_eq!(open(PDO + 2, 2, KEY_READ, &mut device_key), 0);
        assert_eq!(named, device_key);
        for kind in [1, 2] {
            assert_eq!(open(PDO + 2, kind, KEY_READ, &mut device_key), 0);
            let attrs = [48u64, device_key, leaf.as_ptr() as u64, 0x40, 0, 0];
            let mut out = 42;
            assert_eq!(reopen(&mut out, KEY_READ, attrs.as_ptr().cast()), MISSING);
            assert_eq!(out, 42);
        }
    }
    crate::wddm::pcilist::select(PDO);
}

#[test]
fn rtl_first_creation_keeps_driver_defaults() {
    let name = wide("Mode");
    let value = counted(&name);
    unsafe {
        let open = import!("IoOpenDeviceRegistryKey", u64, u32, u32, *mut u64);
        let create = import!("RtlCreateRegistryKey", u32, *const u16);
        let write = import!("RtlWriteRegistryValue", u32, *const u16, *const u16, u32, *const u8, u32);
        let read = import!("ZwQueryValueKey", u64, *const u8, u32, *mut u8, u32, *mut u32);
        for n in [1, 2] {
            let device = 0x2240 + n;
            crate::wddm::pcilist::select(device);
            let path = wide(&format!(r"Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{n:04}"));
            if n == 1 {
                assert_eq!(create(2, path.as_ptr()), 0);
            } else {
                assert_eq!(write(2, path.as_ptr(), wide("Other").as_ptr(), DWORD, [0; 4].as_ptr(), 4), 0);
            }
            let mut key = 0;
            assert_eq!(open(device, 2, KEY_READ, &mut key), 0);
            let mut buf = [0; 16];
            let mut used = 0;
            assert_eq!(read(key, value.as_ptr().cast(), 2, buf.as_mut_ptr(), 16, &mut used), 0);
            assert_eq!(word(&buf, 12), 17);
        }
    }
    crate::wddm::pcilist::select(PDO);
}

#[test]
fn relative_creation_under_display_class_seeds_the_matching_instance() {
    crate::wddm::pcilist::select(0x2243);
    let parent = create(r"\Registry\Machine\System\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}");
    let leaf = wide("0003");
    let name = counted(&leaf);
    let attrs = [48u64, parent, name.as_ptr() as u64, 0x40, 0, 0];
    let mut key = 0;
    unsafe {
        let make = import!("ZwCreateKey", *mut u64, u32, *const u8, u32, u64, u32, *mut u32);
        assert_eq!(make(&mut key, 3, attrs.as_ptr().cast(), 0, 0, 0, core::ptr::null_mut()), 0);
        let mut own = 0;
        assert_eq!(import!("IoOpenDeviceRegistryKey", u64, u32, u32, *mut u64)(0x2243, 2, 3, &mut own), 0);
        assert_eq!(own, key);
        assert_eq!(word(&query(own, FULL, 44), 32), 1);
    }
    crate::wddm::pcilist::select(PDO);
}

#[test]
fn the_next_driver_of_a_device_gets_the_settings_of_its_own_package() {
    let name = wide("Mode");
    let value = counted(&name);
    // Of 7, no other test
    crate::wddm::pcilist::select(0x2247);
    unsafe {
        let open = import!("IoOpenDeviceRegistryKey", u64, u32, u32, *mut u64);
        let read = import!("ZwQueryValueKey", u64, *const u8, u32, *mut u8, u32, *mut u32);
        let set = import!("ZwSetValueKey", u64, *const u8, u32, u32, *const u8, u32);
        let mode = |kind| {
            let (mut key, mut buf, mut used) = (0, [0; 16], 0);
            assert_eq!(open(0x2247, kind, 3, &mut key), 0);
            assert_eq!(read(key, value.as_ptr().cast(), 2, buf.as_mut_ptr(), 16, &mut used), 0);
            (key, word(&buf, 12))
        };
        for kind in [1, 2] {
            let (key, _) = mode(kind);
            assert_eq!(set(key, value.as_ptr().cast(), 0, DWORD, 9u32.to_le_bytes().as_ptr(), 4), 0);
            assert_eq!(mode(kind).1, 9);
        }
        crate::wddm::keys::end(crate::system::owner());
        for kind in [1, 2] {
            assert_eq!(mode(kind).1, 17);
        }
    }
    crate::wddm::pcilist::select(PDO);
}

/// AMD's driver opens its settings with GENERIC_READ.
#[test]
fn generic_rights_count_as_those_of_a_key() {
    const GENERIC_READ: u32 = 1 << 31;
    const GENERIC_WRITE: u32 = 1 << 30;
    const GENERIC_ALL: u32 = 1 << 28;
    unsafe {
        crate::wddm::pcilist::select(PDO);
        let device = import!("IoOpenDeviceRegistryKey", u64, u32, u32, *mut u64);
        for access in [GENERIC_READ, GENERIC_WRITE, GENERIC_ALL, GENERIC_READ | KEY_READ] {
            let (mut key, mut plain) = (0, 0);
            assert_eq!(device(PDO, 2, access, &mut key), 0, "{access:x}");
            assert_eq!(device(PDO, 2, KEY_READ, &mut plain), 0);
            assert_eq!(key, plain);
        }
        let mut key = 0;
        assert_eq!(device(PDO, 2, GENERIC_READ | 0x100, &mut key), UNSUPPORTED);
        // The parameters of a driver stay as they are.
        let driver = import!("IoOpenDriverRegistryKey", u64, u32, u32, u32, *mut u64);
        assert_eq!(driver(DRIVER, 0, GENERIC_READ, 0, &mut key), 0);
        let mut unchanged = 92;
        assert_eq!(driver(DRIVER, 0, GENERIC_WRITE, 0, &mut unchanged), 0xc000_0022);
        assert_eq!(driver(DRIVER, 0, GENERIC_ALL, 0, &mut unchanged), 0xc000_0022);
        assert_eq!(unchanged, 92);
    }
}
