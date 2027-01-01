// SPDX-License-Identifier: MIT
//! Host-side Win64 event handles in two independent display domains.
extern crate alloc;
pub use std::println as serial_println;

mod sync {
    pub mod spinlock {
        use std::sync::{Mutex, MutexGuard};
        #[derive(Default)]
        pub struct Spinlock<T>(Mutex<T>);
        impl<T> Spinlock<T> {
            pub fn lock(&self) -> MutexGuard<'_, T> {
                self.0.lock().unwrap()
            }
        }
    }
}

mod context {
    use crate::{events, sync::spinlock::Spinlock};
    use std::cell::Cell;

    #[derive(Default)]
    pub struct Domain {
        pub stopped: Cell<bool>,
        pub events: Spinlock<events::Table>,
        pub files: Spinlock<crate::files::Table>,
        pub deferred: Spinlock<Vec<crate::deferred::Retired>>,
        pub stack: Spinlock<crate::stack::Table>,
        pub apart: std::sync::atomic::AtomicBool,
        pub interfaces: Spinlock<Vec<crate::system::Interface>>,
    }
    impl Domain {
        pub fn dead(&self) -> bool {
            self.stopped.get()
        }
    }
    thread_local! {
        static FIRST: &'static Domain = Box::leak(Box::default());
        static SECOND: &'static Domain = Box::leak(Box::default());
        pub static OTHER: Cell<bool> = const { Cell::new(false) };
    }
    pub fn domain() -> Option<&'static Domain> {
        Some(if OTHER.get() {
            SECOND.with(|d| *d)
        } else {
            FIRST.with(|d| *d)
        })
    }
    pub fn wait(_: Option<u64>, mut ready: impl FnMut() -> bool) -> bool {
        ready()
    }
    pub struct Caller;
    impl Caller {
        pub fn owner(&self) -> u64 {
            super::OWNER.get()
        }
    }
    pub fn caller() -> Option<Caller> {
        Some(Caller)
    }
    pub fn irql() -> u8 {
        0
    }
}

thread_local! { static OWNER: std::cell::Cell<u64> = const { std::cell::Cell::new(0) }; }

mod storport {
    pub(crate) use super::set;
    pub unsafe fn field<T: Copy>(p: *const u8, at: usize) -> T {
        p.add(at).cast::<T>().read_unaligned()
    }
}

// Use the same counted name parser and case comparison as device interfaces.
use storport::field;
const OK: u32 = 0;
const INVALID: u32 = 0xc000_000d;
const NOT_FOUND: u32 = 0xc000_0034;
const NO_MEMORY: u32 = 0xc000_009a;

pub(crate) unsafe fn set<T: Copy>(p: *mut u8, at: usize, value: T) {
    p.add(at).cast::<T>().write_unaligned(value)
}

#[path = "../../../drivers/nt/objects/deferred.rs"]
mod deferred;
mod deferred_objects;
#[path = "../../../drivers/nt/wddm"]
mod wddm {
    mod pcilist {
        pub fn topmost(object: u64) -> u64 { object }
        pub fn lowest(object: u64) -> u64 { object }
        pub fn known_target(_: u64) -> bool { false }
    }
    #[allow(dead_code)]
    #[path = "stack.rs"]
    pub mod stack;
}
use wddm::stack;

type Work = unsafe extern "win64" fn(u64);
thread_local! {
    static WORK: std::cell::RefCell<Vec<Work>> = const { std::cell::RefCell::new(Vec::new()) };
    static FREED: std::cell::RefCell<Vec<u64>> = const { std::cell::RefCell::new(Vec::new()) };
}
fn later(run: Work) {
    WORK.with_borrow_mut(|jobs| jobs.push(run));
}
fn deliver() {
    for run in WORK.take() {
        unsafe { run(0) };
    }
}
unsafe fn free_device(p: *mut u8) {
    FREED.with_borrow_mut(|objects| objects.push(p as u64));
}
mod wmi {
    pub fn dereference(_: u64) -> u64 { 0 }
}
mod pnp {
    pub fn enqueue(_: &super::context::Domain, _: [u8; 16], _: &[u16], _: bool) -> Result<(), u32> {
        unreachable!()
    }
    pub unsafe extern "win64" fn deliver(_: u64) {
        unreachable!()
    }
}

