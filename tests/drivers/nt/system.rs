// SPDX-License-Identifier: MIT
//! rustc --edition 2021 --test tests/drivers/nt/system.rs -o build/nt-system && build/nt-system
//! Host fixture for the Win64 entry points. No driver or hardware runs.
extern crate alloc;
pub use std::println as serial_println;
use std::ptr::{null, null_mut};

const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const NOT_FOUND: u32 = 0xc000_0034;
const NO_MEMORY: u32 = 0xc000_009a;
const UNSUPPORTED: u32 = 0xc000_00bb;
const EXISTS: u32 = 0x4000_0000;

#[path = "../../../drivers/nt/system/clock.rs"]
mod clock;
#[path = "../../../drivers/nt/system/bugcheck.rs"]
#[allow(dead_code)]
mod bugcheck;
#[path = "../../../drivers/nt/system/interfaces.rs"]
mod interfaces;
#[path = "../../../drivers/nt/system/notifications.rs"]
mod notifications;
#[path = "../../../drivers/nt/system/pnp.rs"]
mod pnp;
#[path = "../../../drivers/nt/system/power.rs"]
mod power;
mod system_aliases;
mod system_bugcheck;
mod system_cancel;
mod system_files;
mod system_links;
mod system_notifications;
mod system_pnp;
mod system_sections;
mod system_mdl;
mod system_work;

use context::thread_number;

thread_local! {
    /// Whether work waits, and what does
    static HOLD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static LATER: std::cell::RefCell<Vec<unsafe extern "win64" fn(u64)>> = const { std::cell::RefCell::new(Vec::new()) };
}
fn later(run: unsafe extern "win64" fn(u64)) {
    if HOLD.get() { LATER.with_borrow_mut(|all| all.push(run)) } else { unsafe { run(0) } }
}

mod pit {
    // Deliberately different from the current kernel.
    pub const TICK_HZ: u32 = 250;
}

fn active_display(device: u64) -> bool {
    device == 47
}

unsafe fn field<T: Copy>(p: *const u8, at: usize) -> T {
    p.add(at).cast::<T>().read_unaligned()
}

unsafe fn set<T>(p: *mut u8, at: usize, value: T) {
    p.add(at).cast::<T>().write_unaligned(value)
}

mod memory {
    pub const TICK: u32 = 156_250;
    thread_local! {
        static BUFFERS: std::cell::RefCell<Vec<Vec<u16>>> = const { std::cell::RefCell::new(Vec::new()) };
    }
    pub fn allocate(bytes: usize) -> *mut u8 {
        let mut buffer = vec![0xaaaa_u16; bytes / 2];
        let ptr = buffer.as_mut_ptr();
        BUFFERS.with_borrow_mut(|all| all.push(buffer));
        ptr.cast()
    }
    pub unsafe fn free(_: *mut u8) {}
}

#[path = "system_context.rs"]
mod context;

#[test]
fn the_only_tick_is_both_limits_and_the_returned_interval() {
    let (mut max, mut min, mut actual) = (0, 0, 0);
    for (desired, set) in [(1, 1), (100_000, 1), (0, 0)] {
        assert_eq!(clock::request(desired, set), 40_000);
        unsafe { clock::query(&mut max, &mut min, &mut actual) };
        assert_eq!((max, min, actual), (40_000, 40_000, 40_000));
        // It belongs to the tick count that drivers read, not to the timers.
        assert_eq!(clock::increment(), memory::TICK);
    }
}

#[repr(C)]
#[derive(Default)]
struct Text {
    bytes: u16,
    capacity: u16,
    data: *mut u16,
}

impl Text {
    fn ptr(&self) -> *const u8 {
        std::ptr::from_ref(self).cast()
    }
    fn value(&self) -> Vec<u16> {
        assert_eq!(self.capacity, self.bytes + 2);
        let units = unsafe { std::slice::from_raw_parts(self.data, self.capacity as usize / 2) };
        assert_eq!(units.last(), Some(&0));
        units.to_vec()
    }
}

fn register(device: u64, guid: &[u8; 16], suffix: &str, expected: u32) -> Text {
    let mut units: Vec<_> = suffix.encode_utf16().collect();
    let bytes = units.len() as u16 * 2;
    let reference = Text {
        bytes,
        capacity: bytes,
        data: units.as_mut_ptr(),
    };
    let input = if suffix.is_empty() { null() } else { reference.ptr() };
    let mut out = Text::default();
    let status = unsafe { interfaces::register(device, guid.as_ptr(), input, std::ptr::from_mut(&mut out).cast()) };
    assert_eq!(status, expected);
    out
}

