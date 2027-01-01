// SPDX-License-Identifier: MIT
//! Host coverage for Win64 symbolic link handles in a driver domain.
use super::{context, field, interfaces, register, set, Text, INVALID, NOT_FOUND, OK};
use std::ptr::null_mut;

#[path = "../../../drivers/nt/system/links.rs"]
mod links;

const BAD_HANDLE: u32 = 0xc000_0008;
const DENIED: u32 = 0xc000_0022;
const BUFFER_TOO_SMALL: u32 = 0xc000_0023;
const QUERY: u32 = 1;
const CASE_INSENSITIVE: u64 = 0x40;
const TARGET: &str = r"\Device\NTPNP_PCI0002";

fn pci_name(device: u64) -> Option<String> {
    (device == 47).then(|| TARGET.into())
}

fn open(name: &Text, access: u32, flags: u64, root: u64) -> Result<u64, u32> {
    let attributes = [48u64, root, name.ptr() as u64, flags, 0, 0];
    let mut handle = 0;
    let status = unsafe { links::open(&mut handle, access, attributes.as_ptr().cast()) };
    if status != OK {
        return Err(status);
    }
    assert_ne!(handle, 0);
    Ok(handle)
}

fn active() -> Text {
    let name = register(47, &[3; 16], "", OK);
    assert_eq!(unsafe { interfaces::enable(name.ptr(), 1) }, OK);
    name
}

fn query(handle: u64, buffer: &mut [u16], returned: *mut u32) -> (u32, u16) {
    let mut out = Text {
        bytes: 0,
        capacity: (buffer.len() * 2) as u16,
        data: buffer.as_mut_ptr(),
    };
    let code = unsafe { links::query(handle, std::ptr::from_mut(&mut out).cast(), returned) };
    (code, out.bytes)
}

#[test]
fn link_open_requires_an_active_local_interface_and_query_access() {
    let name = register(47, &[3; 16], "", OK);
    assert_eq!(open(&name, QUERY, 0, 0), Err(NOT_FOUND));
    assert_eq!(unsafe { interfaces::enable(name.ptr(), 1) }, OK);
    assert_eq!(open(&name, QUERY | 2, 0, 0), Err(DENIED));
    assert_eq!(open(&name, 0, 0, 0), Err(DENIED));
    assert_eq!(open(&name, QUERY, 0, 17), Err(BAD_HANDLE));
    let mut units = name.value();
    for unit in &mut units {
        if (b'a' as u16..=b'z' as u16).contains(unit) {
            *unit -= 32;
        }
    }
    let mut upper = Text {
        bytes: name.bytes,
        capacity: name.capacity,
        data: units.as_mut_ptr(),
    };
    assert_eq!(open(&upper, QUERY, 0, 0), Err(NOT_FOUND));
    let handle = open(&upper, QUERY, CASE_INSENSITIVE, 0).unwrap();
    upper.bytes -= 2;
    assert_eq!(open(&upper, QUERY, CASE_INSENSITIVE, 0), Err(NOT_FOUND));
    assert_eq!(links::close(handle), OK);
    let unknown = register(48, &[3; 16], "", OK);
    assert_eq!(unsafe { interfaces::enable(unknown.ptr(), 1) }, OK);
    assert_eq!(open(&unknown, QUERY, 0, 0), Err(NOT_FOUND));
}

#[test]
fn returned_length_reserves_space_for_the_terminator() {
    let handle = open(&active(), QUERY, 0, 0).unwrap();
    let expected: Vec<_> = TARGET.encode_utf16().collect();
    let n = expected.len();
    let bytes = (2 * n) as u16;
    let needed = u32::from(bytes) + 2;
    let mut buffer = vec![0xaaaa; n + 2];
    let mut returned = 0;
    assert_eq!(
        query(handle, &mut buffer[..n], &mut returned).0,
        BUFFER_TOO_SMALL
    );
    assert_eq!(returned, needed);
    assert_eq!(buffer[n], 0xaaaa);
    assert_eq!(
        query(handle, &mut buffer[..n - 1], null_mut()).0,
        BUFFER_TOO_SMALL
    );
    assert_eq!(query(handle, &mut buffer[..n], null_mut()), (OK, bytes));
    assert_eq!(&buffer[..n], expected);
    assert_eq!(buffer[n], 0xaaaa);
    buffer.fill(0xaaaa);
    returned = 0;
    assert_eq!(
        query(handle, &mut buffer[..n + 1], &mut returned),
        (OK, bytes)
    );
    assert_eq!(returned, needed);
    assert_eq!(&buffer[..n], expected);
    assert_eq!(&buffer[n..], &[0, 0xaaaa]);
    assert_eq!(links::close(handle), OK);
}

