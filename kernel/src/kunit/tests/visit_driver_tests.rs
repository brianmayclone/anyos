//! Which drivers from outside the kernel accepts during a visit.
use crate::drivers::module::trying::{accepted, lookup, KEY};
use crate::kunit::{TestCase, TestContext, TestSuite};
use alloc::vec::Vec;

pub static SUITE: TestSuite = TestSuite {
    name: "drivers::visit_driver",
    cases: &[TestCase { name: "signature", run: signature }, TestCase { name: "services", run: services }],
};

/// Permission for the kernel "test", its signature and the file "not a driver"
const SIGNED: &[u8] = include_bytes!("../../../../tests/drivers/visit_permit.bin");
const FILE: usize = 12;
const NUMBER: [u8; 16] = [0x11; 16];

fn signature(ctx: &mut TestContext) {
    ctx.expect_true(accepted(SIGNED, &NUMBER, "test").is_ok(), "what the developer signed");
    ctx.expect_true(accepted(SIGNED, &[0x12; 16], "test").is_err(), "not in another visit");
    ctx.expect_true(accepted(SIGNED, &[0; 16], "test").is_err(), "not without a visit");
    ctx.expect_true(accepted(SIGNED, &NUMBER, "tesu").is_err(), "not on another kernel");
    ctx.expect_true(accepted(SIGNED, &NUMBER, "").is_err(), "not on an unknown kernel");
    let changed = |at: usize| {
        let mut data: Vec<u8> = SIGNED.into();
        data[at] ^= 1;
        accepted(&data, &NUMBER, "test").is_err()
    };
    let signature = SIGNED.len() - FILE - KEY;
    ctx.expect_true(changed(SIGNED.len() - 1), "not another file");
    ctx.expect_true(changed(signature) && changed(SIGNED.len() - FILE - 1), "not with a changed signature");
    ctx.expect_true((4..signature).step_by(7).all(changed), "not with a changed permission");
    ctx.expect_true((0..4).all(changed), "not with another length");
    for end in [0, 3, 4, signature, signature + KEY, SIGNED.len() - 1] {
        ctx.expect_true(accepted(&SIGNED[..end], &NUMBER, "test").is_err(), "not a part");
    }
}

fn services(ctx: &mut TestContext) {
    for name in ["ak_alloc", "ak_pci_at", "ak_map_range", "ak_irq_open", "ak_log_from"] {
        ctx.expect_true(lookup(name).is_some(), name);
    }
    for name in ["ak_file", "ak_acpi", "ak_backlight", "ak_gpu_temperature", "ak_display", "ak_display_begin", "ak_screen", "ak_device_new", "ak_user_hold", "ak_none"] {
        ctx.expect_true(lookup(name).is_none(), name);
    }
}
