// SPDX-License-Identifier: MIT
//! Host checks of the Win64 DEVICE_INTERFACE_CHANGE_NOTIFICATION wire layout.
use super::{context, field, interfaces, pnp, register, Text, EXISTS, INVALID, NOT_FOUND, OK, UNSUPPORTED};
use std::cell::{Cell, RefCell};
use std::ptr::{null, null_mut};

const CLASS: [u8; 16] = [0x42; 16];
const ARG: u64 = 0xcafe_babe_0000_0001;
const ARRIVAL: [u8; 16] = [
    4, 0x40, 0x3a, 0xcb, 0xf0, 0x46, 0xd0, 0x11, 0xb0, 0x8f, 0, 0x60, 0x97, 0x13, 5, 0x3f,
];
const REMOVAL: [u8; 16] = [
    5, 0x40, 0x3a, 0xcb, 0xf0, 0x46, 0xd0, 0x11, 0xb0, 0x8f, 0, 0x60, 0x97, 0x13, 5, 0x3f,
];

#[derive(Debug, PartialEq)]
struct Event {
    version: u16,
    size: u16,
    kind: [u8; 16],
    class: [u8; 16],
    name: Vec<u16>,
    argument: u64,
}

fn expected(kind: [u8; 16], name: &Text) -> Event {
    Event {
        version: 1,
        size: 48,
        kind,
        class: CLASS,
        name: name.value(),
        argument: ARG,
    }
}

thread_local! {
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static CANCEL: Cell<u64> = const { Cell::new(0) };
    static DISABLE: Cell<bool> = const { Cell::new(false) };
    static RESULT: Cell<Option<u32>> = const { Cell::new(None) };
}

unsafe extern "win64" fn notify(data: *const u8, argument: u64) -> u32 {
    // Read by offset independently of the driver's Rust structure. Copy
    // everything before entering the driver again or returning to it.
    let link: *const u8 = field(data, 40);
    let bytes: u16 = field(link, 0);
    let capacity: u16 = field(link, 2);
    let buffer: *const u16 = field(link, 8);
    let name = if !buffer.is_null() && bytes % 2 == 0 && bytes.checked_add(2) == Some(capacity) {
        std::slice::from_raw_parts(buffer, capacity as usize / 2).to_vec()
    } else {
        Vec::new()
    };
    let event = Event {
        version: field(data, 0),
        size: field(data, 2),
        kind: field(data, 4),
        class: field(data, 20),
        name,
        argument,
    };
    EVENTS.with_borrow_mut(|events| events.push(event));
    let token = CANCEL.replace(0);
    if token != 0 {
        RESULT.set(Some(pnp::unregister_ex(token)));
    }
    if DISABLE.replace(false) {
        RESULT.set(Some(interfaces::enable(link, 0)));
    }
    OK
}

fn subscribe(flags: u32) -> u64 {
    let mut id = 0;
    let status = unsafe { pnp::register(2, flags, CLASS.as_ptr(), 1, notify as *const () as u64, ARG, &mut id) };
    assert_eq!(status, OK);
    assert_ne!(id, 0);
    id
}

