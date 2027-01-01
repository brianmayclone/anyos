//! Accounts and groups on the disk: a change counts only once it is stored,
//! and the first account of a new installation is there completely or not at all.
use crate::fs::vfs;
use crate::kunit::TestContext;
use crate::syscall::handlers::authorization::administrator;
use crate::task::users::{self, first};

const PASSWD: &str = "/System/users/passwd";
const COPY: &str = "/System/users/directory/passwd.previous";
const GROUP: &str = "/System/users/group";
const MARKER: &str = "/System/settings/introduction";
/// Files are complete under this name before they replace the old one.
const NEXT: &str = "/System/users/directory/record.tmp";

pub fn stored_first(ctx: &mut TestContext) {
    if vfs::extent_test::on_test_root(|| changes(ctx)).is_none() {
        ctx.expect_true(false, "a system volume for the test");
    }
}

pub fn first_account(ctx: &mut TestContext) {
    if vfs::extent_test::on_test_root(|| create(ctx)).is_none() {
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
    damaged_lists(ctx);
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
    own_password(ctx, uid);
    ctx.expect_true(users::remove_user(uid) && users::remove_group(1777), "cleaned up");
    ctx.expect_true(!text(PASSWD).contains("kunit-a") && !text(GROUP).contains("kunit-g"), "on the disk as well");
}

/// Everybody changes the own password, whether they manage the computer or not.
fn own_password(ctx: &mut TestContext, uid: u16) {
    use crate::task::{scheduler, users::NewPassword};
    let tid = scheduler::current_tid();
    // Others never take the thread for the system, only its own calls do.
    let others = || (scheduler::thread_owner(tid), scheduler::thread_app_identity(tid).map(|t| t.1), scheduler::current_process_identity());
    let itself = || (scheduler::current_thread_uid(), scheduler::current_thread_gid(), scheduler::current_thread_is_root());
    scheduler::set_thread_identity(tid, uid, uid);
    let (seen, before) = (others(), itself());
    let during = scheduler::AsSystem::begin().map(|_system| (others(), itself()));
    let after = (others(), itself());
    scheduler::set_thread_identity(tid, 0, 0);
    ctx.expect_true(seen == (Some((uid, uid)), Some(uid), (uid, uid)) && before == (uid, uid, false), "an ordinary account");
    ctx.expect_true(during == Some((seen, (0, 0, true))), "others see the account while the thread writes for the system");
    ctx.expect_true(after == (seen, before), "and it ends");
    ctx.expect_true(users::add_user("kunit-c", "three", uid + 1, uid + 1, "", "/"), "one more account");
    for (name, other, id, gid, old) in [("kunit-a", "kunit-c", uid, 0, "two"), ("kunit-c", "kunit-a", uid + 1, uid + 1, "three")] {
        let before = text(PASSWD);
        scheduler::set_thread_identity(tid, id, gid);
        let tries = [(name, "wrong"), (name, ""), (other, "two"), (other, "three"), ("root", old), ("nobody-here", old)];
        let refused = tries.iter().all(|(name, old)| users::new_password(name, old, "x") == NewPassword::Refused);
        let same = (scheduler::current_thread_uid(), scheduler::current_thread_credentials().1) == (id, gid);
        scheduler::set_thread_identity(tid, 0, 0);
        ctx.expect_true(refused && same && text(PASSWD) == before, "not with a wrong password and not for others");

        scheduler::set_thread_identity(tid, id, gid);
        let changed = users::new_password(name, old, "new") == NewPassword::Stored;
        let same = (scheduler::current_thread_uid(), scheduler::current_thread_credentials().1) == (id, gid);
        scheduler::set_thread_identity(tid, 0, 0);
        ctx.expect_true(changed && same, "the own password, and no other rights afterwards");
        ctx.expect_true(users::authenticate(name, "new").is_some() && users::authenticate(name, old).is_none(), "only the new one counts");
        let after = text(PASSWD);
        let rest = |list: &str| -> alloc::vec::Vec<alloc::string::String> {
            list.lines().map(|line| {
                let mut parts: alloc::vec::Vec<&str> = line.split(':').collect();
                if parts[0] == name { parts[1] = ""; }
                parts.join(":")
            }).collect()
        };
        ctx.expect_true(after != before && rest(&after) == rest(&before), "nothing else in the list changes");
        ctx.expect_true(vfs::lstat(PASSWD).is_ok_and(|s| s.mode == 0xF00 && s.uid == 0), "still a file of the system");
        let not_saved = {
            let _ = vfs::mkdir(NEXT);
            scheduler::set_thread_identity(tid, id, gid);
            let result = users::new_password(name, "new", "x");
            scheduler::set_thread_identity(tid, 0, 0);
            let _ = vfs::delete(NEXT);
            result
        };
        ctx.expect_true(not_saved == NewPassword::NotSaved && text(PASSWD) == after, "a full disk is no wrong password");
        ctx.expect_true(users::change_password(name, old), "back to the old one");
    }
    ctx.expect_true(users::remove_user(uid + 1), "one account less");
}

/// Root without a password is only for a system that never had a list.
fn damaged_lists(ctx: &mut TestContext) {
    const GOOD: &[u8] = b"root:x:0:0:Admin:/\n";
    let put = |path: &str, list: Option<&[u8]>| {
        let _ = vfs::delete(path);
        if let Some(list) = list {
            write(path, list);
            let _ = vfs::set_mode(path, 0xF00);
        }
    };
    for (list, copy, result, what) in [
        (None, None, (false, false), "a system without a list"),
        (None, Some(GOOD), (true, false), "the copy replaces a lost list"),
        (None, Some(&GOOD[..9]), (false, true), "a damaged copy counts as damage"),
        (None, Some(&[][..]), (false, true), "so does an empty one"),
        (Some(GOOD), Some(&GOOD[..9]), (true, false), "the list is good, whatever the copy is"),
        (Some(&GOOD[..9]), None, (true, true), "a damaged list"),
    ] {
        put(PASSWD, list);
        put(COPY, copy);
        let (stored, damaged) = users::stored_accounts();
        ctx.expect_true((stored.is_some(), damaged) == result, what);
    }
    put(PASSWD, None);
    write(COPY, GOOD);
    let _ = vfs::set_mode(COPY, 0xFFF);
    ctx.expect_true(users::stored_accounts() == (None, true), "a copy that everybody could write is not used");
    put(COPY, None);
}

fn write(path: &str, data: &[u8]) {
    let _ = vfs::delete(path);
    let flags = crate::fs::file::FileFlags { read: false, write: true, append: false, create: true, truncate: true, sync: false };
    if let Ok(fd) = vfs::open(path, flags) {
        let _ = vfs::write(fd, data);
        let _ = vfs::close(fd);
    }
}

fn create(ctx: &mut TestContext) {
    let _internal = vfs::enter::Internal::begin();
    folders(ctx);
    // Every system has the group of administrators.
    let _ = users::add_group("root", 0);
    // As in every image. Its number is that of the first account.
    let common = users::add_group("users", 1000);
    write(PASSWD, b"root::0:0:Administrator:/\n");
    let _ = vfs::set_mode(PASSWD, 0xF00);
    ctx.expect_true(!first::needed() && first::create("eva", "secret", "Eva").is_none(), "not without the installer");
    write(MARKER, b"v1");
    ctx.expect_true(!first::needed() && first::create("eva", "secret", "Eva").is_none(), "not on older installations");
    write(MARKER, b"v2");
    ctx.expect_true(first::needed() && !first::administrator_exists(), "wanted on a new one");

    for (name, password, full) in [
        ("root", "secret", "Eva"), ("Eva", "secret", "Eva"), ("eva:0", "secret", "Eva"), ("../eva", "secret", "Eva"),
        ("users", "secret", "Eva"), ("eva", "", "Eva"), ("eva", "secret", "Eva:0:0:x:/"), ("eva", "secret", "Eva\nroot::0:0::/"),
    ] {
        ctx.expect_true(first::create(name, password, full).is_none(), "refused");
    }
    ctx.expect_true(first::needed(), "and nothing was made");

    // The power fails at each of the two files.
    let done = refused(|| ctx.expect_true(first::create("eva", "secret", "Eva").is_none(), "no account"));
    ctx.expect_true(done && vfs::lstat("/Users/eva").is_ok(), "it stopped after the folder");
    ctx.expect_true(first::needed(), "it is asked for again");
    let _ = users::add_group("kunit-g", 1777);

    let Some(uid) = first::create("eva", "secret", "Eva Lindstr\u{f6}m") else {
        return ctx.expect_true(false, "the first account");
    };
    ctx.expect_true(uid >= 1000 && administrator(uid, users::lookup_gid_for_uid(uid)), "an administrator, not root");
    ctx.expect_true(users::authenticate("eva", "secret") == Some((uid, uid)), "with the password");
    let home = vfs::lstat("/Users/eva").is_ok_and(|s| (s.uid, s.gid, s.mode) == (uid, uid, 0xF00));
    ctx.expect_true(home, "with a folder of its own");
    ctx.expect_true(uid > 1000, "the number of the attempt stays unused");
    ctx.expect_true(!first::needed() && first::administrator_exists(), "done");
    let _ = users::add_user("adam", "secret", 1900, 1900, "", "/");
    ctx.expect_true(first::administrator() == Some(uid), "a question suggests this account and no ordinary one");
    ctx.expect_true(users::remove_user(1900), "removed");
    ctx.expect_true(first::create("adam", "secret", "Adam").is_none(), "only once");

    // Without the account its name must not keep the rights for somebody else.
    ctx.expect_true(users::remove_user(uid) && first::needed(), "removed");
    let _ = users::add_group("kunit-o", 1779);
    ctx.expect_true(users::add_user("kunit-o", "", 1779, 1779, "", "/"), "an account");
    first::old_group(1779, &["gone", "kunit-o", "gone-2"]);
    first::leave_orphans();
    ctx.expect_true(text(GROUP).contains("kunit-o:1779:kunit-o\n"), "only names of accounts stay in the groups");
    ctx.expect_true(users::remove_user(1779) && users::remove_group(1779), "cleaned up");
    let again = users::add_user("eva", "secret", 1801, 1801, "Eva", "/Users/eva");
    ctx.expect_true(again && !administrator(1801, 1801), "the next account with this name is no administrator");
    ctx.expect_true(users::remove_user(1801) && first::needed(), "removed");
    // A folder with files belongs to somebody, and so does one that is open.
    for (name, inside, mode) in [("berta", "/Users/berta/letter", 0xF00), ("carl", "", 0xFFF)] {
        let home = alloc::format!("/Users/{name}");
        let made = vfs::mkdir(&home).is_ok() && vfs::set_mode(&home, mode).is_ok() && (inside.is_empty() || vfs::mkdir(inside).is_ok());
        ctx.expect_true(made && first::create(name, "secret", name).is_none(), "never takes a folder over");
    }
    let next = first::create("adam", "secret", "Adam");
    ctx.expect_true(next.is_some_and(|n| n > uid), "another first account");
    ctx.expect_true(!text(GROUP).contains("eva") && text(GROUP).contains("adam"), "the old name is out of the group");
    if let Some(uid) = next {
        let _ = users::remove_user(uid);
    }
    if common {
        let _ = users::remove_group(1000);
    }
    let _ = users::remove_group(1777);
}
