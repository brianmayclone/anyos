// SPDX-License-Identifier: MIT
//! RTL_QUERY_REGISTRY_TABLE queries on open display-driver keys.
use super::*;

const HANDLE: u32 = 0x4000_0000;
const REQUIRED: u64 = 4;
const DIRECT: u64 = 0x20;
const TYPECHECK: u64 = 0x100;
const DWORD: u32 = 4;
const MISSING: u32 = 0xc000_0034;
const MISMATCH: u32 = 0xc000_0024;
const DELETED: u32 = 0xc000_017c;
const INVALID_HANDLE: u32 = 0xc000_0008;

type Query = unsafe extern "win64" fn(u32, u64, *const u8, u64, u64) -> u32;

fn queries() -> [Query; 2] {
    unsafe {
        [
            import!("RtlQueryRegistryValues", u32, u64, *const u8, u64, u64),
            import!("RtlQueryRegistryValuesEx", u32, u64, *const u8, u64, u64),
        ]
    }
}

fn private_key(path: &str) -> u64 {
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

fn set_mode(key: u64, number: u32) -> u32 {
    let mode = wide("Mode");
    let name = counted(&mode);
    unsafe {
        let set = import!("ZwSetValueKey", u64, *const u8, u32, u32, *const u8, u32);
        set(key, name.as_ptr().cast(), 0, DWORD, number.to_le_bytes().as_ptr(), 4)
    }
}

fn direct(query: Query, key: u64, expected_type: u32, status: u32, expected: u32) {
    read_mode(query, HANDLE, key, expected_type, status, expected);
}

fn read_mode(query: Query, root: u32, key: u64, expected_type: u32, status: u32, expected: u32) {
    let name = wide("mOdE");
    let mut out = 0xfeed_beefu32;
    // One 0x38-byte Win64 entry and a zero terminator.
    let mut table = [[0u64; 7]; 2];
    table[0][1] = DIRECT | REQUIRED | TYPECHECK;
    table[0][2] = name.as_ptr() as u64;
    table[0][3] = core::ptr::addr_of_mut!(out) as u64;
    table[0][4] = u64::from(expected_type) << 24;
    unsafe {
        assert_eq!(query(root, key, table.as_ptr().cast(), 0, 0), status);
    }
    assert_eq!(out, if status == 0 { expected } else { 0xfeed_beef });
}

#[test]
fn rtl_handle_queries_distinguish_private_package_and_parameter_values() {
    let key = private_key(r"\Registry\Machine\Software\DisplayRtlHandle");
    let mut parameters = 0;
    unsafe {
        let open = import!("IoOpenDriverRegistryKey", u64, u32, u32, u32, *mut u64);
        assert_eq!(open(0x1234, 0, 0x20019, 0, &mut parameters), 0);
    }
    for query in queries() {
        direct(query, key, DWORD, MISSING, 0);
    }
    assert_eq!(set_mode(key, 42), 0);
    for query in queries() {
        direct(query, key, DWORD, 0, 42);
        direct(query, wdm::KEY, DWORD, 0, 17);
        direct(query, parameters, DWORD, 0, 17);
        direct(query, key, 1, MISMATCH, 0); // REG_SZ requested for a DWORD
        direct(query, 0xdead_beef, DWORD, INVALID_HANDLE, 0);
    }
    unsafe {
        assert_eq!(import!("ZwDeleteKey", u64)(key), 0);
    }
    for query in queries() {
        direct(query, key, DWORD, DELETED, 0);
    }
}

unsafe extern "win64" fn change_mode(
    _name: u64, kind: u32, data: u64, length: u32, context: u64, target: u64,
) -> u32 {
    if kind != DWORD || length != 4 || data == 0 || target == 0 {
        return MISMATCH;
    }
    (target as *mut u32).write((data as *const u32).read_unaligned());
    // Re-enter the store while the callback still owns its snapshot.
    set_mode(context, 51)
}

#[test]
fn rtl_handle_callback_can_write_the_queried_key() {
    let key = private_key(r"\Registry\Machine\Software\DisplayRtlCallback");
    let name = wide("Mode");
    for query in queries() {
        assert_eq!(set_mode(key, 42), 0);
        let mut seen = 0u32;
        let mut next = 0u32;
        let mut table = [[0u64; 7]; 3];
        table[0][0] = change_mode as *const () as u64;
        table[0][1] = REQUIRED;
        table[0][2] = name.as_ptr() as u64;
        table[0][3] = core::ptr::addr_of_mut!(seen) as u64;
        table[1][1] = DIRECT | REQUIRED | TYPECHECK;
        table[1][2] = name.as_ptr() as u64;
        table[1][3] = core::ptr::addr_of_mut!(next) as u64;
        table[1][4] = u64::from(DWORD) << 24;
        unsafe {
            assert_eq!(query(HANDLE, key, table.as_ptr().cast(), key, 0), 0);
        }
        assert_eq!((seen, next), (42, 51));
        direct(query, key, DWORD, 0, 51);
    }
}

#[test]
fn device_registry_values_follow_the_selected_root() {
    // Separate from the PDOs used by the creation tests.
    let pdo = 0x2240;
    crate::wddm::pcilist::select(pdo);
    let class = r"CLASS\{4D36E968-E325-11CE-BFC1-08002BE10318}\0000";
    let absolute = wide(&format!(r"\Registry\Machine\System\CurrentControlSet\Control\{class}"));
    let relative = wide(class);
    let child = wide(&format!(r"{class}\Child"));
    // The very first RTL read must already enforce the requested type.
    for query in queries() {
        read_mode(query, 2, relative.as_ptr() as u64, 1, MISMATCH, 0);
        read_mode(query, 0, absolute.as_ptr() as u64, DWORD, 0, 17);
    }
    let mut device = 0;
    let mut driver = 0;
    unsafe {
        let open = import!("IoOpenDeviceRegistryKey", u64, u32, u32, *mut u64);
        assert_eq!(open(pdo, 1, 3, &mut device), 0);
        assert_eq!(open(pdo, 2, 3, &mut driver), 0);
    }
    assert_eq!(set_mode(device, 38), 0);
    assert_eq!(set_mode(driver, 39), 0);
    for query in queries() {
        direct(query, device, DWORD, 0, 38);
        direct(query, driver, DWORD, 0, 39);
        direct(query, wdm::KEY, DWORD, 0, 17);
    }
    for (device, expected) in [(pdo, 39), (0x2244, 17)] {
        crate::wddm::pcilist::select(device);
        for query in queries() {
            read_mode(query, 0, absolute.as_ptr() as u64, DWORD, 0, expected);
            read_mode(query, 2, relative.as_ptr() as u64, DWORD, 0, expected);
            read_mode(query, 0x8000_0002, relative.as_ptr() as u64, DWORD, 0, expected);
            read_mode(query, 2, child.as_ptr() as u64, DWORD, 0, 17);
        }
    }
}

#[test]
fn legacy_path_and_handle_with_no_table() {
    let path = wide(r"\Registry\Machine\System\CurrentControlSet\Services\Example");
    let name = wide("Mode");
    let mut out = 0u32;
    let mut table = [[0u64; 7]; 2];
    table[0][1] = DIRECT | REQUIRED;
    table[0][2] = name.as_ptr() as u64;
    table[0][3] = core::ptr::addr_of_mut!(out) as u64;
    let key = private_key(r"\Registry\Machine\Software\DisplayEmptyQuery");
    for query in queries() {
        unsafe {
            assert_eq!(query(0, path.as_ptr() as u64, table.as_ptr().cast(), 0, 0), 0);
            assert_eq!(out, 17);
            assert_eq!(query(HANDLE, key, core::ptr::null(), 0, 0), 0xc000_000d);
            assert_eq!(query(HANDLE, 0x1234, table[1].as_ptr().cast(), 0, 0), INVALID_HANDLE);
        }
    }
}

const SUBKEY: u64 = 1;
const TOPKEY: u64 = 2;
const NOVALUE: u64 = 8;
const DELETE: u64 = 0x40;

#[test]
fn subkeys_restart_at_root_and_missing_branches_skip_until_a_selector() {
    let path = r"\Registry\Machine\Software\DisplayRtlBranches";
    let key = private_key(path);
    assert_eq!(set_mode(key, 73), 0);
    for (child, data) in [("A", 31), ("B", 32)] {
        assert_eq!(set_mode(private_key(&format!(r"{path}\{child}")), data), 0);
    }
    let (a, b, missing, name) = (wide("A"), wide("B"), wide("Missing"), wide("Mode"));
    let branch = |path: &[u16]| [0, SUBKEY, path.as_ptr() as u64, 0, 0, 0, 0];
    for query in queries() {
        let mut out = [0u32; 7];
        let base = out.as_mut_ptr();
        let read = |i, flag| [0, flag | DIRECT | REQUIRED | TYPECHECK, name.as_ptr() as u64,
                              base.wrapping_add(i) as u64, u64::from(DWORD) << 24, 0, 0];
        let mut table = [
            branch(&a), read(0, 0), branch(&b), read(1, 0), read(2, TOPKEY),
            branch(&missing), read(3, 0), branch(&a), read(4, 0),
            branch(&missing), read(5, 0), read(6, TOPKEY), [0; 7],
        ];
        unsafe {
            assert_eq!(query(HANDLE, key, table.as_ptr().cast(), 0, 0), 0);
            assert_eq!(out, [31, 32, 73, 0, 31, 0, 73]);
            table[0] = branch(&missing);
            table[0][1] |= REQUIRED;
            assert_eq!(query(HANDLE, key, table.as_ptr().cast(), 0, 0), MISSING);
        }
    }
}

unsafe extern "win64" fn observe(
    name: u64, kind: u32, data: u64, length: u32, context: u64, target: u64,
) -> u32 {
    if target == 0 { return MISMATCH; }
    let seen = &mut *(target as *mut Vec<u32>);
    match (kind, data, length) {
        (0, 0, 0) => seen.push(0),
        (DWORD, ptr, 4) if ptr != 0 && name != 0 => seen.push((ptr as *const u32).read_unaligned()),
        _ => return MISMATCH,
    }
    context as u32
}

#[test]
fn novalue_and_enumeration_callbacks_delete_only_after_success() {
    let key = private_key(r"\Registry\Machine\Software\DisplayRtlEnumerate");
    let other = wide("Other");
    let value = counted(&other);
    for query in queries() {
        assert_eq!(set_mode(key, 73), 0);
        let mut seen = Vec::<u32>::new();
        let callback = observe as *const () as u64;
        let target = core::ptr::addr_of_mut!(seen) as u64;
        let mut table = [[callback, NOVALUE, 0, target, 0, 0, 0], [0; 7]];
        unsafe {
            assert_eq!(query(HANDLE, key, table.as_ptr().cast(), 0, 0), 0);
            assert_eq!(seen, [0]);
            seen.clear();
            table[0][1] = DELETE;
            assert_eq!(query(HANDLE, key, table.as_ptr().cast(), MISMATCH.into(), 0), MISMATCH);
            assert_eq!(seen, [73]);
            direct(query, key, DWORD, 0, 73);
            let set = import!("ZwSetValueKey", u64, *const u8, u32, u32, *const u8, u32);
            assert_eq!(set(key, value.as_ptr().cast(), 0, DWORD, 41u32.to_le_bytes().as_ptr(), 4), 0);
            seen.clear();
            assert_eq!(query(HANDLE, key, table.as_ptr().cast(), 0, 0), 0);
            seen.sort_unstable();
            assert_eq!(seen, [41, 73]);
            direct(query, key, DWORD, MISSING, 0);
            let delete = import!("ZwDeleteValueKey", u64, *const u8);
            assert_eq!(delete(key, value.as_ptr().cast()), MISSING);
        }
    }
}

#[test]
fn named_direct_delete_preserves_the_value_on_type_error() {
    let key = private_key(r"\Registry\Machine\Software\DisplayRtlDelete");
    let name = wide("Mode");
    for query in queries() {
        assert_eq!(set_mode(key, 73), 0);
        let mut out = 0u32;
        let flags = DIRECT | REQUIRED | TYPECHECK | DELETE;
        let target = core::ptr::addr_of_mut!(out) as u64;
        let mut table = [[0, flags, name.as_ptr() as u64, target, 1 << 24, 0, 0], [0; 7]];
        unsafe {
            assert_eq!(query(HANDLE, key, table.as_ptr().cast(), 0, 0), MISMATCH);
            assert_eq!(out, 0);
            direct(query, key, DWORD, 0, 73);
            table[0][4] = u64::from(DWORD) << 24;
            assert_eq!(query(HANDLE, key, table.as_ptr().cast(), 0, 0), 0);
            assert_eq!(out, 73);
            direct(query, key, DWORD, MISSING, 0);
        }
    }
}

#[test]
fn direct_string_default_checks_type_and_capacity_before_writing() {
    let key = private_key(r"\Registry\Machine\Software\DisplayTableDefault");
    let name = wide("Absent");
    let text = wide("ABC");
    let mut table = [[0u64; 7]; 2];
    table[0][1] = DIRECT | TYPECHECK;
    table[0][2] = name.as_ptr() as u64;
    table[0][5] = text.as_ptr() as u64;
    table[0][6] = 8;
    for query in queries() {
        for (kind, room, status) in [(DWORD, 8, MISMATCH), (1, 6, 0xc000_0023), (1, 8, 0)] {
            let mut buf = [0xaaaa_u16; 4];
            let mut target = [room << 16, buf.as_mut_ptr() as u64];
            table[0][3] = target.as_mut_ptr() as u64;
            table[0][4] = (u64::from(kind) << 24) | 1;
            unsafe {
                assert_eq!(query(HANDLE, key, table.as_ptr().cast(), 0, 0), status);
            }
            if status == 0 {
                assert_eq!(&buf[..], &text[..]);
                assert_eq!(target[0], (room << 16) | 6);
            } else {
                assert_eq!(buf, [0xaaaa; 4]);
                assert_eq!(target[0], room << 16);
            }
        }
    }
}

unsafe extern "win64" fn replace_key(
    _name: u64, kind: u32, data: u64, length: u32, context: u64, target: u64,
) -> u32 {
    if kind != DWORD || length != 4 || data == 0 || target == 0 {
        return MISMATCH;
    }
    let status = import!("ZwDeleteKey", u64)(context);
    if status != 0 { return status; }
    let write = import!("RtlWriteRegistryValue", u32, *const u16, *const u16, u32, *const u8, u32);
    let status = write(0, target as *const u16, wide("Mode").as_ptr(), DWORD, 99u32.to_le_bytes().as_ptr(), 4);
    if status != 0 { return status; }
    // The callback's data must remain valid even after replacing the key.
    if (data as *const u32).read_unaligned() != 42 { return MISMATCH; }
    0
}

#[test]
fn rtl_callback_recreation_does_not_redirect_the_next_row() {
    let name = wide("Mode");
    for (i, query) in queries().into_iter().enumerate() {
        let path = format!(r"\Registry\Machine\Software\DisplayRtlReplace{i}");
        let old = private_key(&path);
        let path = wide(&path);
        assert_eq!(set_mode(old, 42), 0);
        let mut next = 0xfeed_beefu32;
        let mut table = [[0u64; 7]; 3];
        table[0][0] = replace_key as *const () as u64;
        table[0][1] = REQUIRED;
        table[0][2] = name.as_ptr() as u64;
        table[0][3] = path.as_ptr() as u64;
        table[1][1] = DIRECT | REQUIRED;
        table[1][2] = name.as_ptr() as u64;
        table[1][3] = core::ptr::addr_of_mut!(next) as u64;
        let mut new = 0;
        unsafe {
            assert_eq!(query(HANDLE, old, table.as_ptr().cast(), old, 0), DELETED);
            assert_eq!(next, 0xfeed_beef);
            let name = counted(&path);
            let attrs = [48u64, 0, name.as_ptr() as u64, 0x40, 0, 0];
            let open = import!("ZwOpenKey", *mut u64, u32, *const u8);
            assert_eq!(open(&mut new, 1, attrs.as_ptr().cast()), 0);
        }
        assert_ne!(old, new);
        assert_ne!(new, wdm::KEY);
        direct(query, old, DWORD, DELETED, 0);
        direct(query, new, DWORD, 0, 99);
    }
}

unsafe extern "win64" fn delete_mode(
    _name: u64, _kind: u32, _data: u64, _len: u32, key: u64, _target: u64,
) -> u32 {
    let name = wide("Mode");
    let value = counted(&name);
    import!("ZwDeleteValueKey", u64, *const u8)(key, value.as_ptr().cast())
}

#[test]
fn callback_can_finish_deletion_or_replace_a_value_before_the_next_row() {
    let key = private_key(r"\Registry\Machine\Software\DisplayRtlSelfDelete");
    let name = wide("Mode");
    for query in queries() {
        for (callback, expected) in [(delete_mode as *const (), 11), (change_mode as *const (), 51)] {
            assert_eq!(set_mode(key, 42), 0);
            let mut seen = 0u32;
            let mut next = 0u32;
            let fallback = 11u32;
            let mut table = [[0u64; 7]; 3];
            table[0] = [callback as u64, DELETE, name.as_ptr() as u64,
                        core::ptr::addr_of_mut!(seen) as u64, 0, 0, 0];
            table[1] = [0, DIRECT, name.as_ptr() as u64, core::ptr::addr_of_mut!(next) as u64,
                        DWORD.into(), core::ptr::addr_of!(fallback) as u64, 4];
            unsafe { assert_eq!(query(HANDLE, key, table.as_ptr().cast(), key, 0), 0); }
            assert_eq!(next, expected);
        }
    }
}
