// SPDX-License-Identifier: MIT
//! What a driver writes for its developers, on the host
extern crate alloc;
use std::cell::RefCell;

thread_local! {
    static LINES: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}
#[macro_export]
macro_rules! serial_println {
    ($($part:tt)*) => { $crate::LINES.with_borrow_mut(|lines| lines.push(format!($($part)*))) };
}
mod storport {
    pub unsafe fn field<T: Copy>(p: *const u8, at: usize) -> T {
        p.add(at).cast::<T>().read_unaligned()
    }
    pub unsafe fn set<T: Copy>(p: *mut u8, at: usize, value: T) {
        p.add(at).cast::<T>().write_unaligned(value)
    }
}
mod calls {
    pub fn latest() {}
}
mod task {
    pub mod scheduler {
        pub fn current_tid() -> u32 {
            1
        }
    }
}
#[path = "../../../drivers/nt/trace.rs"]
mod trace;

#[test]
fn an_event_may_leave_out_a_part_that_it_announces() {
    let descriptor = [7u16, 0, 0, 0, 0, 0, 0, 0];
    let number = 0x1234u32;
    let parts = [[0u64, 38], [0, 0], [&raw const number as u64, 4], [c"words".as_ptr() as u64, 6]];
    let status = unsafe { trace::event(descriptor.as_ptr().cast(), parts.len() as u32, parts.as_ptr().cast()) };
    assert_eq!(status, 0);
    let lines = LINES.take();
    assert_eq!(lines, ["NT event 7: [none of 38 bytes] [none of 0 bytes] 0x1234 words"]);
}
