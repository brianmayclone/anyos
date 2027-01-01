// SPDX-License-Identifier: MIT
//! Host checks of per-driver PE section references. No pages are mapped.
use std::sync::Arc;

#[path = "../../../drivers/nt/system/sections.rs"]
mod sections;

mod context {
    use super::sections::Table;
    use std::cell::RefCell;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Mutex, MutexGuard};

    #[derive(Default)]
    pub struct Sections(Mutex<Table>);
    impl Sections {
        pub fn lock(&self) -> MutexGuard<'_, Table> {
            self.0.lock().unwrap()
        }
    }

    #[derive(Default)]
    pub struct Domain {
        pub sections: Sections,
        stopped: AtomicBool,
    }
    impl Domain {
        pub fn dead(&self) -> bool {
            self.stopped.load(Ordering::Acquire)
        }
        pub fn stop(&self) {
            self.stopped.store(true, Ordering::Release);
        }
    }

    thread_local! {
        pub static CURRENT: RefCell<Option<Arc<Domain>>> = const { RefCell::new(None) };
    }
    pub fn domain() -> Option<Arc<Domain>> {
        CURRENT.with_borrow(Clone::clone)
    }
}

const BASE: u64 = 0xffff_8000_1210_0000;

fn image() -> Arc<context::Domain> {
    let owner = Arc::new(context::Domain::default());
    let ranges = [(0x1000, 0x1800), (0x1800, 0x1900), (0x2000, 0x2100)];
    sections::bind(&owner, BASE, ranges.into_iter());
    context::CURRENT.set(Some(owner.clone()));
    owner
}

fn count(owner: &context::Domain, handle: u64) -> Option<u64> {
    owner.sections.lock().count(handle)
}

#[test]
fn addresses_select_half_open_sections_excluding_headers_and_gaps() {
    let owner = image();
    for address in [
        0,
        BASE - 1,
        BASE,
        BASE + 0xfff,
        BASE + 0x1900,
        BASE + 0x1fff,
        BASE + 0x2100,
        u64::MAX,
    ] {
        assert_eq!(sections::lock(address), 0, "address {address:#x}");
    }
    let first = sections::lock(BASE + 0x1000);
    assert_ne!(first, 0);
    assert_eq!(sections::lock(BASE + 0x17ff), first);
    let next = sections::lock(BASE + 0x1800);
    assert_ne!(next, 0);
    assert_ne!(next, first);
    assert_eq!(sections::lock(BASE + 0x18ff), next);
    let last = sections::lock(BASE + 0x2000);
    assert!(![0, first, next].contains(&last));
    assert_eq!(count(&owner, first), Some(2));
    assert_eq!(count(&owner, next), Some(2));
    assert_eq!(count(&owner, last), Some(1));
}

#[test]
fn duplicate_locks_balance_and_extra_unlocks_do_not_underflow() {
    let owner = image();
    let handle = sections::lock(BASE + 0x1000);
    assert_ne!(handle, 0);
    assert_eq!(sections::lock(BASE + 0x1000), handle);
    sections::by_handle(handle);
    assert_eq!(count(&owner, handle), Some(3));
    for remaining in [2, 1, 0, 0] {
        sections::unlock(handle);
        assert_eq!(count(&owner, handle), Some(remaining));
    }
    sections::by_handle(handle);
    assert_eq!(count(&owner, handle), Some(1));
    for invalid in [0, u64::MAX] {
        sections::by_handle(invalid);
        assert_eq!(count(&owner, handle), Some(1));
        sections::unlock(invalid);
        assert_eq!(count(&owner, handle), Some(1));
    }
}

#[test]
fn identical_virtual_addresses_do_not_share_handles_between_domains() {
    let first = image();
    let a = sections::lock(BASE + 0x1000);
    let second = image();
    let b = sections::lock(BASE + 0x1000);
    assert_ne!(a, b);
    assert_eq!(count(&second, a), None);
    sections::unlock(a);
    assert_eq!(count(&first, a), Some(1));
    assert_eq!(count(&second, b), Some(1));
    sections::by_handle(a);
    assert_eq!(count(&first, a), Some(1));
    assert_eq!(count(&second, b), Some(1));
    context::CURRENT.set(None);
    assert_eq!(sections::lock(BASE + 0x1000), 0);
    sections::unlock(b);
    assert_eq!(count(&second, b), Some(1));
}

#[test]
fn teardown_discards_outstanding_references_and_reloading_rejects_stale_handles() {
    let owner = image();
    let old = sections::lock(BASE + 0x1000);
    sections::by_handle(old);
    assert_eq!(count(&owner, old), Some(2));
    owner.stop();
    assert_eq!(sections::lock(BASE + 0x1000), 0);
    sections::end(&owner);
    assert_eq!(count(&owner, old), None);
    let new_owner = image();
    let current = sections::lock(BASE + 0x1000);
    assert_ne!(current, old);
    sections::by_handle(old);
    assert_eq!(count(&new_owner, current), Some(1));
    sections::unlock(old);
    assert_eq!(count(&new_owner, current), Some(1));
    assert_eq!(count(&new_owner, old), None);
}
