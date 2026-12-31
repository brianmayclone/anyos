//! What a Windows program may have opened in the session of the user.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::syscall::windows::open_file::{command, has_all_rights};
use crate::task::restriction::{Limits, Restriction, ADMINISTRATORS, EVERYONE, FULL, LOW};

pub static SUITE: TestSuite = TestSuite {
    name: "windows::open_file",
    cases: &[
        TestCase { name: "callers", run: callers },
        TestCase { name: "kinds", run: kinds },
        TestCase { name: "names", run: names },
        TestCase { name: "driver packages", run: crate::syscall::windows::driver_setup::test },
        TestCase { name: "console events", run: console_events },
    ],
};

fn callers(ctx: &mut TestContext) {
    let all = |limits| has_all_rights(1000, Some(1000), Some(limits));
    ctx.expect_true(all(Limits::NONE), "the user's own program");
    ctx.expect_true(!has_all_rights(900, Some(1000), Some(Limits::NONE)), "another account");
    ctx.expect_true(!has_all_rights(0, Some(1000), Some(Limits::NONE)), "not even root");
    ctx.expect_true(!has_all_rights(1000, None, Some(Limits::NONE)), "nobody is signed in");
    ctx.expect_true(!has_all_rights(1000, Some(1000), None), "limits unknown");
    for fewer in [
        Restriction::new(ADMINISTRATORS, None, FULL),
        Restriction::new(0, Some(EVERYONE), FULL),
        Restriction::new(0, None, LOW),
    ] {
        ctx.expect_true(!all(Limits { process: fewer, ..Limits::NONE }), "a limited process");
        ctx.expect_true(!all(Limits { current: fewer, ..Limits::NONE }), "a limited thread");
    }
    ctx.expect_true(!all(Limits { acting: 2, ..Limits::NONE }), "acting for somebody");
    ctx.expect_true(!all(Limits { job: 1, ..Limits::NONE }), "limits of a job");
    ctx.expect_true(!all(Limits { home: Some((900, 900)), ..Limits::NONE }), "running as another user");
    ctx.expect_true(!all(Limits { lent: true, ..Limits::NONE }), "lent rights");
}

fn kinds(ctx: &mut TestContext) {
    for name in ["/c/a.txt", "/c/a.PDF", "/c/a.b.png", "/c/a.inf"] {
        ctx.expect_true(command(name, false, false).is_some(), "a document");
    }
    for name in [
        "/c/a.exe", "/c/a.BAT", "/c/a.cmd", "/c/a.msi", "/c/a.sh", "/c/a.apk", "/c/a.anypkg", "/c/a.lnk", "/c/a.js",
        "/c/a.html", "/c/a", "/c/a.txt.exe", "/c/.txt/a", "/c/a.", "/c/a.txt ",
    ] {
        ctx.expect_true(command(name, false, false).is_none(), "may hold code");
        ctx.expect_true(command(name, false, true).is_some(), "the user may start it");
    }
    ctx.expect_true(command("/c/x.app", true, false).is_none(), "a program of anyOS");
    ctx.expect_true(command("/c/x.APP/", true, false).is_none(), "spelled differently");
    ctx.expect_true(command("/c/x.app", true, true).as_deref() == Some("open --choose /c/x.app"), "starts for the user");
    ctx.expect_true(command("/c/v1.2", true, false).as_deref() == Some("open --folder /c/v1.2"), "a folder");
    ctx.expect_true(command("/c/two  gaps.txt", false, false).as_deref() == Some("open --choose /c/two  gaps.txt"), "spaces stay");
}

fn names(ctx: &mut TestContext) {
    for name in ["/c/a\" b.txt", "/c/a\n.txt", "a.txt", ""] {
        ctx.expect_true(command(name, false, true).is_none(), "not one plain path");
    }
    let long = |n| alloc::format!("/{}.txt", "a".repeat(n));
    // open --choose takes 14 bytes, /….txt five, the terminator one.
    ctx.expect_true(command(&long(4096 - 20), false, true).is_some_and(|line| line.len() == 4095), "just fits");
    ctx.expect_true(command(&long(4096 - 19), false, true).is_none(), "never cut");
}

fn console_events(ctx: &mut TestContext) {
    ctx.expect_true(crate::syscall::windows::console_events::checks::order(), "order, limits and hanging handlers");
}
