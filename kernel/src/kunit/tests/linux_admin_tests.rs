//! No account and no foreign program becomes the user for Linux programs of an
//! administrator, and numbers of deleted accounts stay unused.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::syscall::handlers::authorization::administrator;
use crate::task::linux_identity::LinuxIdentity;
use crate::task::users::{self, linux_admin::{available, may_use, GID, NAME, UID}, number_after, parse_highest};

pub static SUITE: TestSuite = TestSuite {
    name: "users::linux_admin",
    cases: &[
        TestCase { name: "reserved", run: reserved },
        TestCase { name: "who_may_use_it", run: who_may_use_it },
        TestCase { name: "numbers", run: numbers },
        #[cfg(target_arch = "x86_64")]
        TestCase { name: "service_for_a_user", run: crate::syscall::windows::service_request::test },
        TestCase { name: "run_as_administrator", run: crate::syscall::handlers::authorization::elevation::test },
        TestCase { name: "approval_for_one_place", run: approval_for_one_place },
        TestCase { name: "caches_for_an_administrator", run: crate::syscall::handlers::authorization::work::test },
    ],
};

fn reserved(ctx: &mut TestContext) {
    ctx.expect_true(available(), "nobody has the number");
    ctx.expect_true(users::lookup_uid(UID).is_none() && !administrator(UID, GID), "no account and no administrator");
    ctx.expect_true(!users::add_user("somebody", "", UID, 1000, "", "/"), "the number is taken");
    ctx.expect_true(!users::add_user("somebody", "", 1000, GID, "", "/"), "the group is taken");
    ctx.expect_true(!users::add_user("LXE-Admin", "", 1000, 1000, "", "/"), "the name is taken");
    ctx.expect_true(!users::add_group("somebody", GID), "no second group");
    let mut name = [0; 32];
    let len = users::get_username(UID, &mut name);
    ctx.expect_true(&name[..len] == NAME.as_bytes(), "lists show its name");
}

/// What a question about `/Applications` and `/Library` can name, and where the answer holds
fn approval_for_one_place(ctx: &mut TestContext) {
    use crate::{fs::vfs::shared_place, syscall::handlers::authorization::covers};
    for place in ["/Applications/", "/library/", "/Applications/A b.app", "/Library/Fonts", "/Library/Fonts/", "/Applications/Games/"] {
        ctx.expect_true(shared_place(place), place);
    }
    for place in ["", "/", "//", "Applications/", "/Applications", "/Library", "/System/bin/", "/Users/ann/", "/Applications//", "/Applications/../System",
        "/Applications/./a", "/Applications/a\n", "/Applications/Terminal.app", "/Applications/Terminal.app/"] {
        ctx.expect_true(!shared_place(place), place);
    }
    let one = b"/Applications/Paint.app\0\0";
    for path in ["/Applications/Paint.app", "/applications/PAINT.app/Info.conf"] {
        ctx.expect_true(covers(one, path), path);
    }
    for path in ["/Applications", "/Applications/Paint.app2", "/Applications/Paint", "/Applications/Other.app", "/"] {
        ctx.expect_true(!covers(one, path), path);
    }
    let folder = b"/Applications/\0";
    ctx.expect_true(covers(folder, "/Applications/a") && covers(folder, "/applications/a/b"), "all in the folder");
    ctx.expect_true(!covers(folder, "/Applications") && !covers(folder, "/Library/a"), "not the folder itself or another");
    ctx.expect_true(covers(&[0; 128], "/Library/a"), "a question in general");
}

fn who_may_use_it(ctx: &mut TestContext) {
    let admin = u32::from(UID);
    let other = LinuxIdentity::initial();
    let mut launched = LinuxIdentity::initial();
    launched.set_for_administrator();
    ctx.expect_true(!may_use(&[admin], &[0, 0, 0], &other), "not every program of root");
    ctx.expect_true(!may_use(&[u32::MAX, admin, 5], &[1000; 3], &other), "in no place of the list");
    ctx.expect_true(may_use(&[1000, u32::MAX], &[0; 3], &other), "other numbers are not affected");
    ctx.expect_true(may_use(&[admin], &[0; 3], &launched), "the launcher of root");
    ctx.expect_true(may_use(&[admin], &[admin; 3], &other), "a program that already has it");
    ctx.expect_true(!launched.nest(0, 0).is_some_and(|inner| inner.for_administrator()), "not in a container");
    launched.uid_transition([0; 3], [UID; 3]);
    ctx.expect_true(launched.for_administrator(), "kept while it changes to that user");
    launched.uid_transition([UID; 3], [1001; 3]);
    ctx.expect_true(!launched.for_administrator(), "gone with another user");
}

fn numbers(ctx: &mut TestContext) {
    for (highest, next, why) in [
        (0, 1000, "people start at 1000"),
        (999, 1000, "after services"),
        (1000, 1001, "one after the other"),
        (UID - 2, UID - 1, "the last one"),
        (UID - 1, 0, "then there is none"),
        (UID, 0, "and never the reserved number"),
        (u16::MAX, 0, "and no overflow"),
    ] {
        ctx.expect_true(number_after(highest) == next, why);
    }
    ctx.expect_true(parse_highest(b"1004\n") == Some(1004), "a stored number");
    for broken in [&b""[..], b"1004", b"-1\n", b"999\n", b"59999\n", b"70000\n", b"\0\0\0\0\0", b"\xff\n"] {
        ctx.expect_true(parse_highest(broken).is_none(), "a broken file");
    }
}

/// The number of a deleted account is stored first. If that fails, the account
/// stays.
pub fn deleted_account(ctx: &mut TestContext) {
    if crate::fs::vfs::extent_test::on_test_root(|| delete_accounts(ctx)).is_none() {
        ctx.expect_true(false, "a system volume for the test");
    }
}

fn delete_accounts(ctx: &mut TestContext) {
    use crate::fs::vfs;
    const HIGHEST: &str = "/System/users/highest-uid";
    let _internal = vfs::enter::Internal::begin();
    for folder in ["/System", "/System/users"] {
        if vfs::lstat(folder).is_err() {
            ctx.expect_true(vfs::mkdir(folder).is_ok(), "the folder of the database");
        }
    }
    let _ = vfs::set_mode("/System/users", 0xF11);
    let add = |name: &str| {
        let uid = users::next_uid();
        let added = uid != 0 && users::add_user(name, "", uid, uid, "", "/");
        let _ = vfs::set_mode("/System/users/passwd", 0xF00);
        added.then_some(uid)
    };
    let Some(first) = add("kunit-first") else { return ctx.expect_true(false, "a first account") };
    ctx.expect_true(users::remove_user(first), "it can be deleted");
    let stored = |path| vfs::read_file_to_vec(path).ok().and_then(|bytes| parse_highest(&bytes));
    ctx.expect_true(stored(HIGHEST) == Some(first), "its number is stored");
    let Some(second) = add("kunit-second") else { return ctx.expect_true(false, "a second account") };
    ctx.expect_true(second == first + 1, "another number");

    // Something is in the way.
    ctx.expect_true(vfs::delete(HIGHEST).is_ok() && vfs::mkdir(HIGHEST).is_ok(), "a folder with this name");
    ctx.expect_true(!users::remove_user(second), "cannot be deleted now");
    ctx.expect_true(users::lookup_uid(second).is_some(), "the account is still there");
    ctx.expect_true(vfs::delete(HIGHEST).is_ok() && users::remove_user(second), "and can be deleted later");
    ctx.expect_true(stored(HIGHEST) == Some(second) && users::next_uid() == second + 1, "only upwards");
    let _ = vfs::delete(HIGHEST);
}
