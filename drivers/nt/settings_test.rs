// SPDX-License-Identifier: MIT
use super::{read_value, FAILURE};

/// A driver whose setting is missing goes on with the record it came with.
pub(crate) fn test_missing_setting(ctx: &mut crate::kunit::TestContext) {
    let (own, name) = ([0u8; 24], [0u8; 16]);
    let (mut status, mut out) = (0, own.as_ptr() as u64);
    unsafe { read_value(&mut status, &mut out, 0, name.as_ptr(), 2) };
    ctx.expect_true(status == FAILURE, "the setting is reported as missing");
    ctx.expect_true(out == own.as_ptr() as u64, "the driver's record stays");
    for stray in [0, 0x8, 0x7000_0000_0000, 0xdead_beef_0000_0000] {
        out = stray;
        unsafe { read_value(&mut status, &mut out, 0, name.as_ptr(), 2) };
        ctx.expect_true(status == FAILURE && out == 0, "what is no memory becomes zero");
    }
}

/// A question to the bus driver is refused, and the driver that asks goes on.
pub(crate) fn test_refused_question(ctx: &mut crate::kunit::TestContext) {
    type Build = unsafe extern "win64" fn(u32, u64, u64, u32, u64, u32, u8, u64, u64) -> *mut u8;
    type Call = unsafe extern "win64" fn(u64, *mut u8) -> u32;
    let find = |name| crate::drivers::nt::objects::find(name).unwrap_or(0);
    let (build, call) = (find("IoBuildDeviceIoControlRequest"), find("IofCallDriver"));
    ctx.expect_true(build != 0 && call != 0, "both calls are there");
    if build == 0 || call == 0 {
        return;
    }
    let status = unsafe {
        let build: Build = core::mem::transmute(build as usize);
        let call: Call = core::mem::transmute(call as usize);
        call(0, build(0x32_c018, 0, 0, 0, 0, 0, 0, 0, 0))
    };
    ctx.expect_true(status >> 30 == 3, "the question is refused");
}