#[allow(dead_code, unused_imports)]
#[path = "../../../drivers/nt/system/interfaces.rs"]
mod system;

mod memory {
    // A KEVENT is one 24-byte dispatcher header, aligned for its list links.
    pub fn allocate(bytes: usize) -> *mut u8 {
        assert_eq!(bytes, 24);
        Box::into_raw(Box::new([0u64; 3])).cast()
    }
    pub unsafe fn free(p: *mut u8) {
        drop(Box::from_raw(p.cast::<[u64; 3]>()));
    }
}

mod kernel {
    pub unsafe fn limit(_: *const i64) -> Option<u64> {
        Some(0)
    }
    pub unsafe fn set_event(p: *mut u8) {
        p.add(4).cast::<i32>().write(1)
    }
    pub unsafe fn reset_event(p: *mut u8) {
        p.add(4).cast::<i32>().write(0)
    }
    pub unsafe fn take(p: *mut u8) -> bool {
        let ready = p.add(4).cast::<i32>().read() > 0;
        if ready && p.read() == 1 {
            reset_event(p);
        }
        ready
    }
    pub unsafe fn object(p: *mut u8, kind: u8, size: usize, state: i32) {
        p.write_bytes(0, size);
        p.write(kind);
        p.add(2).write((size / 4) as u8);
        p.add(4).cast::<i32>().write(state);
        let list = p.add(8) as u64;
        p.add(8).cast::<[u64; 2]>().write([list, list]);
    }
}

#[path = "../../../drivers/nt/executive/events.rs"]
mod events;

use core::ptr::{null, null_mut};
const MODIFY: u32 = 2;
const WAIT: u32 = 0x0010_0000;
const INSENSITIVE: u64 = 0x40;
const OPENIF: u64 = 0x80;
const EXISTS: u32 = 0x4000_0000;
const INVALID_HANDLE: u32 = 0xc000_0008;
const DENIED: u32 = 0xc000_0022;
const MISSING: u32 = 0xc000_0034;
const COLLISION: u32 = 0xc000_0035;
const NAME: &str = r"\BaseNamedObjects\FrameReady";

fn counted(text: &[u16]) -> [u64; 2] {
    let len = (text.len() * 2) as u64;
    [len | len << 16, text.as_ptr() as u64]
}

fn attrs(name: &[u64; 2], flags: u64) -> [u64; 6] {
    [48, 0, name.as_ptr() as u64, flags, 0, 0]
}

fn check(p: *mut u8, kind: u8, state: i32) {
    assert!(!p.is_null());
    unsafe {
        assert_eq!((*p, *p.add(2), p.add(4).cast::<i32>().read()), (kind, 6, state));
    }
}

#[test]
fn same_name_distinct_handles_keep_access_and_initial_state() {
    let text: Vec<_> = NAME.encode_utf16().collect();
    let lower: Vec<_> = NAME.to_ascii_lowercase().encode_utf16().collect();
    let name = counted(&text);
    let folded = counted(&lower);
    let (mut first, mut other, mut third) = (0, 0, 0);
    unsafe {
        assert_eq!(
            events::create(&mut first, MODIFY, attrs(&name, 0).as_ptr().cast(), 1, 0),
            0
        );
        assert_eq!(
            events::open(&mut other, WAIT, attrs(&folded, 0).as_ptr().cast()),
            MISSING
        );
        assert_eq!(
            events::create(&mut other, WAIT, attrs(&name, 0).as_ptr().cast(), 1, 1),
            COLLISION
        );
        assert_eq!(other, 0);
        let insensitive = attrs(&folded, INSENSITIVE);
        assert_eq!(events::open(&mut other, WAIT, insensitive.as_ptr().cast()), 0);
        let reopen = attrs(&name, OPENIF);
        assert_eq!(events::create(&mut third, WAIT, reopen.as_ptr().cast(), 0, 1), EXISTS);
    }
    assert!(first != other && first != third && other != third);
    assert_eq!(events::get(first, WAIT).err(), Some(DENIED));
    assert_eq!(events::get(other, MODIFY).err(), Some(DENIED));
    let event = events::get(first, MODIFY).unwrap();
    check(event.ptr(), 1, 0);
    assert_eq!(events::get(other, WAIT).unwrap().ptr(), event.ptr());
    assert_eq!(events::get(third, WAIT).unwrap().ptr(), event.ptr());
    assert_eq!(events::close(first), 0);
    assert_eq!(events::close(first), INVALID_HANDLE);
    assert_eq!(events::get(first, MODIFY).err(), Some(INVALID_HANDLE));
    assert_eq!(events::close(third), 0);
    assert_eq!(events::get(other, WAIT).unwrap().ptr(), event.ptr());
    assert_eq!(events::close(other), 0);
    check(event.ptr(), 1, 0);
    unsafe {
        assert_eq!(events::open(&mut other, WAIT, attrs(&name, 0).as_ptr().cast()), MISSING);
    }
    drop(event);
}

