// SPDX-License-Identifier: MIT
//! Win64 IRPs and a per-thread interrupt level. No bus driver is involved.
use super::{field, set};
use std::cell::Cell;

#[path = "../../../drivers/nt/system/cancel.rs"]
mod cancel;

mod context {
    use std::cell::Cell;

    thread_local! {
        static LEVEL: Cell<u8> = const { Cell::new(0) };
    }

    pub fn irql() -> u8 {
        LEVEL.get()
    }

    pub fn raise(level: u8) -> u8 {
        LEVEL.replace(irql().max(level))
    }

    pub fn lower(level: u8) {
        LEVEL.set(level)
    }
}

const HEADER: usize = 0xd0;
const FRAME: usize = 0x48;
const FIRST: u64 = 0x1234_5678_aaaa_bbbb;
const SECOND: u64 = 0x8765_4321_cccc_dddd;

#[repr(C, align(16))]
struct Irp([u8; HEADER + 2 * FRAME]);

impl Irp {
    fn new(location: u8, routine: u64) -> *mut u8 {
        let p = Box::into_raw(Box::new(Self([0; HEADER + 2 * FRAME]))).cast::<u8>();
        unsafe {
            set(p, 0, 6u16);
            set(p, 2, (HEADER + 2 * FRAME) as u16);
            set(p, 0x42, 2u8);
            set(p, 0x43, location);
            set(p, 0x68, routine);
            set(p, 0xb8, p.add(HEADER + (location as usize - 1) * FRAME));
            set(p, HEADER + 0x28, FIRST);
            set(p, HEADER + FRAME + 0x28, SECOND);
        }
        p
    }

    unsafe fn free(p: *mut u8) {
        drop(Box::from_raw(p.cast::<Self>()));
    }
}

#[test]
fn cancel_lock_preserves_the_previous_level() {
    for old in [0, 1, 2] {
        context::lower(old);
        let mut saved = 99;
        unsafe { cancel::acquire(&mut saved) };
        assert_eq!((saved, context::irql()), (old, 2));
        cancel::release(saved);
        assert_eq!(context::irql(), old);
    }
}

#[test]
fn no_routine_still_marks_the_irp_and_restores_irql() {
    for old in [0, 1, 2] {
        context::lower(old);
        let p = Irp::new(1, 0);
        unsafe {
            assert_eq!(cancel::cancel(p), 0);
            assert_eq!(field::<u8>(p, 0x44), 1);
            assert_eq!(context::irql(), old);
            Irp::free(p);
        }
    }
}

thread_local! {
    static SNAPSHOT: Cell<Option<(u64, u8, u8, u8, u64)>> = const { Cell::new(None) };
    static REENTER: Cell<Option<(u8, u8)>> = const { Cell::new(None) };
}

unsafe extern "win64" fn finish(device: u64, irp: *mut u8) {
    let old = field::<u8>(irp, 0x45);
    let routine = field::<u64>(irp, 0x68);
    SNAPSHOT.set(Some((device, context::irql(), old, field(irp, 0x44), routine)));
    cancel::release(old);
    if routine == 0 {
        REENTER.set(Some((cancel::cancel(irp), context::irql())));
    }
    // A completing routine may destroy the IRP before IoCancelIrp returns.
    Irp::free(irp);
}

#[test]
fn callback_sees_current_device_once_and_can_free_the_irp() {
    for (location, device, old) in [(1, FIRST, 0), (2, SECOND, 1), (3, 0, 2)] {
        context::lower(old);
        let p = Irp::new(location, finish as *const () as u64);
        assert_eq!(unsafe { cancel::cancel(p) }, 1);
        assert_eq!(SNAPSHOT.take(), Some((device, 2, old, 1, 0)));
        assert_eq!(REENTER.take(), Some((0, old)));
        assert_eq!(context::irql(), old);
    }
}

#[test]
fn racing_cancellations_take_the_routine_once() {
    use std::sync::{
        atomic::{AtomicUsize, Ordering},
        Barrier,
    };
    static CALLED: AtomicUsize = AtomicUsize::new(0);
    unsafe extern "win64" fn count(_: u64, irp: *mut u8) {
        CALLED.fetch_add(1, Ordering::SeqCst);
        cancel::release(field(irp, 0x45));
    }
    let start = Barrier::new(2);
    // Both callers keep the packet alive until they have joined.
    let address = Irp::new(1, count as *const () as u64) as usize;
    let attempt = |level| {
        context::lower(level);
        start.wait();
        let result = unsafe { cancel::cancel(address as *mut u8) };
        assert_eq!(context::irql(), level);
        result
    };
    let wins = std::thread::scope(|scope| {
        let other = scope.spawn(|| attempt(1));
        attempt(0) + other.join().unwrap()
    });
    unsafe { Irp::free(address as *mut u8) };
    assert_eq!((wins, CALLED.load(Ordering::SeqCst)), (1, 1));
}

#[test]
fn invalid_stack_pointer_is_not_followed() {
    let p = Irp::new(1, finish as *const () as u64);
    unsafe {
        set(p, 0xb8, 1u64);
        assert_eq!(cancel::cancel(p), 1);
    }
    assert_eq!(SNAPSHOT.take(), Some((0, 2, 0, 1, 0)));
}
