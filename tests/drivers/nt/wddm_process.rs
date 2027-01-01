// SPDX-License-Identifier: MIT
//! Host model of the current driver call, with the original NT import resolver.
//! rustc +stable --edition 2021 --test tests/drivers/nt/wddm_process.rs -o build/wddm-process
extern crate alloc;

mod context {
    use super::process::Handles;
    use std::sync::{Mutex, MutexGuard};

    pub struct Table(Mutex<Handles>);
    impl Table {
        pub fn lock(&self) -> MutexGuard<'_, Handles> { self.0.lock().unwrap() }
    }

    pub struct Domain {
        pub processes: Table,
    }

    thread_local! {
        static DRIVER: &'static Domain = Box::leak(Box::new(Domain {
            processes: Table(Mutex::new(Handles::new())),
        }));
    }

    pub fn domain() -> Option<&'static Domain> { Some(DRIVER.with(|d| *d)) }
}

#[path = "../../../drivers/nt/executive/process.rs"]
mod process;

mod wdm {
    pub fn process() -> u64 { 0xffff_8000_0000_1234 }
}

mod wddm {
    use super::process::Caller;
    thread_local! {
        pub static CALLER: Caller = const { Caller::new() };
    }
    pub fn current_process_id() -> u32 { CALLER.with(Caller::id) }
}

const LENGTH: u32 = 0xc000_0004;
const INVALID_HANDLE: u32 = 0xc000_0008;
const INVALID_CID: u32 = 0xc000_000b;
const DENIED: u32 = 0xc000_0022;
const MIX: u32 = 0xc000_0030;
const UNSUPPORTED: u32 = 0xc000_00bb;
const CURRENT: u64 = u64::MAX;
const ATTRS: [u64; 6] = [48, 0, 0, 0, 0, 0];
const EDGE: u64 = 0xabab_abab_abab_abab;

macro_rules! import {
    ($name:literal, ($($arg:ty),*) -> $ret:ty) => {
        unsafe {
            std::mem::transmute::<u64, unsafe extern "win64" fn($($arg),*) -> $ret>(
                process::find($name).expect($name))
        }
    };
}

fn open(attrs: &[u64; 6], cid: Option<[u64; 2]>, access: u32, status: u32) -> u64 {
    let open = import!("ZwOpenProcess", (*mut u64, u32, *const u8, *const u8) -> u32);
    let id = cid.as_ref().map_or(std::ptr::null(), |c| c.as_ptr().cast());
    let mut handle = 0;
    assert_eq!(unsafe { open(&mut handle, access, attrs.as_ptr().cast(), id) }, status);
    if status == 0 {
        assert_ne!(handle, 0);
        assert_ne!(handle, CURRENT);
    } else {
        assert_eq!(handle, 0);
    }
    handle
}

fn basic(handle: u64, pid: u64) {
    let query = import!("ZwQueryInformationProcess", (u64, u32, *mut u8, u32, *mut u32) -> u32);
    let mut buf = [EDGE; 7];
    let mut needed = 0;
    assert_eq!(unsafe { query(handle, 0, buf.as_mut_ptr().cast(), 48, &mut needed) }, 0);
    assert_eq!(needed, 48);
    assert_eq!(buf[0] as u32, 259);
    assert_eq!(buf[1], 0, "no PEB in the model");
    assert_eq!(buf[4], pid);
    assert_eq!(buf[5], 0, "no parent");
    assert_eq!(buf[6], EDGE);
}

