// SPDX-License-Identifier: MIT
//! Host-only driver queue with explicit dispatch. Callbacks run outside the queue borrow.
use super::field;
use std::cell::{Cell, RefCell};

#[path = "../../../drivers/nt/system/work.rs"]
mod work;

const CRITICAL: u32 = 0;
const DELAYED: u32 = 1;
const DEVICE: u64 = 0xabcd_1234_9876_5432;
const PARAMETER: u64 = 0xfeed_beef_0000_0123;

thread_local! {
    static WAITING: RefCell<work::Waiting> = RefCell::new(work::Waiting::new());
    static STORAGE: RefCell<Option<Box<[u64; 4]>>> = const { RefCell::new(None) };
    static SUBMISSIONS: Cell<u64> = const { Cell::new(0) };
    static CALLS: RefCell<Vec<(u64, u64, u64)>> = const { RefCell::new(Vec::new()) };
}

fn submit(item: work::Item) {
    let time = SUBMISSIONS.get() + 1;
    SUBMISSIONS.set(time);
    WAITING.with_borrow_mut(|queue| queue.push(item, time));
}

fn dispatch(time: u64, argument: u64) {
    let (item, since) = WAITING.with_borrow_mut(|queue| queue.pop()).unwrap();
    assert_eq!((since, item.argument()), (time, argument));
    unsafe { item.run() };
}

unsafe extern "win64" fn executive(parameter: u64) {
    CALLS.with_borrow_mut(|calls| calls.push((0, parameter, 0)));
}

unsafe extern "win64" fn io(device: u64, argument: u64) {
    CALLS.with_borrow_mut(|calls| calls.push((device, argument, 0)));
}

unsafe extern "win64" fn io_ex(device: u64, argument: u64, address: u64) {
    CALLS.with_borrow_mut(|calls| calls.push((device, argument, address)));
}

#[test]
fn critical_before_delayed_fifo_within_each_and_three_callback_signatures() {
    // Win64 WORK_QUEUE_ITEM has LIST_ENTRY, WorkerRoutine and Parameter.
    let mut a = [0, 0, executive as *const () as u64, PARAMETER];
    let mut b = [0, 0, executive as *const () as u64, PARAMETER + 1];
    let mut c = [DEVICE, 0, 0, 0];
    let mut d = [DEVICE + 1, 0, 0, 0];
    let address = d.as_mut_ptr() as u64;
    unsafe {
        work::io(c.as_mut_ptr().cast(), io as *const () as u64, DELAYED, PARAMETER + 2);
        work::executive(a.as_mut_ptr().cast(), CRITICAL);
        work::io_ex(d.as_mut_ptr().cast(), io_ex as *const () as u64, DELAYED, PARAMETER + 3);
        work::executive(b.as_mut_ptr().cast(), CRITICAL);
    }
    assert!(CALLS.with_borrow(|calls| calls.is_empty()));
    assert_eq!(WAITING.with_borrow(|queue| queue.len()), 4);
    dispatch(2, PARAMETER);
    dispatch(4, PARAMETER + 1);
    dispatch(1, PARAMETER + 2);
    dispatch(3, PARAMETER + 3);
    assert_eq!(
        CALLS.take(),
        [
            (0, PARAMETER, 0),
            (0, PARAMETER + 1, 0),
            (DEVICE, PARAMETER + 2, 0),
            (DEVICE + 1, PARAMETER + 3, address)
        ]
    );
    assert!(WAITING.with_borrow(|queue| queue.is_empty()));
}

unsafe extern "win64" fn again(device: u64, argument: u64, address: u64) {
    io_ex(device, argument, address);
    work::io(address as *mut u8, io as *const () as u64, DELAYED, argument + 1);
}

#[test]
fn duplicate_cannot_replace_pending_callback_but_callback_can_resubmit() {
    let mut item = [DEVICE, 0, 0, 0];
    let p = item.as_mut_ptr().cast::<u8>();
    unsafe {
        work::io_ex(p, again as *const () as u64, DELAYED, PARAMETER);
        work::io(p, io as *const () as u64, DELAYED, 1);
    }
    assert_eq!(WAITING.with_borrow(|queue| queue.len()), 1);
    dispatch(1, PARAMETER);
    dispatch(3, PARAMETER + 1);
    assert_eq!(
        CALLS.take(),
        [(DEVICE, PARAMETER, p as u64), (DEVICE, PARAMETER + 1, 0)]
    );
    assert!(WAITING.with_borrow_mut(|queue| queue.pop()).is_none());
}

unsafe extern "win64" fn release(parameter: u64) {
    executive(parameter);
    drop(STORAGE.take());
}

#[test]
fn executive_callback_can_release_its_own_storage() {
    STORAGE.set(Some(Box::new([0, 0, release as *const () as u64, PARAMETER])));
    let item = STORAGE.with_borrow_mut(|owned| owned.as_mut().unwrap().as_mut_ptr());
    unsafe {
        work::executive(item.cast(), DELAYED);
        work::executive(item.cast(), CRITICAL);
    }
    assert_eq!(WAITING.with_borrow(|queue| queue.len()), 1);
    dispatch(1, PARAMETER);
    assert_eq!(CALLS.take(), [(0, PARAMETER, 0)]);
    assert!(STORAGE.with_borrow(Option::is_none));
    assert!(WAITING.with_borrow(|queue| queue.is_empty()));
}

#[test]
fn unusable_items_never_enter_the_worker_queue() {
    let mut item = [0u64; 4];
    let routine = executive as *const () as u64;
    unsafe {
        work::executive(std::ptr::null_mut(), CRITICAL);
        work::executive(item.as_mut_ptr().cast(), DELAYED);
        work::io(item.as_mut_ptr().cast(), 0, DELAYED, PARAMETER);
        work::io_ex(std::ptr::null_mut(), routine, DELAYED, PARAMETER);
    }
    assert_eq!(SUBMISSIONS.get(), 0);
    assert!(WAITING.with_borrow(|queue| queue.is_empty()));
}

#[test]
fn work_of_every_kind_runs() {
    let mut items = [0u32, 1, 2, 3, 5, 6, 7, 32 + 12, 32 + 13].map(|queue| (queue, [0, 0, executive as *const () as u64, u64::from(queue)]));
    for (queue, item) in &mut items {
        unsafe { work::executive(item.as_mut_ptr().cast(), *queue) };
    }
    while let Some((item, _)) = WAITING.with_borrow_mut(|queue| queue.pop()) {
        unsafe { item.run() };
    }
    let order: Vec<u64> = CALLS.take().iter().map(|call| call.1).collect();
    assert_eq!(order, [0, 2, 5, 6, 45, 1, 3, 7, 44]);
}