#[test]
fn io_events_start_signaled_and_reopening_preserves_reset_state() {
    let text: Vec<_> = NAME.encode_utf16().collect();
    let name = counted(&text);
    let (mut first, mut second) = (0, 0);
    unsafe {
        let p = events::notification(name.as_ptr().cast(), &mut first);
        check(p, 0, 1);
        p.add(4).cast::<i32>().write(0);
        assert_eq!(events::notification(name.as_ptr().cast(), &mut second), p);
        assert_ne!(first, second);
        check(p, 0, 0);
        assert_eq!(events::close(first), 0);
        assert_eq!(events::close(second), 0);
        let p = events::synchronization(name.as_ptr().cast(), &mut first);
        check(p, 1, 1);
        assert_eq!(events::get(first, WAIT | MODIFY).unwrap().ptr(), p);
        assert_eq!(events::close(first), 0);
    }
}

#[test]
fn domain_switch_hides_handles_and_names() {
    let text: Vec<_> = NAME.encode_utf16().collect();
    let name = counted(&text);
    let attrs = attrs(&name, INSENSITIVE);
    let (mut first, mut second) = (0, 0);
    unsafe {
        assert_eq!(events::create(&mut first, WAIT, attrs.as_ptr().cast(), 0, 0), 0);
        let event = events::get(first, WAIT).unwrap();
        context::OTHER.set(true);
        assert_eq!(events::get(first, WAIT).err(), Some(INVALID_HANDLE));
        assert_eq!(events::close(first), INVALID_HANDLE);
        assert_eq!(events::open(&mut second, WAIT, attrs.as_ptr().cast()), MISSING);
        assert_eq!(events::create(&mut second, WAIT, attrs.as_ptr().cast(), 0, 1), 0);
        assert_ne!(events::get(second, WAIT).unwrap().ptr(), event.ptr());
        assert_eq!(events::close(second), 0);
        context::OTHER.set(false);
        assert_eq!(events::get(first, WAIT).unwrap().ptr(), event.ptr());
        check(event.ptr(), 0, 0);
        assert_eq!(events::close(first), 0);
    }
}

#[test]
fn general_rights_become_those_of_events() {
    // (asked for, may wait, may change)
    for (access, waits, changes) in [
        (0x1000_0000u32, true, true), (0x0200_0000, true, true), (0x4000_0000, false, true),
        (0x2000_0000, true, false), (0x8000_0000, false, false),
    ] {
        let mut handle = 0u64;
        assert_eq!(unsafe { events::create(&mut handle, access, null(), 0, 0) }, 0, "{access:#x}");
        assert_eq!(events::get(handle, WAIT).is_ok(), waits, "{access:#x}");
        assert_eq!(events::get(handle, MODIFY).is_ok(), changes, "{access:#x}");
        assert_eq!(events::close(handle), 0);
    }
    let mut handle = 0u64;
    assert_eq!(unsafe { events::create(&mut handle, 0x40, null(), 0, 0) }, DENIED);
}

