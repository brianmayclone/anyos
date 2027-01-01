// SPDX-License-Identifier: MIT
//! The record of what keeps the processors from resting, read without a kernel
#![allow(dead_code)]
extern crate alloc;
mod sys {
    pub fn sysinfo(_: u32, _: &mut [u8]) -> u32 {
        u32::MAX
    }
}
#[path = "../../libs/stdlib/src/wakeups.rs"]
mod wakeups;

#[test]
fn an_older_kernel_has_no_record() {
    assert!(wakeups::Wakeups::read().is_none());
}