#[test]
fn existing_only_replays_active_matching_links_and_changes_use_win64_layout() {
    let mut other = CLASS;
    other[15] += 1;
    let active = register(1, &CLASS, "żółć", OK);
    let inactive = register(2, &CLASS, "", OK);
    let unrelated = register(3, &other, "", OK);
    unsafe {
        assert_eq!(interfaces::enable(active.ptr(), 1), OK);
        assert_eq!(interfaces::enable(unrelated.ptr(), 1), OK);
        let first = subscribe(0);
        assert!(EVENTS.take().is_empty());
        let second = subscribe(1);
        assert_ne!(first, second);
        assert_eq!(EVENTS.take(), [expected(ARRIVAL, &active)]);
        assert_eq!(pnp::unregister(first), OK);
        assert_eq!(pnp::unregister_ex(first), INVALID);
        assert_eq!(interfaces::enable(unrelated.ptr(), 0), OK);
        assert_eq!(interfaces::enable(active.ptr(), 1), EXISTS);
        assert_eq!(interfaces::enable(inactive.ptr(), 0), NOT_FOUND);
        assert_eq!(interfaces::enable(inactive.ptr(), 1), OK);
        assert_eq!(interfaces::enable(active.ptr(), 0), OK);
        assert_eq!(
            EVENTS.take(),
            [expected(ARRIVAL, &inactive), expected(REMOVAL, &active)]
        );
        assert_eq!(pnp::unregister_ex(second), OK);
        assert_eq!(interfaces::enable(inactive.ptr(), 0), OK);
        assert!(EVENTS.take().is_empty());
    }
}

#[test]
fn callback_can_disable_the_link_and_cancel_its_own_registration() {
    let link = register(1, &CLASS, "", OK);
    let token = subscribe(0);
    unsafe {
        DISABLE.set(true);
        assert_eq!(interfaces::enable(link.ptr(), 1), OK);
        assert_eq!(RESULT.take(), Some(OK));
        assert_eq!(EVENTS.take(), [expected(ARRIVAL, &link), expected(REMOVAL, &link)]);
        CANCEL.set(token);
        assert_eq!(interfaces::enable(link.ptr(), 1), OK);
        assert_eq!(RESULT.take(), Some(OK));
        assert_eq!(interfaces::enable(link.ptr(), 0), OK);
        assert_eq!(pnp::unregister(token), INVALID);
        assert_eq!(EVENTS.take(), [expected(ARRIVAL, &link)]);
    }
}

#[test]
fn registrations_are_local_and_removed_at_stop() {
    let original = context::domain().unwrap();
    let token = subscribe(0);
    context::CURRENT.set(Some(Default::default()));
    let other = register(1, &CLASS, "", OK);
    unsafe {
        assert_eq!(pnp::unregister_ex(token), INVALID);
        assert_eq!(interfaces::enable(other.ptr(), 1), OK);
        assert!(EVENTS.take().is_empty());
        context::CURRENT.set(Some(original.clone()));
        let own = register(1, &CLASS, "", OK);
        assert_eq!(interfaces::enable(own.ptr(), 1), OK);
        assert_eq!(EVENTS.take(), [expected(ARRIVAL, &own)]);
        original.stop();
        assert_eq!(pnp::unregister_ex(token), INVALID);
        assert_ne!(
            pnp::register(2, 0, CLASS.as_ptr(), 1, notify as *const () as u64, ARG, &mut 0),
            OK
        );
    }
}

#[test]
fn invalid_subscriptions_are_not_retained() {
    let cb = notify as *const () as u64;
    let guid = CLASS.as_ptr();
    unsafe {
        assert_eq!(pnp::register(4, 0, guid, 1, cb, ARG, &mut 0), UNSUPPORTED);
        // Docks, and devices that go away: nothing to tell, also not for a class of zeros
        for kind in [1, 3] {
            let mut id = 0;
            assert_eq!(pnp::register(kind, 1, null(), 1, cb, ARG, &mut id), OK);
            let zeros = register(1, &[0; 16], "", OK);
            assert_eq!(interfaces::enable(zeros.ptr(), 1), OK);
            assert_eq!(interfaces::enable(zeros.ptr(), 0), OK);
            EVENTS.with_borrow(|events| assert_eq!(events.len(), 0));
            assert_eq!(pnp::unregister(id), OK);
        }
        assert_eq!(pnp::register(2, 2, guid, 1, cb, ARG, &mut 0), INVALID);
        assert_eq!(pnp::register(2, 0, null(), 1, cb, ARG, &mut 0), INVALID);
        assert_eq!(pnp::register(2, 0, guid, 0, cb, ARG, &mut 0), INVALID);
        assert_eq!(pnp::register(2, 0, guid, 1, 0, ARG, &mut 0), INVALID);
        assert_eq!(pnp::register(2, 0, guid, 1, cb, ARG, null_mut()), INVALID);
        assert_eq!(pnp::unregister(0), INVALID);
        let link = register(1, &CLASS, "", OK);
        assert_eq!(interfaces::enable(link.ptr(), 1), OK);
        assert!(EVENTS.take().is_empty());
    }
}

