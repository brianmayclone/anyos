//! Requests to stay awake: counts per kind and the end with the last owner.
use crate::drivers::awake::{Request, DISPLAY, SYSTEM};
use crate::kunit::{TestCase, TestContext, TestSuite};

pub static SUITE: TestSuite = TestSuite {
    name: "drivers::awake",
    cases: &[TestCase { name: "requests", run: requests }],
};

fn requests(ctx: &mut TestContext) {
    // The session of a complete system may run beside this test and use up
    // what counts once. Lasting requests stay visible.
    let others = crate::drivers::awake::take();
    let request = Request::default();
    ctx.expect_true(request.kinds() == 0 && !request.clear(SYSTEM), "nothing set");
    request.set(SYSTEM);
    request.set(SYSTEM | DISPLAY);
    ctx.expect_true(request.kinds() == 3 && crate::drivers::awake::take() == 3, "both");
    ctx.expect_true(request.clear(DISPLAY) && !request.clear(DISPLAY), "display once");
    ctx.expect_true(request.clear(SYSTEM) && request.kinds() == SYSTEM, "system twice");
    drop(request);
    ctx.expect_true(crate::drivers::awake::take() & !others == 0, "released");
    let sysinfo = crate::syscall::handlers::sys_sysinfo;
    ctx.expect_true(sysinfo(24, DISPLAY as u64, 0) == 0, "activity of a program");
}