#[test]
fn current_object_and_handle_follow_the_driver_call() {
    let io = import!("IoGetCurrentProcess", () -> u64);
    let ps = import!("PsGetCurrentProcess", () -> u64);
    let id = import!("PsGetProcessId", (u64) -> u64);
    let lookup = import!("PsLookupProcessByProcessId", (u64, *mut u64) -> u32);
    let query = import!("ZwQueryInformationProcess", (u64, u32, *mut u8, u32, *mut u32) -> u32);
    let mut previous = None;
    for pid in [4, 1234, 4] {
        wddm::CALLER.with(|caller| caller.during(pid as u32, || {
            let object = unsafe { io() };
            assert_ne!(object, 0);
            assert_eq!(unsafe { ps() }, object);
            assert_eq!(unsafe { id(object) }, pid);
            let mut found = 0;
            assert_eq!(unsafe { lookup(pid, &mut found) }, 0);
            assert_eq!(found, object);
            let handle = open(&ATTRS, Some([pid, 0]), 0x400, 0);
            assert_eq!(process::reference(handle, 0x400), Ok(object));
            assert_eq!(process::reference(handle, 1), Err(DENIED));
            basic(CURRENT, pid);
            basic(handle, pid);
            let limited = open(&ATTRS, Some([pid, 0]), 0x1000, 0);
            assert_eq!(process::reference(limited, 0x400), Err(DENIED));
            basic(limited, pid);
            if let Some((old_pid, old_handle, old_object)) = previous {
                assert_ne!(old_object, object);
                assert_eq!(process::close(old_handle), INVALID_HANDLE);
                assert_eq!(unsafe { id(old_object) }, old_pid, "a remembered process keeps its number");
                let mut other = 0;
                assert_eq!(unsafe { lookup(old_pid, &mut other) }, INVALID_CID);
                assert_eq!(other, 0);
                open(&ATTRS, Some([old_pid, 0]), 0x400, INVALID_CID);
                let mut buf = [EDGE; 6];
                let mut needed = 0;
                assert_eq!(unsafe { query(old_handle, 0, buf.as_mut_ptr().cast(), 48, &mut needed) }, INVALID_HANDLE);
                assert_eq!(buf, [EDGE; 6]);
            }
            previous = Some((pid, handle, object));
        }));
    }
}

#[test]
fn only_query_access_with_an_unnamed_client_id() {
    let cid = Some([4, 0]);
    let name = [0u64; 2];
    let mut named = ATTRS;
    named[2] = name.as_ptr() as u64;
    open(&named, cid, 0x400, MIX);
    open(&ATTRS, None, 0x400, MIX);
    open(&ATTRS, cid, 1, DENIED);
    open(&ATTRS, cid, 0x401, DENIED);
    open(&ATTRS, Some([4, 17]), 0x400, INVALID_CID);
    open(&ATTRS, Some([4321, 0]), 0x400, INVALID_CID);
}

#[test]
fn basic_information_needs_48_bytes_and_no_other_query_returns_data() {
    let query = import!("ZwQueryInformationProcess", (u64, u32, *mut u8, u32, *mut u32) -> u32);
    let mut buf = [EDGE; 6];
    let mut needed = 0;
    assert_eq!(unsafe { query(CURRENT, 0, buf.as_mut_ptr().cast(), 47, &mut needed) }, LENGTH);
    assert_eq!(needed, 48);
    assert_eq!(buf, [EDGE; 6]);
    assert_eq!(unsafe { query(CURRENT, 26, buf.as_mut_ptr().cast(), 48, &mut needed) }, UNSUPPORTED);
    assert_eq!(buf, [EDGE; 6]);
    assert_eq!(unsafe { query(77, 0, buf.as_mut_ptr().cast(), 48, &mut needed) }, INVALID_HANDLE);
    assert_eq!(buf, [EDGE; 6]);
}

#[test]
fn closing_one_handle_preserves_the_other() {
    let query = import!("ZwQueryInformationProcess", (u64, u32, *mut u8, u32, *mut u32) -> u32);
    let first = open(&ATTRS, Some([4, 0]), 0x400, 0);
    let second = open(&ATTRS, Some([4, 0]), 0x400, 0);
    assert_ne!(first, second);
    assert_eq!(process::close(first), 0);
    let mut buf = [EDGE; 6];
    let mut needed = 0;
    assert_eq!(unsafe { query(first, 0, buf.as_mut_ptr().cast(), 48, &mut needed) }, INVALID_HANDLE);
    assert_eq!(buf, [EDGE; 6]);
    basic(second, 4);
    assert_eq!(process::close(second), 0);
    basic(CURRENT, 4);
}

