//! Accounts and groups on the disk: a change counts only once it is stored.
use crate::fs::vfs;
use crate::kunit::TestContext;
use crate::task::users;

const PASSWD: &str = "/System/users/passwd";
const GROUP: &str = "/System/users/group";
/// Files are complete under this name before they replace the old one.
const NEXT: &str = "/System/users/directory/record.tmp";

pub fn stored_first(ctx: &mut TestContext) {
    if vfs::extent_test::on_test_root(|| changes(ctx)).is_none() {
        ctx.expect_true(false, "a system volume for the test");
    }
}

fn folders(ctx: &mut TestContext) {
    for (folder, mode) in [("/System", 0xFFF), ("/System/users", 0xF11), ("/System/settings", 0xF11), ("/System/users/directory", 0xF00), ("/Users", 0xF11)] {
        if vfs::lstat(folder).is_err() {
            ctx.expect_true(vfs::mkdir(folder).is_ok(), "a folder of the system");
        }
        let _ = vfs::set_mode(folder, mode);
    }
}

fn text(path: &str) -> alloc::string::String {
    alloc::string::String::from_utf8(vfs::read_file_to_vec(path).unwrap_or_default()).unwrap_or_default()
}

/// As if the disk refused the new file
fn refused(run: impl FnOnce()) -> bool {
    let _ = vfs::delete(NEXT);
    let made = vfs::mkdir(NEXT).is_ok();
    run();
    vfs::delete(NEXT).is_ok() && made
}

fn changes(ctx: &mut TestContext) {
    const LIST: &str = "root::0:0:Admin:/\neva:x:1000:1000:Eva:/Users/eva\n";
    ctx.expect_true(users::complete(LIST.as_bytes()), "a complete list");
    let cut = (0..LIST.len()).filter(|&n| n != "root::0:0:Admin:/\n".len());
    ctx.expect_true(cut.map(|n| &LIST.as_bytes()[..n]).all(|part| !users::complete(part)), "cut off within a line");
    ctx.expect_true(!users::complete(&[0; 64]) && !users::complete(b"eva:x:1000:1000:Eva:/\n"), "zeros, or without root");
    let _internal = vfs::enter::Internal::begin();
    folders(ctx);
    let uid = users::next_uid();
    ctx.expect_true(users::add_user("kunit-a", "one", uid, uid, "", "/"), "an account");
    ctx.expect_true(users::add_group("kunit-g", 1777), "a group");
    let (accounts, groups) = (text(PASSWD), text(GROUP));
    ctx.expect_true(accounts.contains("kunit-a:") && groups.contains("kunit-g:"), "both are stored");
    let private = vfs::lstat(PASSWD).is_ok_and(|s| s.mode == 0xF00 && s.uid == 0);
    ctx.expect_true(private, "nobody else reads the passwords");

    let done = refused(|| {
        ctx.expect_true(!users::add_user("kunit-b", "", uid + 1, uid + 1, "", "/"), "no second account");
        ctx.expect_true(users::lookup_username("kunit-b").is_none(), "not in memory either");
        ctx.expect_true(!users::change_password("kunit-a", "two"), "no new password");
        ctx.expect_true(users::authenticate("kunit-a", "one").is_some(), "the old one is still good");
        ctx.expect_true(!users::add_group("kunit-h", 1778) && !users::remove_group(1777), "no change of groups");
    });
    ctx.expect_true(done, "something was in the way");
    ctx.expect_true(text(PASSWD) == accounts && text(GROUP) == groups, "the files are untouched");

    ctx.expect_true(users::change_password("kunit-a", "two"), "it works again");
    ctx.expect_true(users::authenticate("kunit-a", "two").is_some(), "with the new password");
    ctx.expect_true(users::remove_user(uid) && users::remove_group(1777), "cleaned up");
    ctx.expect_true(!text(PASSWD).contains("kunit-a") && !text(GROUP).contains("kunit-g"), "on the disk as well");
}
