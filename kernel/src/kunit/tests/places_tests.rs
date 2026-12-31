//! Where the paths of Windows programs lead.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::syscall::windows::places::{leads, on_drive, same_native_path};
use alloc::format;
use libuserdirs::Account;

const DRIVE: &str = "/System/var/wxe/drive_c";

pub static SUITE: TestSuite = TestSuite {
    name: "windows::places",
    cases: &[
        TestCase { name: "folders of the user", run: folders },
        TestCase { name: "clipboard drive root", run: clipboard },
    ],
};

fn folders(ctx: &mut TestContext) {
    let anna = || Account::new(1000, "/Users/anna");
    let to = |path: &str| leads(format!("{DRIVE}{path}"), anna);
    for (path, place) in [
        ("/Users/anna/Downloads/a.exe", "/Users/anna/Downloads/a.exe"),
        ("/users/default/desktop", "/Users/anna/Desktop"),
        ("/anyOS/Users/anna/Projects/a", "/Users/anna/Projects/a"),
        ("/anyOS/System/var/wxe/drive_c/Users/anna/Music", "/Users/anna/Music"),
        ("/anyOS", "/"),
    ] {
        ctx.expect_true(to(path) == place, path);
    }
    for (path, place) in [
        ("/Users/Default/AppData/Local/a", "/Users/anna/AppData/Local/a"),
        ("/Users/bernd/Downloads/a", "/Users/bernd/Downloads/a"),
        ("/Users/Public/Documents/a", "/Users/Public/Documents/a"),
        ("/Windows/System32", "/Windows/System32"),
        ("", ""),
    ] {
        ctx.expect_true(to(path) == format!("{DRIVE}{place}"), place);
    }
    let service = leads(format!("{DRIVE}/Users/Default/Desktop"), || None);
    ctx.expect_true(on_drive(&service) == Some("/Users/Default/Desktop"), "a service keeps its own profile");
    ctx.expect_true(leads("/Users/anna/x".into(), anna) == "/Users/anna/x", "a path of anyOS");
}

fn clipboard(ctx: &mut TestContext) {
    let path = "/System/var/wxe/drive_c/files/grün.txt";
    ctx.expect_true(same_native_path("/system/VAR/wxe/DRIVE_C/files/grün.txt", path), "drive spelling");
    ctx.expect_true(same_native_path("/Users/a", "/Users/a"), "unchanged native path");
    for other in [
        "/system/var/wxe/drive_c/files/Grün.txt",
        "/system/var/wxe/drive_c/Files/grün.txt",
        "/system/var/wxe/drive_c2/files/grün.txt",
        "/files/grün.txt",
    ] {
        ctx.expect_true(!same_native_path(other, path), other);
    }
    ctx.expect_true(!same_native_path("/Users/a", "/users/a"), "outside drive C");
    ctx.expect_true(!same_native_path("/System/var/wxe/drive_c/Users/a/Desktop/x", "/Users/a/Desktop/x"), "redirected profile");
}
