//! Whom a link in a folder of a user leads out of it, also programs of macOS
//! and Linux, which resolve links by themselves.
use super::*;
use super::extent_test::on_test_root;
use crate::kunit::TestContext;
use crate::task::{abi::AbiPersonality, scheduler, users};

const OTHER: u16 = 41;
const WRITE: FileFlags = FileFlags { write: true, truncate: true, ..FileFlags::READ_ONLY };
const CREATE: FileFlags = FileFlags { create: true, ..WRITE };
const DOWNLOADS: &str = "/Users/a/Downloads";

fn put(path: &str, text: &[u8], flags: FileFlags) -> Result<(), FsError> {
    let fd = open_posix(path, flags, None)?;
    write_back(fd, text)?;
    close(fd)
}

fn has(path: &str, text: &[u8]) -> bool {
    read_file_to_vec(path).is_ok_and(|found| found == text)
}

fn below(name: &str) -> String {
    alloc::format!("{DOWNLOADS}/{name}")
}

fn link(name: &str, to: &str, owner: u16) -> Result<(), FsError> {
    create_symlink(&below(name), to)?;
    set_owner(&below(name), owner, owner)
}

fn run() -> Result<[bool; 9], FsError> {
    for folder in ["/System", "/Users", "/Users/a", "/Users/a/Library", DOWNLOADS] {
        mkdir(folder)?;
    }
    // As the start leaves it, or no account is stored there.
    mkdir_with_mode("/System/users", Some(0xF11))?;
    mkdir("/shared")?;
    for file in ["/shared/file", "/open", "/Users/a/Library/set", "/Users/a/Downloads/real"] {
        put(file, b"old", CREATE)?;
    }
    link("out", "/open", OTHER)?;
    link("tree", "/", OTHER)?;
    link("shared", "/shared", OTHER)?;
    link("up", "../Library/set", OTHER)?;
    link("near", "real", OTHER)?;
    link("chain", "near", OTHER)?;
    link("roots", "/open", 0)?;

    let tid = scheduler::current_tid();
    scheduler::set_thread_abi(tid, AbiPersonality::MacX86_64);
    let leads = |name: &str| crate::syscall::linux::resolved(&below(name));
    let refused = |name: &str| leads(name) == Err(13);
    let out = refused("out") && refused("tree/open") && refused("tree/new");
    let settings = refused("up");
    let inside = leads("near") == Ok(below("real")) && leads("chain") == Ok(below("real"));
    let system = leads("roots").as_deref() == Ok("/open");
    // Put there after the program has resolved the path
    let _ = put(&below("tree/open"), b"new", WRITE);
    let _ = put(&below("tree/new"), b"new", CREATE);
    let _ = put(&below("shared/file"), b"new", WRITE);
    let _ = put(&below("shared/new"), b"new", CREATE);
    let late = has("/shared/file", b"old") && matches!(lstat("/shared/new"), Err(FsError::NotFound)) && has("/open", b"old") && matches!(lstat("/new"), Err(FsError::NotFound));
    let kept = mkdir(&below("shared/folder")).is_err() && mkdir(&below("tree/folder")).is_err() && delete(&below("tree/open")).is_err()
        && rename(&below("tree/open"), &below("moved")).is_err() && has("/open", b"old");
    let uid = users::next_uid();
    let added = uid != 0 && users::add_user("links", "", uid, uid, "", "/Users/links");
    let name = "/Users/links/Downloads/a";
    let mac = crate::syscall::linux::in_program("", name) == name;
    let home = alloc::format!("/System/var/lxe/rootfs/home/lxe-{uid}/Downloads/a");
    let linux = added && crate::syscall::linux::in_program("/System/var/lxe/rootfs", name) == home
        && crate::syscall::linux::in_program("/System/var/axe/root", name) == name;
    if added { users::remove_user(uid); }
    scheduler::set_thread_identity(tid, OTHER, OTHER);
    let own = leads("out").as_deref() == Ok("/open") && leads("tree/open").as_deref() == Ok("/open");
    scheduler::set_thread_identity(tid, 0, 0);
    scheduler::set_thread_abi(tid, AbiPersonality::AnyOs);
    Ok([out, settings, inside, system, late, kept, own, mac, linux])
}

pub(crate) fn test(ctx: &mut TestContext) {
    let tid = scheduler::current_tid();
    let result = on_test_root(run);
    // Also after an error in the middle
    scheduler::set_thread_identity(tid, 0, 0);
    scheduler::set_thread_abi(tid, AbiPersonality::AnyOs);
    let names = [
        "a link of a user does not lead another one out of the folder",
        "not to the settings of the user either",
        "links within the folder work for everybody",
        "links of the system work for everybody",
        "nor does a link that appears after the check",
        "nothing is made, moved or removed through one",
        "users follow their own links",
        "programs of macOS keep the names in /Users",
        "only the main root of Linux programs has the home folders",
    ];
    match result {
        Some(Ok(checks)) => for (ok, name) in checks.into_iter().zip(names) { ctx.expect_true(ok, name); },
        Some(Err(e)) => {
            crate::serial_println!("    {e:?}");
            ctx.expect_true(false, "files for the test");
        }
        None => ctx.expect_true(false, "volume for the test"),
    }
}