#[test]
fn unnamed_events_are_independent() {
    let (mut first, mut second) = (0, 0);
    let unnamed = [48u64, 0, 0, 0, 0, 0];
    unsafe {
        assert_eq!(events::create(&mut first, WAIT, null(), 0, 1), 0);
        assert_eq!(events::create(&mut second, WAIT, unnamed.as_ptr().cast(), 1, 0), 0);
    }
    let a = events::get(first, WAIT).unwrap();
    let b = events::get(second, WAIT).unwrap();
    assert_ne!(a.ptr(), b.ptr());
    check(a.ptr(), 0, 1);
    check(b.ptr(), 1, 0);
    assert_eq!(events::close(first), 0);
    assert_eq!(events::close(second), 0);
}

#[test]
fn malformed_attributes_and_invalid_kind_do_not_create_events() {
    let text: Vec<_> = NAME.encode_utf16().collect();
    let name = counted(&text);
    let odd = [name[0] - 1, name[1]];
    let mut short = attrs(&name, 0);
    short[0] = 8;
    let mut out = 0;
    unsafe {
        for bad in [short, attrs(&odd, 0)] {
            assert_ne!(events::create(&mut out, WAIT, bad.as_ptr().cast(), 0, 0), 0);
            assert_ne!(events::open(&mut out, WAIT, bad.as_ptr().cast()), 0);
            assert_eq!(out, 0);
        }
        let valid = attrs(&name, 0);
        assert_ne!(events::create(null_mut(), WAIT, valid.as_ptr().cast(), 0, 0), 0);
        assert_ne!(events::create(&mut out, WAIT, valid.as_ptr().cast(), 2, 0), 0);
        assert_eq!(events::open(&mut out, WAIT, valid.as_ptr().cast()), MISSING);
        assert_eq!(out, 0);
    }
}

#[test]
fn kernel_object_names_are_not_private_driver_events() {
    let text: Vec<_> = r"\KernelObjects\LowMemoryCondition".encode_utf16().collect();
    let name = counted(&text);
    let attrs = attrs(&name, INSENSITIVE);
    let mut out = 0;
    unsafe {
        assert_eq!(events::open(&mut out, WAIT, attrs.as_ptr().cast()), MISSING);
        assert_ne!(events::create(&mut out, WAIT, attrs.as_ptr().cast(), 0, 0), 0);
        assert_eq!(events::open(&mut out, WAIT, attrs.as_ptr().cast()), MISSING);
        assert_eq!(out, 0);
    }
}

#[test]
fn object_reference_survives_last_close_but_the_name_does_not() {
    let text: Vec<_> = NAME.encode_utf16().collect();
    let name = counted(&text);
    let attrs = attrs(&name, 0);
    let mut handle = 0;
    unsafe {
        assert_eq!(events::create(&mut handle, WAIT, attrs.as_ptr().cast(), 1, 1), 0);
    }
    assert_eq!(events::reference(handle, MODIFY), Err(DENIED));
    let object = events::reference(handle, WAIT).unwrap();
    assert_eq!(events::get(handle, WAIT).unwrap().ptr() as u64, object);
    assert_eq!(events::close(handle), 0);
    assert_eq!(events::reference(handle, WAIT), Err(INVALID_HANDLE));
    unsafe {
        assert_eq!(events::open(&mut handle, WAIT, attrs.as_ptr().cast()), MISSING);
        assert_eq!(events::create(&mut handle, WAIT, attrs.as_ptr().cast(), 0, 0), 0);
    }
    let fresh = events::get(handle, WAIT).unwrap();
    assert_ne!(fresh.ptr() as u64, object);
    check(fresh.ptr(), 0, 0);
    check(object as *mut u8, 1, 1);
    assert!(events::adjust(object, true).is_some());
    assert!(events::adjust(object, false).is_some());
    check(object as *mut u8, 1, 1);
    assert!(events::adjust(object, false).is_some());
    assert_eq!(events::adjust(object, true), None);
    assert_eq!(events::close(handle), 0);
}

