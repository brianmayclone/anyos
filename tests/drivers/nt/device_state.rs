// SPDX-License-Identifier: MIT
//! Host calls to the NT device property and reported power state routines.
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

thread_local! { static OWNER: std::cell::Cell<usize> = const { std::cell::Cell::new(1) }; }
fn owner() -> Option<usize> {
    Some(OWNER.get())
}

#[path = "../../../drivers/nt/support/devices.rs"]
mod devices;

const MISSING: u32 = 0xc000_0034;
const SMALL: u32 = 0xc000_0023;
const INVALID: u32 = 0xc000_000d;
const UNSUPPORTED: u32 = 0xc000_00bb;
const UINT32: u32 = 7;
const PERSISTENT: u32 = 1;
const DEVICE: u32 = 1;
const KEY: [u8; 20] = [1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16, 2, 0, 0, 0];

fn write(device: u64, key: &[u8; 20], value: u32) {
    let bytes = value.to_le_bytes();
    assert_eq!(
        unsafe { devices::set_property(device, key, 0, 0, UINT32, 4, bytes.as_ptr()) },
        0
    );
}

fn read(device: u64, key: &[u8; 20]) -> Result<u32, u32> {
    let mut bytes = [0; 4];
    let (mut used, mut kind) = (0, 0);
    let status =
        unsafe { devices::get_property(device, key, 0, 0, 4, bytes.as_mut_ptr(), &mut used, &mut kind) };
    if status != 0 {
        return Err(status);
    }
    assert_eq!((used, kind), (4, UINT32));
    Ok(u32::from_le_bytes(bytes))
}

#[test]
fn short_reads_report_the_size_and_leave_the_destination_alone() {
    write(0x1000, &KEY, 0x1234_5678);
    let (mut used, mut kind) = (0, 0);
    let mut bytes = [0xa5; 4];
    unsafe {
        let out = core::ptr::null_mut();
        assert_eq!(
            devices::get_property(0x1000, &KEY, 0, 0, 0, out, &mut used, &mut kind),
            SMALL
        );
        assert_eq!(used, 4);
        used = 0;
        let out = bytes.as_mut_ptr();
        assert_eq!(
            devices::get_property(0x1000, &KEY, 0, 0, 3, out, &mut used, &mut kind),
            SMALL
        );
    }
    assert_eq!(used, 4);
    assert_eq!(bytes, [0xa5; 4]);
    assert_eq!(read(0x1000, &KEY), Ok(0x1234_5678));
}

#[test]
fn replacement_is_local_to_device_guid_and_property_id() {
    let mut other_guid = KEY;
    other_guid[15] ^= 1;
    let mut other_id = KEY;
    other_id[16] = 3;
    write(0x2000, &KEY, 1);
    assert_eq!(read(0x2100, &KEY), Err(MISSING));
    assert_eq!(read(0x2000, &other_guid), Err(MISSING));
    assert_eq!(read(0x2000, &other_id), Err(MISSING));
    write(0x2100, &KEY, 2);
    write(0x2000, &other_guid, 3);
    write(0x2000, &other_id, 4);
    write(0x2000, &KEY, 5);
    assert_eq!(read(0x2100, &KEY), Ok(2));
    assert_eq!(read(0x2000, &other_guid), Ok(3));
    assert_eq!(read(0x2000, &other_id), Ok(4));
    assert_eq!(read(0x2000, &KEY), Ok(5));
}

#[test]
fn rejected_writes_preserve_the_old_value() {
    write(0x3000, &KEY, 17);
    let bytes = 23u32.to_le_bytes();
    let data = bytes.as_ptr();
    unsafe {
        assert_eq!(
            devices::set_property(0x3000, &KEY, 0, PERSISTENT, UINT32, 4, data),
            UNSUPPORTED
        );
        assert_eq!(
            devices::set_property(0x3000, &KEY, 0, 0, UINT32, 3, data),
            INVALID
        );
    }
    assert_eq!(read(0x3000, &KEY), Ok(17));
}

