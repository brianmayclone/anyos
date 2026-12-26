//! The account of approved Windows installations is no administrator.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::syscall::handlers::authorization::administrator;
use crate::task::users::{self, windows_setup::{available, GID, NAME, UID}};

pub static SUITE: TestSuite = TestSuite {
    name: "users::windows_setup",
    cases: &[
        TestCase { name: "ordinary_account", run: ordinary_account },
        TestCase { name: "reserved", run: reserved },
        TestCase { name: "unknown_account", run: unknown_account },
    ],
};

fn ordinary_account(ctx: &mut TestContext) {
    ctx.expect_true(available(), "nobody else has the number");
    ctx.expect_true(users::lookup_gid_for_uid(UID) == GID && GID != 0, "a group of its own");
    ctx.expect_true(!users::is_member(UID, 0), "not in the group of administrators");
    ctx.expect_true(!administrator(UID, users::lookup_gid_for_uid(UID)), "no administrator");
    ctx.expect_true(administrator(0, 0), "root is one");
}

fn reserved(ctx: &mut TestContext) {
    ctx.expect_true(!users::add_user("somebody", "", UID, 1000, "", "/"), "the number is taken");
    ctx.expect_true(!users::add_user("somebody", "", 1000, GID, "", "/"), "the group is taken");
    ctx.expect_true(!users::add_user("Windows-Setup", "", 1000, 1000, "", "/"), "the name is taken");
    ctx.expect_true(!users::add_group("somebody", GID), "no second group");
    ctx.expect_true(users::lookup_uid(UID).is_none(), "nobody can sign in");
    ctx.expect_true(users::next_uid() >= 1000, "people start at 1000");
    let mut name = [0; 32];
    let len = users::get_username(UID, &mut name);
    ctx.expect_true(&name[..len] == NAME.as_bytes(), "lists show its name");
}

fn unknown_account(ctx: &mut TestContext) {
    // An account that was removed must not end up in group 0.
    ctx.expect_true(users::lookup_uid(64000).is_none(), "unknown");
    ctx.expect_true(users::lookup_gid_for_uid(64000) == 64000, "a group of its own");
    ctx.expect_true(!administrator(64000, users::lookup_gid_for_uid(64000)), "no administrator");
}