#[test]
fn removal_skips_later_recipients_of_the_same_event() {
    let a = subscribe(0);
    let b = subscribe(0);
    let link = register(1, &CLASS, "", OK);
    CANCEL.set(b);
    unsafe { assert_eq!(interfaces::enable(link.ptr(), 1), OK) };
    assert_eq!(RESULT.take(), Some(OK));
    assert_eq!(EVENTS.take(), [expected(ARRIVAL, &link)]);
    assert_eq!(pnp::unregister(a), OK);
}

#[test]
fn orderly_release_does_not_finish_an_active_callback() {
    use std::sync::mpsc::{channel, Receiver, Sender};
    use std::time::Duration;
    struct Pause {
        entered: Sender<()>,
        resume: Receiver<bool>,
        blocked: bool,
    }
    thread_local! {
        static PAUSE: Cell<Option<Pause>> = const { Cell::new(None) };
    }
    unsafe extern "win64" fn pause(_: *const u8, _: u64) -> u32 {
        let Some(mut state) = PAUSE.take() else { return INVALID };
        let _ = state.entered.send(());
        state.blocked = state.resume.recv_timeout(Duration::from_secs(5)).unwrap_or(false);
        PAUSE.set(Some(state));
        OK
    }
    let domain = context::domain().unwrap();
    let (entered, started) = channel();
    let (resume, next) = channel();
    let state = Pause {
        entered,
        resume: next,
        blocked: false,
    };
    let mut id = 0;
    unsafe {
        assert_eq!(
            pnp::register(2, 0, CLASS.as_ptr(), 1, pause as *const () as u64, 0, &mut id),
            OK
        );
    }
    let worker = std::thread::spawn(move || {
        context::CURRENT.set(Some(domain));
        PAUSE.set(Some(state));
        let link = register(1, &CLASS, "", OK);
        let status = unsafe { interfaces::enable(link.ptr(), 1) };
        (status, PAUSE.take().unwrap().blocked)
    });
    started.recv_timeout(Duration::from_secs(5)).unwrap();
    context::ON_WAIT.set(Some(resume));
    assert_eq!(pnp::unregister_ex(id), OK);
    assert_eq!(worker.join().unwrap(), (OK, true));
}

#[test]
fn the_caller_may_hold_a_lock_that_the_callback_takes() {
    thread_local! { static LOCK: RefCell<u32> = const { RefCell::new(0) }; }
    unsafe extern "win64" fn locks(_: *const u8, _: u64) -> u32 {
        LOCK.with_borrow_mut(|n| *n += 1);
        OK
    }
    let link = register(1, &CLASS, "", OK);
    unsafe {
        let cb = locks as *const () as u64;
        assert_eq!(pnp::register(2, 0, CLASS.as_ptr(), 1, cb, 0, &mut 0), OK);
        crate::HOLD.set(true);
        LOCK.with_borrow_mut(|n| {
            assert_eq!(interfaces::enable(link.ptr(), 1), OK);
            assert_eq!(*n, 0);
        });
        for run in crate::LATER.take() {
            run(0);
        }
        crate::HOLD.set(false);
        assert_eq!(LOCK.take(), 1);
        // Who asks for what is there already hears of it at once, as in Windows.
        assert_eq!(pnp::register(2, 1, CLASS.as_ptr(), 1, cb, 0, &mut 0), OK);
        assert_eq!(LOCK.take(), 1);
    }
}
