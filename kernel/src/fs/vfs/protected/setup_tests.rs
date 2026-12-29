//! Scope of the setup account's exception for directories at the root of C.
use super::{setup_entry, SetupOperation::{CreateDirectory, Other, RemoveDirectory}};
use crate::task::users::windows_setup::UID;

fn cases(mut check: impl FnMut(bool, &str)) {
    const DIRECT: &str = "/System/var/wxe/drive_c/Tools";
    let remove = || RemoveDirectory { owner: UID, directory: true, link: false };
    check(UID == 900, "Windows setup account");

    check(super::setup_mode(Some(0xf00)) == 0xf00, "keep a private directory private");
    for requested in [None, Some(0xf11), Some(0xfff)] {
        check(super::setup_mode(requested) == 0xf11, "limit access for other accounts");
    }

    for path in [
        DIRECT,
        "/sYsTeM/vAr/WxE/DRIVE_C/Tools",
        "/System/var/wxe/drive_c/Windows Tools",
        "/System/var/wxe/drive_c/Program Files Backup",
    ] {
        check(setup_entry(path, UID, true, CreateDirectory), path);
        check(setup_entry(path, UID, true, remove()), path);
        check(!setup_entry(path, UID, true, Other), "no other operations on a direct entry");
    }
    for path in [
        "",
        "/",
        "/System/var/wxe/drive_c",
        "/System/var/wxe/drive_c/",
        "/System/var/wxe/drive_c/.",
        "/System/var/wxe/drive_c/..",
        "/System/var/wxe/drive_c/Tools/bin",
        "/System/var/wxe/drive_c/Tools/../Other",
        "/System/var/wxe/drive_c/../drive_c/Tools",
        "/System/var/wxe/drive_c/Windows/System32",
        "/System/var/wxe/drive_c/Windows",
        "/System/var/wxe/drive_c/wINDOWS",
        "/System/var/wxe/drive_c/Program Files",
        "/System/var/wxe/drive_c/program FILES",
        "/System/var/wxe/drive_c/Program Files (x86)",
        "/System/var/wxe/drive_c/PROGRAM FILES (X86)",
        "/System/var/wxe/drive_c/ProgramData",
        "/System/var/wxe/drive_c/programdata",
        "/System/var/wxe/drive_c/Users",
        "/System/var/wxe/drive_c/USERS",
        "/System/var/wxe/db/Tools",
        "/System/var/wxe/drive_cc/Tools",
        "/System/var/wxe/drive_d/Tools",
        "/tmp/System/var/wxe/drive_c/Tools",
    ] {
        check(!setup_entry(path, UID, true, CreateDirectory), path);
        check(!setup_entry(path, UID, true, remove()), path);
    }

    for (uid, manages) in [(UID, false), (0, true), (901, true), (1000, true), (1000, false)] {
        check(!setup_entry(DIRECT, uid, manages, CreateDirectory), "creation requires approved setup");
        check(!setup_entry(DIRECT, uid, manages, remove()), "removal requires approved setup");
    }
    for owner in [0, 901, 1000] {
        let op = RemoveDirectory { owner, directory: true, link: false };
        check(!setup_entry(DIRECT, UID, true, op), "directory belongs to another account");
    }
    for (directory, link) in [(false, false), (true, true), (false, true)] {
        let op = RemoveDirectory { owner: UID, directory, link };
        check(!setup_entry(DIRECT, UID, true, op), "setup cannot remove files or links");
    }
}

#[cfg(feature = "kunit")]
pub(crate) fn test(ctx: &mut crate::kunit::TestContext) {
    cases(|ok, name| ctx.expect_true(ok, name));
}

#[cfg(test)]
#[test]
fn setup_directories() {
    cases(|ok, name| assert!(ok, "{name}"));
}