#[test]
fn power_returns_the_previous_state_and_rejects_out_of_range_values() {
    for (next, previous) in [(2, 1), (3, 2), (4, 3), (0, 0), (5, 0), (1, 4)] {
        assert_eq!(devices::power_state(0x4000, DEVICE, next), previous);
    }
}

#[test]
fn reusing_a_removed_device_starts_with_default_state() {
    write(0x5000, &KEY, 11);
    write(0x5100, &KEY, 12);
    assert_eq!(devices::power_state(0x5000, DEVICE, 4), 1);
    assert_eq!(devices::power_state(0x5100, DEVICE, 3), 1);
    devices::forget(0x5000);
    assert_eq!(devices::power_state(0x5000, DEVICE, 2), 1);
    assert_eq!(devices::power_state(0x5100, DEVICE, 2), 3);
    assert_eq!(read(0x5000, &KEY), Err(MISSING));
    assert_eq!(read(0x5100, &KEY), Ok(12));
}

#[test]
fn null_data_deletes_only_the_requested_property() {
    let mut other = KEY;
    other[16] = 3;
    write(0x6000, &KEY, 7);
    write(0x6000, &other, 8);
    unsafe {
        assert_eq!(
            devices::set_property(0x6000, &KEY, 0, 0, 0, 0, core::ptr::null()),
            0
        );
    }
    assert_eq!(read(0x6000, &KEY), Err(MISSING));
    assert_eq!(read(0x6000, &other), Ok(8));
}

#[test]
fn same_guest_address_in_two_domains_is_independent() {
    write(0x7000, &KEY, 8);
    assert_eq!(devices::power_state(0x7000, DEVICE, 4), 1);
    OWNER.set(2);
    assert_eq!(read(0x7000, &KEY), Err(MISSING));
    assert_eq!(devices::power_state(0x7000, DEVICE, 3), 1);
    devices::forget(0x7000);
    OWNER.set(1);
    assert_eq!(read(0x7000, &KEY), Ok(8));
    assert_eq!(devices::power_state(0x7000, DEVICE, 1), 4);
}

#[test]
fn localized_override_and_neutral_delete() {
    let device = 0x8000;
    write(device, &KEY, 4);
    let read_local = || {
        let (mut value, mut size, mut kind) = ([0; 4], 0, 0);
        let rc = unsafe {
            devices::get_property(
                device,
                &KEY,
                0x407,
                0,
                4,
                value.as_mut_ptr(),
                &mut size,
                &mut kind,
            )
        };
        (rc, u32::from_le_bytes(value))
    };
    assert_eq!(read_local().0, MISSING);
    let bytes = 7u32.to_le_bytes();
    unsafe {
        assert_eq!(
            devices::set_property(device, &KEY, 0x407, 0, UINT32, 4, bytes.as_ptr()),
            0
        );
        assert_eq!(read_local(), (0, 7));
        assert_eq!(read(device, &KEY), Ok(4));
        assert_eq!(
            devices::set_property(device, &KEY, 0x407, 0, 0, 0, core::ptr::null()),
            0
        );
        assert_eq!(read_local().0, MISSING);
        assert_eq!(
            devices::set_property(device, &KEY, 0x407, 0, UINT32, 4, bytes.as_ptr()),
            0
        );
        assert_eq!(
            devices::set_property(device, &KEY, 0, 0, 0, 0, core::ptr::null()),
            0
        );
        assert_eq!(read(device, &KEY), Err(MISSING));
        assert_eq!(read_local(), (0, 7));
        write(device, &KEY, 5);
        assert_eq!(read_local(), (0, 7));
    }
}

#[test]
fn a_driver_that_ends_leaves_nothing() {
    OWNER.set(77);
    write(5, &KEY, 1);
    assert_eq!(devices::power_state(5, DEVICE, 4), 1);
    OWNER.set(78);
    write(5, &KEY, 2);
    devices::end(77);
    assert_eq!(read(5, &KEY), Ok(2));
    OWNER.set(77);
    assert_eq!(read(5, &KEY), Err(MISSING));
    assert_eq!(devices::power_state(5, DEVICE, 1), 1, "it starts in D0 again");
}
