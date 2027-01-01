// SPDX-License-Identifier: MIT
//! Host-side Win64 PnP calls against two display driver domains.
use std::sync::atomic::{AtomicBool, Ordering};
use std::cell::Cell;

#[path = "../../../drivers/nt/wddm/relations.rs"]
mod relations;

mod adapter {
    use super::*;
    #[derive(Default)]
    pub struct Domain(AtomicBool);
    impl Domain {
        pub fn dead(&self) -> bool { self.0.load(Ordering::Acquire) }
        pub fn stop(&self) { self.0.store(true, Ordering::Release); }
    }

    #[derive(Default)]
    pub struct Host { pub domain: Domain }

    #[derive(Default)]
    pub struct Adapter {
        pub host: Host,
        pub object: u64,
        pub changed: AtomicBool,
    }
    thread_local! {
        static HERE: Cell<Option<&'static Adapter>> = const { Cell::new(None) };
    }
    pub fn current() -> Option<&'static Adapter> { HERE.get() }
    pub fn enter(pdo: u64) -> &'static Adapter {
        let adapter = Box::leak(Box::new(Adapter { object: pdo, ..Default::default() }));
        HERE.set(Some(adapter));
        adapter
    }
}

#[test]
fn only_bus_relations_for_the_current_live_pdo_change() {
    let invalidate: extern "win64" fn(u64, u32) = relations::invalidate;
    invalidate(47, 0);
    let first = adapter::enter(47);
    let second = adapter::enter(48);
    invalidate(47, 0);
    invalidate(0, 0);
    for relation in [1, 2, 3, 4, 5, 6, 7, u32::MAX] {
        invalidate(48, relation);
    }
    assert!(!first.changed.load(Ordering::Acquire));
    assert!(!second.changed.load(Ordering::Acquire));
    invalidate(48, 0);
    assert!(second.changed.swap(false, Ordering::AcqRel));
    second.host.domain.stop();
    invalidate(48, 0);
    assert!(!second.changed.load(Ordering::Acquire));
}

#[test]
fn fixed_pci_slots_never_advertise_eject_and_keep_unrelated_flags() {
    assert_eq!(relations::fixed_capabilities(0), 0);
    assert_eq!(relations::fixed_capabilities(u32::MAX), 0xfffe_ffe7);
    let a = adapter::enter(47);
    let eject: extern "win64" fn(u64) = relations::eject;
    for pdo in [0, 47, 48, u64::MAX] { eject(pdo); }
    assert!(!a.host.domain.dead());
    assert!(!a.changed.load(Ordering::Acquire));
}
