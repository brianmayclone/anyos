// SPDX-License-Identifier: MIT
//! Host-side delivery of deferred work. No kernel threads run here.
use super::*;

fn referenced_event() -> (u64, std::sync::Weak<events::Event>) {
    let mut handle = 0;
    assert_eq!(unsafe { events::create(&mut handle, WAIT, null(), 1, 1) }, OK);
    let weak = std::sync::Arc::downgrade(&events::get(handle, WAIT).unwrap());
    let object = events::reference(handle, WAIT).unwrap();
    assert_eq!(events::close(handle), OK);
    (object, weak)
}

fn idle() -> bool {
    WORK.with_borrow(|jobs| jobs.is_empty())
}

#[test]
fn only_the_last_event_reference_defers_storage_release() {
    let (object, weak) = referenced_event();
    assert_eq!(events::adjust(object, true), Some(2));
    unsafe { deferred::defer(object) };
    assert!(idle());
    assert_eq!(events::adjust(object, true), Some(2));
    assert_eq!(events::adjust(object, false), Some(1));
    unsafe { deferred::defer(object) };
    assert!(!idle());
    assert_eq!(events::adjust(object, true), None);
    assert!(weak.upgrade().is_some());
    deliver();
    assert!(weak.upgrade().is_none());
}

#[test]
fn direct_event_release_returns_remaining_count_and_drops_immediately() {
    let (object, weak) = referenced_event();
    assert_eq!(events::adjust(object, true), Some(2));
    assert_eq!(unsafe { deferred::direct(object) }, 1);
    assert!(weak.upgrade().is_some());
    assert_eq!(unsafe { deferred::direct(object) }, 0);
    assert!(weak.upgrade().is_none());
    assert!(idle());
}

fn device(bytes: &mut [u8; 0x150]) -> u64 {
    context::domain()
        .unwrap()
        .apart
        .store(true, std::sync::atomic::Ordering::Relaxed);
    let object = bytes.as_mut_ptr() as u64;
    assert!(unsafe { stack::remember(object) });
    assert_eq!(stack::reference(object), Some(1));
    object
}

#[test]
fn device_requires_delete_pending_and_final_release_before_free() {
    let mut bytes = [0; 0x150];
    let object = device(&mut bytes);
    unsafe { deferred::defer(object) };
    assert!(idle());
    assert!(FREED.take().is_empty());
    assert_eq!(stack::reference(object), Some(1));
    assert_eq!(stack::reference(object), Some(2));
    assert!(!unsafe { stack::forget(object) });
    unsafe { deferred::defer(object) };
    assert!(idle());
    unsafe { deferred::defer(object) };
    assert!(!idle());
    assert_eq!(stack::reference(object), None);
    assert!(FREED.take().is_empty());
    deliver();
    assert_eq!(FREED.take(), [object]);
}

#[test]
fn foreign_domain_cannot_retire_a_device_or_an_event() {
    let mut bytes = [0; 0x150];
    let object = device(&mut bytes);
    assert!(!unsafe { stack::forget(object) });
    let (event, weak) = referenced_event();
    context::OTHER.set(true);
    context::domain()
        .unwrap()
        .apart
        .store(true, std::sync::atomic::Ordering::Relaxed);
    unsafe {
        deferred::defer(object);
        deferred::defer(event);
    }
    assert!(idle());
    assert!(FREED.take().is_empty());
    context::OTHER.set(false);
    assert!(weak.upgrade().is_some());
    assert_eq!(unsafe { deferred::direct(event) }, 0);
    assert!(weak.upgrade().is_none());
    assert_eq!(unsafe { deferred::direct(object) }, 0);
    assert_eq!(FREED.take(), [object]);
    assert!(idle());
}

#[test]
fn shutdown_drains_both_kinds_once_even_if_the_worker_runs_late() {
    let mut bytes = [0; 0x150];
    let object = device(&mut bytes);
    assert!(!unsafe { stack::forget(object) });
    let (event, weak) = referenced_event();
    unsafe {
        deferred::defer(event);
        deferred::defer(object);
    }
    assert!(!idle());
    assert!(weak.upgrade().is_some());
    assert!(FREED.take().is_empty());
    let owner = context::domain().unwrap();
    owner.stopped.set(true);
    deferred::end(owner);
    assert!(weak.upgrade().is_none());
    assert_eq!(FREED.take(), [object]);
    deferred::end(owner);
    deliver();
    assert!(FREED.take().is_empty());
}

#[test]
fn keeping_a_handle_prevents_deferred_deletion() {
    let mut handle = 0;
    assert_eq!(unsafe { events::create(&mut handle, WAIT, null(), 1, 0) }, OK);
    let object = events::reference(handle, WAIT).unwrap();
    let pin = events::get(handle, WAIT).unwrap();
    let weak = std::sync::Arc::downgrade(&pin);
    unsafe { deferred::defer(object) };
    assert!(idle());
    assert_eq!(events::close(handle), OK);
    assert_eq!(events::adjust(object, true), None);
    assert!(weak.upgrade().is_some());
    drop(pin);
    assert!(weak.upgrade().is_none());
}

#[test]
fn a_waiter_outlives_the_queued_release() {
    let (object, weak) = referenced_event();
    let pin = weak.upgrade().unwrap();
    unsafe { deferred::defer(object) };
    assert_eq!(events::adjust(object, true), None);
    deliver();
    assert!(weak.upgrade().is_some());
    drop(pin);
    assert!(weak.upgrade().is_none());
}
