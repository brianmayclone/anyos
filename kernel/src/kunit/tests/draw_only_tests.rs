//! Programs that only draw reach nothing but what they have open.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::syscall::*;
use crate::task::draw_only::{harmless, is_current, may_call, may_tell, may_use_stream};
use crate::task::restriction::{Limits, Restriction, ADMINISTRATORS, FULL};
use crate::task::{capabilities::*, users::driver_visit};

pub static SUITE: TestSuite = TestSuite {
    name: "task::draw_only",
    cases: &[
        TestCase { name: "for_good", run: for_good },
        TestCase { name: "refusals", run: refusals },
        TestCase { name: "calls", run: calls },
        TestCase { name: "every_number", run: every_number },
        TestCase { name: "streams", run: streams },
        TestCase { name: "beside_the_visit", run: beside_the_visit },
    ],
};

fn for_good(ctx: &mut TestContext) {
    let set = Limits { draw_only: true, ..Limits::NONE };
    ctx.expect_true(!Limits::NONE.draw_only && !Limits::NONE.inherited().draw_only, "nobody has it by itself");
    ctx.expect_true(set.inherited().inherited().draw_only, "threads, programs and theirs have it");
    let mut kept = set;
    kept.replace(Limits::NONE);
    ctx.expect_true(kept.draw_only, "other limits do not end it");
    // Given up by another thread after this one was made and before it belonged to the process.
    let mut late = Limits::NONE.inherited();
    late.give_up_with(&set);
    ctx.expect_true(late.draw_only && !late.local_only, "a thread that was being made has it too");
    late.give_up_with(&Limits { local_only: true, ..Limits::NONE });
    ctx.expect_true(late.draw_only && late.local_only, "both add up");
    let sandbox = Restriction::new(ADMINISTRATORS, None, FULL);
    kept.replace(Limits { process: sandbox, ..Limits::NONE });
    ctx.expect_true(kept.draw_only && kept.process == sandbox, "a sandbox comes on top");
    ctx.expect_true(!is_current(), "the kernel is no such program");
}

fn refusals(ctx: &mut TestContext) {
    let now = crate::syscall::handlers::sys_uptime_ms().wrapping_add(10_000);
    ctx.expect_true(may_tell(now), "the first refusal is written down");
    ctx.expect_true(!may_tell(now) && !may_tell(now.wrapping_add(999)), "the others of this second are not");
    ctx.expect_true(may_tell(now.wrapping_add(1000)), "one in the next second");
}

fn calls(ctx: &mut TestContext) {
    for call in [
        // Files and what has a name or a number
        SYS_OPEN, SYS_STAT, SYS_READDIR, SYS_UNLINK, SYS_RENAME, SYS_CHDIR, SYS_SHM_CREATE, SYS_SHM_MAP, SYS_SHM_MAP_TRANSFER,
        SYS_SHM_SIZE, SYS_SHM_DESTROY, SYS_PIPE_OPEN, SYS_PIPE_CREATE, SYS_PIPE_READ, SYS_PIPE_LIST, SYS_EVT_CHAN_CREATE,
        SYS_EVT_CHAN_EMIT, SYS_EVT_CHAN_SUBSCRIBE, SYS_DLL_LOAD, SYS_GETENV,
        // The network
        SYS_TCP_CONNECT, SYS_TCP_LISTEN, SYS_TCP_LISTEN_LOCAL, SYS_UDP_BIND, SYS_NET_DNS, SYS_NET_CONFIG,
        // Other programs and accounts
        SYS_FORK, SYS_EXEC, SYS_SPAWN, SYS_SPAWN_STREAMS, SYS_LXE_SPAWN, SYS_WXE_SPAWN, SYS_MXE_SPAWN, SYS_KILL, SYS_DEBUG_ATTACH,
        SYS_SET_IDENTITY, SYS_AUTHENTICATE, SYS_AUTHORIZE, SYS_RUN_AS_ADMIN, SYS_LISTUSERS,
        // The screen, sound and devices
        SYS_CAPTURE_SCREEN, SYS_AUDIO_CTL, SYS_CAMERA, SYS_DEVOPEN, SYS_GPU_3D_SUBMIT, SYS_GPU_VULKAN, SYS_PROTECT_CODE,
    ] {
        ctx.expect_true(!may_call(call), "a call that reaches something else");
    }
    for call in [SYS_EXIT, SYS_SLEEP, SYS_MMAP64, SYS_UPTIME_MS, SYS_WRITE, SYS_CLOSE, SYS_THREAD_CREATE, SYS_LXE_UNIX, SYS_DRAW_ONLY] {
        ctx.expect_true(may_call(call), "what drawing needs");
    }
}

/// A new call must not become one of these without somebody who decides it.
fn every_number(ctx: &mut TestContext) {
    let open = (0..4096).filter(|call| may_call(*call));
    ctx.expect_eq(open.count(), 32, "calls of a program that only draws");
    let reach = (0..4096).filter(|call| may_call(*call)).fold(0, |all, call| all | required_cap(call));
    ctx.expect_true(reach & !(CAP_FILESYSTEM | CAP_THREAD) == 0, "files only for what is open");
    ctx.expect_true(!may_call(u32::MAX), "no unknown call");
}

fn streams(ctx: &mut TestContext) {
    for operation in [1, 2, 3, 4, 9, 13, 21] {
        ctx.expect_true(may_use_stream(operation), "a connection that is open");
    }
    // 0 listens at a name, 5 to 7 pass or take more, 8 opens a graphics card, 14 takes a segment.
    for operation in [0, 5, 6, 7, 8, 10, 11, 12, 14, 15, 16, 17, 18, 19, 20, 22, 1 << 32 | 2, u64::MAX] {
        ctx.expect_true(!may_use_stream(operation), "nothing new");
    }
}

fn beside_the_visit(ctx: &mut TestContext) {
    ctx.expect_true((0..4096).all(|call| !harmless(call) || driver_visit::may_call(call)), "both lists begin with the same calls");
}