#[test]
fn kernel_handles_cross_process_calls_but_local_handles_stay_with_their_address_space() {
    const KERNEL: u64 = 0x200;
    let text: Vec<_> = NAME.encode_utf16().collect();
    let name = counted(&text);
    let (mut local, mut kernel, mut io) = (0, 0, 0);
    OWNER.set(1234);
    unsafe {
        assert_eq!(
            events::create(&mut local, WAIT, attrs(&name, 0).as_ptr().cast(), 0, 0),
            0
        );
        assert_eq!(events::open(&mut kernel, WAIT, attrs(&name, KERNEL).as_ptr().cast()), 0);
        assert!(!events::notification(name.as_ptr().cast(), &mut io).is_null());
    }
    assert!(events::owns(local) && events::owns(kernel) && events::owns(io));
    assert!(!events::owns(0));
    let event = events::get(local, WAIT).unwrap();
    OWNER.set(5678);
    assert_eq!(events::get(local, WAIT).err(), Some(INVALID_HANDLE));
    assert_eq!(events::reference(local, WAIT), Err(INVALID_HANDLE));
    assert_eq!(events::close(local), INVALID_HANDLE);
    assert_eq!(events::get(kernel, WAIT).unwrap().ptr(), event.ptr());
    assert_eq!(events::get(kernel, MODIFY).err(), Some(DENIED));
    assert_eq!(events::get(io, WAIT | MODIFY).unwrap().ptr(), event.ptr());
    assert_eq!(events::close(kernel), 0);
    assert_eq!(events::close(io), 0);
    OWNER.set(1234);
    assert_eq!(events::get(local, WAIT).unwrap().ptr(), event.ptr());
    assert_eq!(events::close(local), 0);
}

#[test]
fn stopped_domain_rejects_new_uses_but_allows_cleanup() {
    let text: Vec<_> = NAME.encode_utf16().collect();
    let name = counted(&text);
    let attrs = attrs(&name, 0);
    let (mut handle, mut out) = (0, 0);
    unsafe {
        assert_eq!(events::create(&mut handle, WAIT, attrs.as_ptr().cast(), 1, 0), 0);
    }
    let object = events::reference(handle, WAIT).unwrap();
    context::domain().unwrap().stopped.set(true);
    assert_eq!(events::get(handle, WAIT).err(), Some(INVALID_HANDLE));
    assert_eq!(events::reference(handle, WAIT), Err(INVALID_HANDLE));
    unsafe {
        assert_eq!(events::open(&mut out, WAIT, attrs.as_ptr().cast()), INVALID_HANDLE);
        assert_eq!(events::create(&mut out, WAIT, null(), 0, 1), INVALID_HANDLE);
        assert!(events::synchronization(name.as_ptr().cast(), &mut out).is_null());
        assert_eq!(out, 0);
    }
    assert_eq!(events::close(handle), 0);
    check(object as *mut u8, 1, 0);
    assert_eq!(events::adjust(object, false), Some(0));
    assert_eq!(events::adjust(object, false), None);
}

#[test]
fn process_exit_releases_local_names_and_domain_end_drops_remaining_handles() {
    let domain = context::domain().unwrap();
    let text: Vec<_> = NAME.encode_utf16().collect();
    let name = counted(&text);
    let attrs = attrs(&name, 0);
    let (mut local, mut shared, mut out) = (0, 0, 0);
    OWNER.set(0x1000);
    unsafe {
        assert_eq!(events::create(&mut local, WAIT, attrs.as_ptr().cast(), 0, 1), 0);
        assert!(events::owns(local));
        assert!(!events::notification(null(), &mut shared).is_null());
        events::process_ended(domain, 0x2000);
        assert!(events::get(local, WAIT).is_ok());
        events::process_ended(domain, 0x1000);
        assert_eq!(events::open(&mut out, WAIT, attrs.as_ptr().cast()), MISSING);
    }
    assert_eq!(events::close(local), INVALID_HANDLE);
    let pending = events::get(shared, WAIT).unwrap();
    assert_eq!(events::end(domain), 1);
    assert_eq!(events::get(shared, WAIT).err(), Some(INVALID_HANDLE));
    check(pending.ptr(), 0, 1);
    assert_eq!(events::end(domain), 0);
}