fn expect(guid: &[u8; 16], device: u64, flags: u32, names: &[&Text]) {
    let mut out = null_mut();
    let expected: Vec<u16> = names.iter().flat_map(|name| name.value()).chain([0]).collect();
    unsafe {
        assert_eq!(interfaces::list(guid.as_ptr(), device, flags, &mut out), OK);
        assert_eq!(std::slice::from_raw_parts(out.cast::<u16>(), expected.len()), expected);
    }
}

#[test]
fn names_and_visibility_are_scoped_to_the_driver() {
    let guid = [5; 16];
    let mut other = guid;
    other[15] += 1;
    let a = register(1, &guid, "ż", OK);
    let b = register(2, &guid, "ż", OK);
    let c = register(1, &other, "ż", OK);
    let d = register(1, &guid, "ę", OK);
    let again = register(1, &guid, "ż", OK);
    assert_ne!(again.data, a.data);
    assert_eq!(again.value(), a.value());
    assert_ne!(a.value(), c.value());
    assert_ne!(a.value(), d.value());
    assert!(a.value().ends_with(&[92, 'ż' as u16, 0]));
    expect(&guid, 0, 0, &[]);
    expect(&guid, 0, 1, &[&a, &b, &d]);
    expect(&other, 0, 1, &[&c]);
    unsafe {
        assert_eq!(interfaces::enable(a.ptr(), 1), OK);
        assert_eq!(interfaces::enable(again.ptr(), 1), EXISTS);
        assert_eq!(interfaces::enable(b.ptr(), 1), OK);
        expect(&guid, 0, 0, &[&a, &b]);
        expect(&guid, 1, 0, &[&a]);
        assert_eq!(interfaces::enable(a.ptr(), 0), OK);
        assert_eq!(interfaces::enable(a.ptr(), 0), NOT_FOUND);
        expect(&guid, 0, 0, &[&b]);
        context::CURRENT.set(Some(Default::default()));
        expect(&guid, 0, 1, &[]);
        assert_eq!(interfaces::enable(b.ptr(), 0), NOT_FOUND);
    }
}

#[test]
fn invalid_inputs_limits_and_shutdown() {
    let guid = [0; 16];
    register(0, &guid, "", INVALID);
    for bad in ["bad/path", "bad\\path", "a\0b"] {
        register(1, &guid, bad, INVALID);
    }
    let mut out = null_mut();
    unsafe {
        assert_eq!(interfaces::list(guid.as_ptr(), 0, 2, &mut out), INVALID);
        assert_eq!(interfaces::enable(null(), 1), INVALID);
    }
    for i in 1..=128 {
        register(i, &guid, "", OK);
    }
    register(129, &guid, "", NO_MEMORY);
    register(1, &guid, "", OK);
    context::domain().unwrap().stop();
    register(1, &guid, "", INVALID);
    context::CURRENT.set(None);
    expect(&guid, 0, 0, &[]);
    register(1, &guid, "", INVALID);
}

#[test]
fn only_the_powered_device_completes_d0_requests() {
    unsafe extern "win64" fn done(device: u64, minor: u8, state: u32, arg: u64, status: *const [u64; 2]) {
        (arg as *mut [u64; 5]).write([device, minor.into(), state.into(), (*status)[0], (*status)[1]]);
    }
    let mut result = [99u64; 5];
    let arg = result.as_mut_ptr() as u64;
    unsafe {
        for (device, minor, state, status) in [
            (47, 0, 1, UNSUPPORTED),
            (47, 4, 1, 0xc000_00f0),
            (47, 2, 0, INVALID),
            (47, 2, 4, UNSUPPORTED),
            (48, 3, 1, UNSUPPORTED),
            (0, 2, 1, INVALID),
        ] {
            assert_eq!(
                power::request(device, minor, state, Some(done), arg, null_mut()),
                status
            );
        }
        assert_eq!(power::request(47, 2, 1, Some(done), arg, &mut 0), INVALID);
        assert_eq!(result, [99; 5]);
        for minor in [2, 3] {
            assert_eq!(power::request(47, minor, 1, Some(done), arg, null_mut()), 0x103);
            assert_eq!(result, [47, minor.into(), 1, 0, 0]);
        }
        assert_eq!(power::request(47, 2, 1, None, 0, null_mut()), 0x103);
    }
}