#[test]
fn disabling_rejects_new_opens_and_preserves_existing_handles_until_close() {
    let name = active();
    let first = open(&name, QUERY, 0, 0).unwrap();
    let second = open(&name, QUERY, 0, 0).unwrap();
    assert_ne!(first, second);
    assert_eq!(unsafe { interfaces::enable(name.ptr(), 0) }, OK);
    assert_eq!(open(&name, QUERY, 0, 0), Err(NOT_FOUND));
    let mut data = [0; 64];
    assert_eq!(query(first, &mut data, null_mut()).0, OK);
    assert_eq!(links::close(first), OK);
    assert_eq!(query(first, &mut data, null_mut()).0, BAD_HANDLE);
    assert_eq!(links::close(first), BAD_HANDLE);
    assert_eq!(query(second, &mut data, null_mut()).0, OK);
    assert_eq!(links::close(second), OK);
}

#[test]
fn foreign_domain_cannot_open_query_or_close_another_drivers_link() {
    let name = active();
    let first = open(&name, QUERY, 0, 0).unwrap();
    let original = context::CURRENT.replace(Some(Default::default()));
    let other = open(&active(), QUERY, 0, 0).unwrap();
    let mut data = [0; 64];
    assert_eq!(open(&name, QUERY, 0, 0), Err(NOT_FOUND));
    assert_eq!(query(first, &mut data, null_mut()).0, BAD_HANDLE);
    assert_eq!(links::close(first), BAD_HANDLE);
    assert_eq!(links::close(other), OK);
    context::CURRENT.set(original);
    assert_eq!(query(first, &mut data, null_mut()).0, OK);
    assert_eq!(links::close(first), OK);
}

#[test]
fn stopping_the_domain_invalidates_outstanding_links() {
    let name = active();
    let handle = open(&name, QUERY, 0, 0).unwrap();
    assert!(links::owns(handle));
    context::domain().unwrap().stop();
    assert_eq!(query(handle, &mut [0; 64], null_mut()).0, BAD_HANDLE);
    assert_eq!(links::close(handle), BAD_HANDLE);
    assert_eq!(open(&name, QUERY, 0, 0), Err(NOT_FOUND));
}

fn text(s: &str) -> Text {
    let units: Vec<_> = s.encode_utf16().collect();
    let size = units.len() * 2;
    let data = super::memory::allocate(size).cast::<u16>();
    unsafe { data.copy_from_nonoverlapping(units.as_ptr(), units.len()) };
    Text {
        bytes: size as u16,
        capacity: size as u16,
        data,
    }
}

#[test]
fn deleted_link_handles_keep_the_old_target_after_recreation() {
    fn expect_target(handle: u64, expected: &str) {
        let mut data = [0xaaaa; 64];
        let mut used = 0;
        let units: Vec<_> = expected.encode_utf16().collect();
        let n = units.len();
        assert_eq!(query(handle, &mut data, &mut used), (OK, (2 * n) as u16));
        assert_eq!(used as usize, 2 * n + 2);
        assert_eq!(&data[..n], units);
        assert_eq!(&data[n..n + 2], &[0, 0xaaaa]);
    }

    let link = text(r"\DosDevices\Panel");
    let first = r"\Device\DisplayÖ📺";
    let next = r"\Device\DisplayB";
    let domain = context::domain().unwrap();
    let count = || domain.interfaces.lock().len();
    assert_eq!(count(), 0);
    assert_eq!(unsafe { interfaces::create_link(link.ptr(), text(first).ptr()) }, OK);
    let old = open(&link, QUERY, 0, 0).unwrap();
    let other = open(&text(r"\??\PANEL"), QUERY, CASE_INSENSITIVE, 0).unwrap();
    assert_eq!(unsafe { interfaces::delete_link(link.ptr()) }, OK);
    assert_eq!(open(&link, QUERY, 0, 0), Err(NOT_FOUND));
    assert_eq!(unsafe { interfaces::create_link(link.ptr(), text(next).ptr()) }, OK);
    let new = open(&link, QUERY, 0, 0).unwrap();
    assert_eq!(count(), 2);
    expect_target(old, first);
    assert_eq!(links::close(old), OK);
    assert_eq!(count(), 2);
    expect_target(other, first);
    assert_eq!(links::close(other), OK);
    assert_eq!(count(), 1);
    expect_target(new, next);
    assert_eq!(links::close(new), OK);
    assert_eq!(count(), 1);
    assert_eq!(unsafe { interfaces::delete_link(link.ptr()) }, OK);
    assert_eq!(count(), 0);
}

#[test]
fn largest_counted_link_target_fits_with_one_terminator() {
    let name = text(r"\DosDevices\Long");
    let target = text(&format!("\\{}", "x".repeat(32765)));
    assert_eq!(unsafe { interfaces::create_link(name.ptr(), target.ptr()) }, OK);
    let handle = open(&name, QUERY, 0, 0).unwrap();
    let mut buffer = vec![0xaaaa; 32768];
    let mut needed = 0;
    assert_eq!(query(handle, &mut buffer[..32766], &mut needed).0, BUFFER_TOO_SMALL);
    assert_eq!(needed, 65534);
    assert_eq!(query(handle, &mut buffer[..32767], &mut needed), (OK, 65532));
    assert_eq!(&buffer[32765..], &[b'x' as u16, 0, 0xaaaa]);
    assert_eq!(links::close(handle), OK);
    assert_eq!(unsafe { interfaces::delete_link(name.ptr()) }, OK);
}