#[test]
fn resolved_signal_reset_and_wait_share_the_io_object() {
    type Change = unsafe extern "win64" fn(u64, *mut i32) -> u32;
    type Wait = unsafe extern "win64" fn(u64, u8, *const i64) -> u32;
    type Io = unsafe extern "win64" fn(*const u8, *mut u64) -> *mut u8;
    type Open = unsafe extern "win64" fn(*mut u64, u32, *const u8) -> u32;
    let text: Vec<_> = NAME.encode_utf16().collect();
    let name = counted(&text);
    let attrs = attrs(&name, 0);
    unsafe {
        let signal: Change = core::mem::transmute(events::find("ZwSetEvent").unwrap());
        let reset: Change = core::mem::transmute(events::find("ZwResetEvent").unwrap());
        let wait: Wait = core::mem::transmute(events::find("ZwWaitForSingleObject").unwrap());
        let open: Open = core::mem::transmute(events::find("ZwOpenEvent").unwrap());
        for (api, second) in [
            ("IoCreateNotificationEvent", 0),
            ("IoCreateSynchronizationEvent", 0x102),
        ] {
            let io: Io = core::mem::transmute(events::find(api).unwrap());
            let (mut source, mut reader, mut old) = (0, 0, -1);
            assert!(!io(name.as_ptr().cast(), &mut source).is_null());
            assert_eq!(open(&mut reader, WAIT, attrs.as_ptr().cast()), 0);
            assert_eq!(reset(source, &mut old), 0);
            assert_eq!(old, 1);
            assert_eq!(signal(reader, null_mut()), DENIED);
            assert_eq!(wait(reader, 0, &0), 0x102);
            assert_eq!(signal(source, &mut old), 0);
            assert_eq!(old, 0);
            assert_eq!(wait(reader, 0, &0), 0);
            assert_eq!(wait(reader, 0, &0), second);
            assert_eq!(events::close(reader), 0);
            assert_eq!(wait(reader, 0, &0), INVALID_HANDLE);
            assert_eq!(events::close(source), 0);
        }
    }
}

#[allow(dead_code)]
#[path = "../../../drivers/nt/system/files.rs"]
mod files;

const BAD_HANDLE: u32 = INVALID_HANDLE;
const TOO_SMALL: u32 = 0xc000_0004;
const UNSUPPORTED: u32 = 0xc000_00bb;
const EOF: u32 = 0xc000_0011;
const SAMPLE: &[u8] = b"sample";

fn package_file(name: &str) -> Option<Vec<u8>> {
    (name == "sample.bin").then(|| SAMPLE.to_vec())
}

fn sample_file() -> u64 {
    let domain = context::domain().unwrap();
    domain.apart.store(true, std::sync::atomic::Ordering::Relaxed);
    files::bind(domain, 47, "/System/Drivers/nt/pack/display.sys");
    let text: Vec<_> = "sample.bin".encode_utf16().collect();
    let name = counted(&text);
    let object = attrs(&name, INSENSITIVE);
    let mut file = 0;
    let mut status = [u64::MAX; 2];
    unsafe {
        assert_eq!(files::open_file(&mut file, 1, object.as_ptr().cast(), status.as_mut_ptr(), 1, 0), OK);
    }
    assert_eq!(status, [0, 1]);
    file
}

fn read(file: u64, event: u64, data: &mut [u8]) -> (u32, [u64; 2]) {
    let mut iosb = [u64::MAX; 2];
    let code = unsafe {
        files::read_file(
            file, event as *mut u8, 0, 0, iosb.as_mut_ptr(), data.as_mut_ptr(),
            data.len() as u32, null(), 0,
        )
    };
    (code, iosb)
}