#[test]
fn nested_calls_restore_the_outer_identity_and_leave_another_caller_alone() {
    let other = process::Caller::new();
    wddm::CALLER.with(|caller| {
        assert_eq!((caller.id(), other.id()), (4, 4));
        let handle = caller.during(1234, || {
            let handle = open(&ATTRS, Some([1234, 0]), 0x400, 0);
            basic(handle, 1234);
            caller.during(77, || {
                assert_eq!((caller.id(), other.id()), (77, 4));
                basic(CURRENT, 77);
                assert!(!process::reference(handle, 0).is_ok());
                assert_eq!(process::close(handle), INVALID_HANDLE);
            });
            assert_eq!((caller.id(), other.id()), (1234, 4));
            basic(handle, 1234);
            assert_eq!(process::close(handle), 0);
            handle
        });
        assert_eq!((caller.id(), other.id()), (4, 4));
        assert!(!process::reference(handle, 0).is_ok());
        basic(CURRENT, 4);
    });
}

#[test]
fn a_full_table_reuses_space_without_reviving_the_old_handle() {
    const FULL: u32 = 0xc000_009a;
    let cid = Some([4, 0]);
    let handles: std::collections::BTreeSet<_> = (0..256)
        .map(|_| open(&ATTRS, cid, 0x400, 0))
        .collect();
    assert_eq!(handles.len(), 256);
    assert!(handles.iter().all(|&h| process::owns(h) && process::reference(h, 0).is_ok()));
    open(&ATTRS, cid, 0x400, FULL);
    let expired = *handles.first().unwrap();
    assert_eq!(process::close(expired), 0);
    let replacement = open(&ATTRS, cid, 0x1000, 0);
    assert!(!handles.contains(&replacement));
    assert!(!process::reference(expired, 0).is_ok());
    assert_eq!(process::close(expired), INVALID_HANDLE);
    basic(replacement, 4);
    open(&ATTRS, cid, 0x1000, FULL);
}

#[test]
fn stopping_the_domain_invalidates_all_open_handles() {
    let a = open(&ATTRS, Some([4, 0]), 0x400, 0);
    let b = open(&ATTRS, Some([4, 0]), 0x1000, 0);
    context::domain().unwrap().processes.lock().stop();
    for handle in [a, b] {
        assert!(!process::reference(handle, 0).is_ok());
        assert_eq!(process::close(handle), INVALID_HANDLE);
    }
    open(&ATTRS, Some([4, 0]), 0x400, INVALID_HANDLE);
}

#[test]
fn current_pid_tracks_nested_requests_and_is_not_inherited_by_workers() {
    let pid = import!("PsGetCurrentProcessId", () -> u64);
    let current = import!("IoGetCurrentProcess", () -> u64);
    let number = import!("PsGetProcessId", (u64) -> u64);
    let mode = import!("ExGetPreviousMode", () -> u8);
    let check = |expected| unsafe {
        assert_eq!(mode(), u8::from(expected != 4));
        assert_eq!(pid(), expected);
        assert_eq!(number(current()), expected);
    };
    check(4);
    wddm::CALLER.with(|caller| {
        assert_eq!(caller.owner(), 0);
        caller.request(1234, 0x3000, || {
            check(1234);
            assert_eq!(caller.owner(), 0x3000);
            caller.request(2345, 0x5000, || {
                check(2345);
                assert_eq!(caller.owner(), 0x5000);
            });
            assert_eq!(caller.owner(), 0x3000);
            check(1234);
            assert_eq!(std::thread::spawn(move || unsafe { (pid(), mode()) }).join().unwrap(), (4, 0));
            check(1234);
        });
        assert_eq!(caller.owner(), 0);
    });
    check(4);
}

#[test]
fn a_kernel_handle_works_on_every_thread_of_the_driver() {
    let kernel = [48, 0, 0, 0x240, 0, 0];
    let (handle, own, object) = wddm::CALLER.with(|caller| caller.during(1234, || {
        let current = import!("IoGetCurrentProcess", () -> u64);
        (open(&kernel, Some([1234, 0]), 0x400, 0), open(&ATTRS, Some([1234, 0]), 0x400, 0), unsafe { current() })
    }));
    // Here the system calls, as on a worker.
    assert_eq!(process::reference(handle, 0x400), Ok(object));
    assert_eq!(process::reference(handle, 1), Err(DENIED));
    basic(handle, 1234);
    assert_eq!(process::close(own), INVALID_HANDLE);
    assert_eq!(process::close(handle), 0);
    assert_eq!(process::close(handle), INVALID_HANDLE);
    wddm::CALLER.with(|caller| caller.during(1234, || assert_eq!(process::close(own), 0)));
}
