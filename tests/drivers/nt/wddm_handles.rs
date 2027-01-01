// SPDX-License-Identifier: MIT
//! Objects behind handles of drivers.
//! rustc --edition 2021 --test tests/drivers/nt/wddm_handles.rs -o /tmp/t && /tmp/t
extern crate alloc;

mod context {
    use std::{cell::Cell, sync::{atomic::AtomicBool, Mutex, MutexGuard}};
    pub struct Lock<T>(Mutex<T>);
    impl<T> Lock<T> {
        pub fn lock(&self) -> MutexGuard<'_, T> { self.0.lock().unwrap() }
    }
    pub struct Domain { pub apart: AtomicBool, pub threads: Lock<crate::handles::Threads> }
    thread_local!(static NOW: Cell<Option<&'static Domain>> = const { Cell::new(None) });
    pub fn domain() -> Option<&'static Domain> { NOW.get() }
    pub fn enter(apart: bool) -> &'static Domain {
        let d = Box::leak(Box::new(Domain { apart: AtomicBool::new(apart), threads: Lock(Default::default()) }));
        NOW.set(Some(d));
        d
    }
}
mod events {
    pub fn owns(handle: u64) -> bool { handle == 0x4556 }
    pub fn reference(_: u64, _: u32) -> Result<u64, u32> { Ok(0xe0) }
}
mod process {
    pub fn owns(handle: u64) -> bool { handle == 0x5052 }
    pub fn reference(_: u64, _: u32) -> Result<u64, u32> { Ok(0xf0) }
}
#[path = "../../../drivers/nt/executive/handles.rs"]
mod handles;

const BAD: u32 = 0xc000_0008;
const WRONG: u32 = 0xc000_0024;
const OBJECT: u64 = 0xffff_ffff_86c2_aa10;

fn ask(handle: u64, kind: u64, mode: u8) -> (u32, u64) {
    let mut out = 7;
    (unsafe { handles::reference(handle, 0x10_0000, kind, mode, &mut out, 0) }, out)
}

#[test]
fn a_foreign_number_is_no_object_in_either_mode() {
    context::enter(true);
    for handle in [0, 4, 0x1234, OBJECT, u64::MAX] {
        for mode in [0, 1] {
            for kind in [0, handles::THREAD, handles::EVENT] {
                assert_eq!(ask(handle, kind, mode), (BAD, 7), "{handle:#x} {mode}");
            }
        }
    }
}

#[test]
fn a_thread_is_found_by_the_kernel_only_and_until_it_is_removed() {
    let d = context::enter(true);
    assert!(d.threads.lock().add(OBJECT));
    assert_eq!(ask(OBJECT, handles::THREAD, 0), (0, OBJECT));
    assert_eq!(ask(OBJECT, 0, 0), (0, OBJECT));
    assert_eq!(ask(OBJECT, handles::EVENT, 0), (WRONG, 7));
    assert_eq!(ask(OBJECT, handles::THREAD, 1), (BAD, 7));
    d.threads.lock().remove(OBJECT);
    assert_eq!(ask(OBJECT, handles::THREAD, 0), (BAD, 7));
    // Another driver does not know it.
    assert!(d.threads.lock().add(OBJECT));
    context::enter(true);
    assert_eq!(ask(OBJECT, handles::THREAD, 0), (BAD, 7));
}

#[test]
fn other_drivers_keep_addresses_but_not_for_programs() {
    context::enter(false);
    assert_eq!(ask(OBJECT, 0, 0), (0, OBJECT));
    assert_eq!(ask(OBJECT, 0, 1), (BAD, 7));
}

#[test]
fn own_handles_go_to_their_tables() {
    context::enter(true);
    assert_eq!(ask(0x4556, handles::EVENT, 0), (0, 0xe0));
    assert_eq!(ask(0x4556, handles::THREAD, 0), (WRONG, 7));
    assert_eq!(ask(0x5052, 0, 0), (0, 0xf0));
    assert_eq!(ask(0x5052, handles::THREAD, 0), (WRONG, 7));
    assert!(ask(0x4556, 0, 1).0 != 0 && ask(0x5052, 0, 1).0 != 0);
}
