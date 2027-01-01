// SPDX-License-Identifier: MIT
//! Host checks of registration only. No bugcheck is triggered.
use super::{bugcheck, context};
use std::mem::{offset_of, size_of};
use std::ptr::null_mut;
use std::sync::atomic::{AtomicUsize, Ordering};

/// Win64 KBUGCHECK_REASON_CALLBACK_RECORD, independent of the implementation.
#[repr(C)]
#[derive(Default)]
struct Record {
    entry: [u64; 2],
    routine: u64,
    component: u64,
    checksum: u64,
    reason: u32,
    state: u8,
}

static CALLS: AtomicUsize = AtomicUsize::new(0);
static COMPONENT: &[u8] = b"fixture\0";

unsafe extern "win64" fn callback(_: u32, _: *mut Record, _: *mut u8, _: u32) {
    CALLS.fetch_add(1, Ordering::Relaxed);
}

impl Record {
    fn register(&mut self, reason: u32) -> u8 {
        unsafe {
            bugcheck::register(
                std::ptr::from_mut(self).cast(),
                callback as *const () as u64,
                reason,
                COMPONENT.as_ptr() as u64,
            )
        }
    }

    fn deregister(&mut self) -> u8 {
        unsafe { bugcheck::deregister(std::ptr::from_mut(self).cast()) }
    }

    fn check_inserted(&self, reason: u32) {
        assert_eq!(self.state, 1);
        assert_eq!(self.reason, reason);
        assert_eq!(self.routine, callback as *const () as u64);
        assert_eq!(self.component, COMPONENT.as_ptr() as u64);
    }
}

#[test]
fn win64_reason_records_are_reusable_after_deregistration() {
    assert_eq!(size_of::<Record>(), 48);
    assert_eq!(offset_of!(Record, routine), 16);
    assert_eq!(offset_of!(Record, component), 24);
    assert_eq!(offset_of!(Record, reason), 40);
    assert_eq!(offset_of!(Record, state), 44);
    let mut record = Record::default();
    for reason in 2..=7 {
        assert_eq!(record.register(reason), 1);
        record.check_inserted(reason);
        assert_eq!(record.deregister(), 1);
        assert_eq!(record.state, 0);
        assert_eq!(record.deregister(), 0);
    }
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
}

#[test]
fn invalid_arguments_and_nonempty_records_are_rejected() {
    let mut record = Record::default();
    let component = COMPONENT.as_ptr() as u64;
    unsafe {
        assert_eq!(
            bugcheck::register(null_mut(), callback as *const () as u64, 2, component),
            0
        );
        assert_eq!(bugcheck::deregister(null_mut()), 0);
        assert_eq!(
            bugcheck::register(std::ptr::from_mut(&mut record).cast(), 0, 2, component),
            0
        );
    }
    for reason in [0, 1, 8, u32::MAX] {
        assert_eq!(record.register(reason), 0);
        assert_eq!(record.state, 0);
    }
    record.state = 2;
    assert_eq!(record.register(2), 0);
    assert_eq!(record.state, 2);
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
}

#[test]
fn registration_belongs_to_the_record_and_its_driver() {
    let mut first = Record::default();
    let mut second = Record::default();
    assert_eq!(first.register(3), 1);
    assert_eq!(first.register(4), 0);
    assert_eq!(second.register(3), 1);
    let original = context::CURRENT.replace(Some(Default::default()));
    assert_eq!(first.deregister(), 0);
    assert_eq!(first.register(5), 0);
    first.check_inserted(3);
    context::CURRENT.set(original);
    assert_eq!(first.deregister(), 1);
    second.check_inserted(3);
    assert_eq!(second.deregister(), 1);
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
}

#[test]
fn stop_rejects_new_registrations_without_invoking_a_bugcheck_callback() {
    let mut live = Record::default();
    assert_eq!(live.register(7), 1);
    let domain = context::domain().unwrap();
    domain.stop();
    assert!(domain.dead());
    // The driver's existing record is no longer available for inspection.
    let mut fresh = Record::default();
    assert_eq!(fresh.register(2), 0);
    assert_eq!(fresh.state, 0);
    context::CURRENT.set(None);
    assert_eq!(fresh.register(2), 0);
    assert_eq!(fresh.deregister(), 0);
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
}

#[test]
fn full_table_rejects_without_touching_the_record_and_reuses_freed_slots() {
    let mut records: [Record; 33] = std::array::from_fn(|_| Record::default());
    for record in &mut records[..32] {
        assert_eq!(record.register(2), 1);
    }
    assert_eq!(records[32].register(3), 0);
    assert_eq!(records[32].state, 0);
    assert_eq!(records[32].routine, 0);
    assert_eq!(records[17].deregister(), 1);
    assert_eq!(records[32].register(3), 1);
    for (i, record) in records.iter_mut().enumerate() {
        assert_eq!(record.deregister(), u8::from(i != 17));
    }
}

#[test]
fn release_forgets_records_without_access_to_the_unloaded_image() {
    let domain = context::domain().unwrap();
    let mut record = Box::<Record>::default();
    assert_eq!(record.register(3), 1);
    drop(record);
    bugcheck::end(&domain);
    bugcheck::end(&domain);
    assert!(!domain.dead());
    assert_eq!(Record::default().register(2), 0);
    assert_eq!(CALLS.load(Ordering::Relaxed), 0);
}

#[test]
fn concurrent_calls_in_one_domain_claim_the_record_once() {
    let domain = context::domain().unwrap();
    let mut record = Record::default();
    let address = std::ptr::from_mut(&mut record) as usize;
    for insert in [true, false] {
        let start = std::sync::Barrier::new(4);
        std::thread::scope(|scope| {
            let callers: Vec<_> = (0..4)
                .map(|_| {
                    scope.spawn(|| {
                        context::CURRENT.set(Some(domain.clone()));
                        start.wait();
                        unsafe {
                            if insert {
                                bugcheck::register(
                                    address as *mut u8,
                                    callback as *const () as u64,
                                    4,
                                    COMPONENT.as_ptr() as u64,
                                )
                            } else {
                                bugcheck::deregister(address as *mut u8)
                            }
                        }
                    })
                })
                .collect();
            assert_eq!(
                callers.into_iter().map(|t| t.join().unwrap()).sum::<u8>(),
                1
            );
        });
        assert_eq!(record.state, u8::from(insert));
    }
}
