//! Built-in Intel 2D driver: what the start menu allows and the check on the screen.
use crate::drivers::gpu::firmware::Blitter;
use crate::drivers::gpu::intel_fb::trial::{first_copy, next, wish, Wish};
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::sync::spinlock::Spinlock;

pub static SUITE: TestSuite = TestSuite {
    name: "drivers::gpu::intel",
    cases: &[
        TestCase { name: "start_entries", run: start_entries },
        TestCase { name: "failed_starts", run: failed_starts },
        TestCase { name: "copy_reaches_the_screen", run: copy_reaches_the_screen },
    ],
};

fn start_entries(ctx: &mut TestContext) {
    for (params, expected) in [
        ("", Wish::Nothing),
        ("bootlog", Wish::Nothing),
        ("bootlog gpu=intel2d", Wish::Test),
        ("bootlog gpu=pointer", Wish::Pointer),
        ("gpu=off", Wish::Nothing),
        ("bootlog gpu=i915", Wish::Nothing),
        ("gpu=intel2d setup", Wish::Nothing),
        ("gpu=intel2d gpu=off", Wish::Nothing),
        ("gpu=intel2dx", Wish::Nothing),
    ] {
        ctx.expect_true(wish(params) == expected, params);
    }
}

fn failed_starts(ctx: &mut TestContext) {
    ctx.expect_true(next(None) == Some(1), "first attempt");
    ctx.expect_true(next(Some(b"1\n")) == Some(2), "second attempt");
    ctx.expect_true(next(Some(b"2\n")).is_none(), "no third attempt");
}

/// Copies into `screen`, or into a cache that nobody writes back.
struct Fake<'a> {
    screen: &'a Spinlock<[u32; 64]>,
    cached: bool,
}

impl Blitter for Fake<'_> {
    fn ready(&self) -> bool { true }
    fn fill(&mut self, _: u32, _: u32, _: u32, _: u32, _: u32) -> bool { false }
    fn copy(&mut self, sx: u32, _: u32, dx: u32, _: u32, w: u32, _: u32) -> bool {
        if !self.cached {
            self.screen.lock().copy_within(sx as usize..(sx + w) as usize, dx as usize);
        }
        true
    }
}

fn copy_reaches_the_screen(ctx: &mut TestContext) {
    let picture: [u32; 64] = core::array::from_fn(|x| x as u32 * 3);
    for cached in [false, true] {
        let screen = Spinlock::new(picture);
        let mut card = Fake { screen: &screen, cached };
        let right = first_copy(
            &mut card,
            |x| screen.lock()[x as usize],
            |x, pixel| screen.lock()[x as usize] = pixel,
        );
        ctx.expect_true(right != cached, "a copy that stays in a cache is noticed");
        ctx.expect_true(*screen.lock() == picture, "the picture is as before");
    }
}
