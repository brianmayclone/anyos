// SPDX-License-Identifier: MIT
//! The access check for Windows drivers, called on the host as a driver calls it
extern crate alloc;
#[macro_export]
macro_rules! serial_println { ($($t:tt)*) => {}; }
use std::cell::Cell;
thread_local!(static SYSTEM: Cell<bool> = const { Cell::new(false) });
mod context {
    pub fn moving<T>(_: *const u8, _: *const u8, _: usize, run: impl FnOnce() -> T) -> T {
        run()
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
#[path = "../../../drivers/nt/access.rs"]
mod access;
#[path = "../../../drivers/nt/wddm/identity.rs"]
mod identity;
#[path = "../../../drivers/nt/rtl.rs"]
mod rtl;
mod wddm {
    use super::{access::Caller, identity::{sids, Who}};
    pub fn caller() -> Caller {
        let system = super::SYSTEM.get();
        Caller { system, sids: sids(if system { Who::System } else { Who::User }), level: if system { 0x4000 } else { 0x2000 } }
    }
}

const DENIED: u32 = 0xc000_0022;
const MAXIMUM: u32 = 0x200_0000;
const READ: u32 = 1 << 31;
const WRITE: u32 = 1 << 30;
/// Read, write, execute, all of an object of this test
const MAPPING: [u32; 4] = [0x2_0001, 0x2_0002, 0x2_0004, 0xf_0007];

fn sid(authority: u8, parts: &[u32]) -> Vec<u8> {
    let mut s = vec![1, parts.len() as u8, 0, 0, 0, 0, 0, authority];
    parts.iter().for_each(|p| s.extend(p.to_le_bytes()));
    s
}
fn users() -> Vec<u8> { sid(5, &[32, 545]) }
fn admins() -> Vec<u8> { sid(5, &[32, 544]) }
fn everyone() -> Vec<u8> { sid(1, &[0]) }

/// A list with (kind, flags, mask, identifier)
fn list(entries: &[(u8, u8, u32, Vec<u8>)]) -> Vec<u8> {
    let mut body = Vec::new();
    for (kind, flags, mask, sid) in entries {
        body.extend([*kind, *flags]);
        body.extend((8 + sid.len() as u16).to_le_bytes());
        body.extend(mask.to_le_bytes());
        body.extend(sid);
    }
    let mut out = vec![2, 0];
    out.extend((8 + body.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend([0, 0]);
    out.extend(body);
    out
}
/// A self-relative descriptor: owner, audit list, access list
fn descriptor(owner: Option<Vec<u8>>, sacl: Option<Vec<u8>>, dacl: Option<Vec<u8>>) -> Vec<u8> {
    let control = 0x8004u16 | if sacl.is_some() { 0x10 } else { 0 };
    let mut d = vec![1, 0];
    d.extend(control.to_le_bytes());
    d.resize(20, 0);
    for (at, part) in [(4, owner), (12, sacl), (16, dacl)] {
        if let Some(part) = part {
            let offset = d.len() as u32;
            d[at..at + 4].copy_from_slice(&offset.to_le_bytes());
            d.extend(part);
        }
    }
    d
}
fn ask_as(mode: u8, d: *const u8, want: u32, before: u32) -> Result<u32, u32> {
    type F = unsafe extern "win64" fn(*const u8, u64, u8, u32, u32, *mut u64, *const [u32; 4], u8, *mut u32, *mut u32) -> u8;
    let f: F = unsafe { std::mem::transmute(access::find("SeAccessCheck").unwrap()) };
    let (mut privileges, mut granted, mut status) = (9, 9, 9);
    let yes = unsafe { f(d, 0, 0, want, before, &mut privileges, &MAPPING, mode, &mut granted, &mut status) };
    assert_eq!(privileges, 0);
    if yes != 0 {
        assert_eq!(status, 0);
        Ok(granted)
    } else {
        assert_eq!(granted, 0);
        Err(status)
    }
}
fn ask(d: &[u8], want: u32) -> Result<u32, u32> {
    ask_as(1, d.as_ptr(), want, 0)
}

#[test]
fn a_list_decides_for_programs() {
    let d = descriptor(Some(admins()), None, Some(list(&[(0, 0, 0xf_0007, admins()), (0, 0, 0x2_0001, users())])));
    assert_eq!(ask(&d, READ), Ok(0x2_0001));
    assert_eq!(ask(&d, 1), Ok(1));
    assert_eq!(ask(&d, READ | WRITE), Err(DENIED));
    assert_eq!(ask(&d, MAXIMUM), Ok(0x2_0001));
    SYSTEM.set(true);
    assert_eq!(ask(&d, WRITE), Ok(0x2_0002));
    assert_eq!(ask(&d, MAXIMUM), Ok(0xf_0007));
}

#[test]
fn the_order_of_entries_counts() {
    let (no, yes) = ((1, 0, 2, users()), (0, 0, 3, everyone()));
    assert_eq!(ask(&descriptor(None, None, Some(list(&[no.clone(), yes.clone()]))), 2), Err(DENIED));
    assert_eq!(ask(&descriptor(None, None, Some(list(&[no.clone(), yes.clone()]))), MAXIMUM), Ok(1));
    assert_eq!(ask(&descriptor(None, None, Some(list(&[yes, no]))), 2), Ok(2));
    // Only for what is made inside, and a general right in an entry
    assert_eq!(ask(&descriptor(None, None, Some(list(&[(0, 8, 3, everyone())]))), 1), Err(DENIED));
    assert_eq!(ask(&descriptor(None, None, Some(list(&[(0, 0, READ, everyone())]))), 1), Ok(1));
}

#[test]
fn no_list_is_not_an_empty_one() {
    assert_eq!(ask(&descriptor(None, None, None), WRITE), Ok(0x2_0002));
    assert_eq!(ask(&descriptor(None, None, None), MAXIMUM), Ok(0xf_0007));
    assert_eq!(ask(&descriptor(None, None, Some(list(&[]))), 1), Err(DENIED));
    assert_eq!(ask(&descriptor(None, None, Some(list(&[]))), MAXIMUM), Err(DENIED));
}

#[test]
fn owner_label_and_audit() {
    let d = descriptor(Some(users()), None, Some(list(&[])));
    assert_eq!((ask(&d, 0x6_0000), ask(&d, 0x8_0000)), (Ok(0x6_0000), Err(DENIED)));
    let label = |level| Some(list(&[(0x11, 0, 1, sid(16, &[level]))]));
    let free = || Some(list(&[(0, 0, 7, everyone())]));
    assert_eq!(ask(&descriptor(None, label(0x3000), free()), 2), Err(DENIED));
    assert_eq!(ask(&descriptor(None, label(0x3000), free()), 5), Ok(5));
    assert_eq!(ask(&descriptor(None, label(0x3000), free()), MAXIMUM), Ok(5));
    assert_eq!(ask(&descriptor(None, label(0x2000), free()), 2), Ok(2));
    assert_eq!(ask(&descriptor(None, None, free()), 0x100_0001), Err(0xc000_0061));
    SYSTEM.set(true);
    assert_eq!(ask(&descriptor(None, None, free()), 0x100_0001), Ok(0x100_0001));
}

#[test]
fn a_label_names_what_it_forbids() {
    let free = || Some(list(&[(0, 0, 0xf_0007, everyone())]));
    let under = |rules| descriptor(None, Some(list(&[(0x11, 0, rules, sid(16, &[0x3000]))])), free());
    // (rules, left of read 1, write 2, execute 4)
    for (rules, left) in [(0, 7), (1, 5), (2, 6), (4, 3), (3, 4), (7, 0)] {
        for right in [1, 2, 4] {
            assert_eq!(ask(&under(rules), right), if left & right != 0 { Ok(right) } else { Err(DENIED) }, "{rules} {right}");
        }
        // To delete is none of the three.
        assert_eq!(ask(&under(rules), 0x1_0000), Err(DENIED));
        let most = if left != 0 { Ok(0x2_0000 | left) } else { Err(DENIED) };
        assert_eq!(ask(&under(rules), MAXIMUM), most);
    }
    SYSTEM.set(true);
    assert_eq!(ask(&under(7), 0x1_0007), Ok(0x1_0007));
}

#[test]
fn a_program_gets_less_than_the_kernel() {
    let d = descriptor(Some(admins()), None, Some(list(&[(0, 0, 7, admins())])));
    assert_eq!((ask_as(1, d.as_ptr(), 1, 0), ask_as(0, d.as_ptr(), 1, 0)), (Err(DENIED), Ok(1)));
}

#[test]
fn a_broken_list_gives_nothing() {
    let mut l = list(&[(0, 0, 7, everyone())]);
    l[10] = 200; // longer than the list
    assert_eq!(ask(&descriptor(None, None, Some(l)), 1), Err(DENIED));
    let mut l = list(&[(0, 0, 7, everyone())]);
    l[17] = 15; // more parts than the entry has room for
    assert_eq!(ask(&descriptor(None, None, Some(l)), 1), Err(DENIED));
}

#[test]
fn the_kernel_and_missing_descriptors() {
    assert_eq!(ask_as(0, std::ptr::null(), READ, 0x10), Ok(0x2_0011));
    assert_eq!(ask_as(0, std::ptr::null(), MAXIMUM, 0), Ok(0xf_0007));
    assert_eq!(ask_as(1, std::ptr::null(), READ, 0), Err(DENIED));
    let d = descriptor(None, None, None);
    assert_eq!((ask_as(1, d.as_ptr(), 0, 0), ask_as(1, d.as_ptr(), 0, 4)), (Err(DENIED), Ok(4)));
    let f: unsafe extern "win64" fn(u64, *mut u64, *mut u8) -> u32 =
        unsafe { std::mem::transmute(access::find("ObGetObjectSecurity").unwrap()) };
    let (mut d, mut made) = (9, 9);
    assert_eq!((unsafe { f(1, &mut d, &mut made) }, d, made), (0, 0, 0));
}
