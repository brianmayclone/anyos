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