#[test]
fn read_file_signals_modify_handle_on_success_and_eof() {
    let file = sample_file();
    let mut handle = 0;
    unsafe {
        assert_eq!(events::create(&mut handle, MODIFY, null(), 0, 0), OK);
    }
    let event = events::get(handle, MODIFY).unwrap();
    let mut data = [0; 8];
    check(event.ptr(), 0, 0);
    assert_eq!(read(file, handle, &mut data), (OK, [0, SAMPLE.len() as u64]));
    assert_eq!(&data[..SAMPLE.len()], SAMPLE);
    check(event.ptr(), 0, 1);
    unsafe { kernel::reset_event(event.ptr()) };
    check(event.ptr(), 0, 0);
    assert_eq!(read(file, handle, &mut data), (EOF, [EOF.into(), 0]));
    check(event.ptr(), 0, 1);
    assert_eq!(events::close(handle), OK);
    assert_eq!(unsafe { files::close(file) }, OK);
}

#[test]
fn read_file_rejects_bad_event_handles_before_advancing_position() {
    let file = sample_file();
    let (mut wait, mut closed, mut foreign) = (0, 0, 0);
    unsafe {
        assert_eq!(events::create(&mut wait, WAIT, null(), 0, 0), OK);
        assert_eq!(events::create(&mut closed, MODIFY, null(), 0, 0), OK);
        assert_eq!(events::close(closed), OK);
        context::OTHER.set(true);
        assert_eq!(events::create(&mut foreign, MODIFY, null(), 0, 0), OK);
        context::OTHER.set(false);
    }
    let mut data = [0xa5; 8];
    let statuses = [wait, foreign, closed, 0x1234].map(|event| read(file, event, &mut data[..1]).0);
    assert_eq!(statuses, [DENIED, BAD_HANDLE, BAD_HANDLE, BAD_HANDLE]);
    assert_eq!(data, [0xa5; 8]);
    check(events::get(wait, WAIT).unwrap().ptr(), 0, 0);
    assert_eq!(read(file, 0, &mut data), (OK, [0, SAMPLE.len() as u64]));
    assert_eq!(&data[..SAMPLE.len()], SAMPLE);
    assert_eq!(unsafe { files::close(file) }, OK);
    assert_eq!(events::close(wait), OK);
    context::OTHER.set(true);
    check(events::get(foreign, MODIFY).unwrap().ptr(), 0, 0);
    assert_eq!(events::close(foreign), OK);
    context::OTHER.set(false);
}

#[test]
fn an_event_may_bring_a_descriptor_but_no_broken_one() {
    let descriptor = [1u8, 0, 4, 0, 0, 0, 0, 0];
    let broken = [7u8; 8];
    let mut given = [48, 0, 0, 0x200, descriptor.as_ptr() as u64, 0];
    let mut out = 0;
    unsafe {
        assert_eq!(events::create(&mut out, WAIT, given.as_ptr().cast(), 0, 0), 0);
        assert_ne!(out, 0);
        assert_eq!(events::close(out), 0);
        given[4] = broken.as_ptr() as u64;
        out = 0;
        assert_eq!(events::create(&mut out, WAIT, given.as_ptr().cast(), 0, 0), 0xc000_0079);
        assert_eq!(out, 0);
    }
}

#[test]
fn a_permanent_event_keeps_its_name_and_state_without_a_handle() {
    let text: Vec<_> = "\\BaseNamedObjects\\anyos-permanent".encode_utf16().collect();
    let name = counted(&text);
    let (mut out, mut again) = (0, 0);
    unsafe {
        // OBJ_KERNEL_HANDLE, OBJ_OPENIF and OBJ_PERMANENT, as Intel's driver asks
        let given = attrs(&name, 0x290);
        assert_eq!(events::create(&mut out, WAIT, given.as_ptr().cast(), 0, 1), 0);
        assert_eq!(events::close(out), 0);
        assert_eq!(events::open(&mut again, WAIT, attrs(&name, 0x200).as_ptr().cast()), 0);
        check(events::get(again, 0).unwrap().ptr(), 0, 1);
        let object = events::reference(again, 0).unwrap();
        assert_eq!(events::close(again), 0);
        assert_eq!(events::adjust(object, false), Some(0));
        assert_eq!(events::create(&mut out, WAIT, given.as_ptr().cast(), 0, 0), 0x4000_0000);
        assert_eq!(events::close(out), 0);
        assert_eq!(events::end(context::domain().unwrap()), 1);
        assert_eq!(events::open(&mut again, WAIT, given.as_ptr().cast()), MISSING);
    }
}
