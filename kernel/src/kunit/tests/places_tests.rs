//! Where the paths of Windows programs lead.
use crate::kunit::{TestCase, TestContext, TestSuite};
use crate::syscall::windows::places::{is_profile, leads, of_a_driver, on_drive, same_native_path};
use alloc::format;
use libuserdirs::Account;

const DRIVE: &str = "/System/var/wxe/drive_c";

pub static SUITE: TestSuite = TestSuite {
    name: "windows::places",
    cases: &[
        TestCase { name: "folders of the user", run: folders },
        TestCase { name: "profile folder of the account", run: profile },
        TestCase { name: "clipboard drive root", run: clipboard },
        TestCase { name: "libraries of driver packages", run: drivers },
        TestCase { name: "what a locked graphics worker sees", run: worker },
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

fn profile(ctx: &mut TestContext) {
    let root = || Account::new(0, "");
    ctx.expect_true(is_profile(&format!("{DRIVE}/Users/root"), root), "of root");
    ctx.expect_true(is_profile(&format!("{DRIVE}/Users/Anna"), || Account::new(1000, "/Users/anna")), "of a user");
    for other in ["/Users/anna", "/Users/root/AppData", "/Users", "/Windows/root", ""] {
        ctx.expect_true(!is_profile(&format!("{DRIVE}{other}"), root), other);
    }
    ctx.expect_true(!is_profile("/Users/root", root), "the home folder");
    ctx.expect_true(!is_profile(&format!("{DRIVE}/Users/Default"), || None), "a service");
}

fn drivers(ctx: &mut TestContext) {
    let store = leads(format!("{DRIVE}/anyOS/System/Drivers/nt/10de-2b85/a.dll"), || None);
    ctx.expect_true(of_a_driver(&store), "its name for Windows programs");
    for other in ["/System/Drivers/nt", "/System/Drivers/nt.running", "/System/Drivers/dev/a.dll", "/System/bin/a.dll", "/System/Drivers/ntx/a.dll"] {
        ctx.expect_true(!of_a_driver(other), other);
    }
}

fn worker(ctx: &mut TestContext) {
    use crate::fs::vfs::confined::open_part_of_a_driver as open;
    const LIBRARY: &str = "/System/Drivers/nt/10de-2b85/nvcuda64.dll";
    ctx.expect_true(open(LIBRARY, 0, 0xF11), "a library of the driver");
    ctx.expect_true(!open(LIBRARY, 0, 0xF10), "not open to all");
    ctx.expect_true(!open(LIBRARY, 1000, 0xF11), "of a user");
    for other in [
        "/System/Drivers/nt/../../var/secret", "/System/Drivers/nt/a/./b.dll", "/System/Drivers/nt.running",
        "/System/Drivers/nt", "/System/bin/a.dll", "/Users/anna/a.dll",
    ] {
        ctx.expect_true(!open(other, 0, 0xF11), other);
    }
    // It reads them, and nothing else. Who is not the worker gets nothing from this at all.
    use crate::fs::{file::FileFlags, vfs::confined::{only_reads, own_driver}};
    const READ: FileFlags = FileFlags::READ_ONLY;
    ctx.expect_true(only_reads(&READ), "reading");
    for (flags, what) in [
        (FileFlags::READ_WRITE, "reading and writing"),
        (FileFlags { write: true, read: false, ..READ }, "writing"),
        (FileFlags { append: true, ..READ }, "writing at the end"),
        (FileFlags { truncate: true, ..READ }, "emptying"),
        (FileFlags { create: true, ..READ }, "creating"),
    ] {
        ctx.expect_true(!only_reads(&flags), what);
    }
    ctx.expect_true(!own_driver(LIBRARY), "another program");
    // Nor does it get a handle that may delete.
    use crate::syscall::windows::only_reads as handle;
    ctx.expect_true(handle(0x8000_0000, 3) && handle(0x12_0089, 3), "a handle for reading");
    for (access, creation, what) in [
        (0x8001_0000, 3, "DELETE"), (0x1000_0000, 3, "GENERIC_ALL"), (0xc000_0000, 3, "GENERIC_WRITE"),
        (0x8000_0100, 3, "FILE_WRITE_ATTRIBUTES"), (0x0200_0000, 3, "MAXIMUM_ALLOWED"), (0x8000_0000, 4, "OPEN_ALWAYS"),
    ] {
        ctx.expect_true(!handle(access, creation), what);
    }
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
