//! Files move to a free name only, and never through a link. What root adds to
//! the folders of the administrator is for the Linux programs as well.
use super::*;
use super::extent_test::on_test_root;
use crate::kunit::TestContext;
use crate::task::{abi::AbiPersonality, scheduler, users::linux_admin};

const OTHER: u16 = 41;
const CREATE: FileFlags = FileFlags { write: true, create: true, truncate: true, ..FileFlags::READ_ONLY };

fn put(path: &str, text: &[u8]) -> Result<(), FsError> {
    let fd = open_posix(path, CREATE, None)?;
    write_back(fd, text)?;
    close(fd)
}

fn has(path: &str, text: &[u8]) -> bool {
    read_file_to_vec(path).is_ok_and(|found| found == text)
}

fn taken(old: &str, new: &str) -> bool {
    matches!(rename_new(old, new), Err(FsError::AlreadyExists))
}

fn missing(path: &str) -> bool {
    matches!(lstat(path), Err(FsError::NotFound))
}

fn owner(path: &str) -> Option<u16> {
    lstat(path).ok().map(|st| st.uid)
}

fn run() -> Result<[bool; 9], FsError> {
    for folder in ["/from", "/from/sub", "/to", "/to/sub", "/closed", "/Users", "/Users/root", "/Users/root/Documents"] {
        mkdir(folder)?;
    }
    for file in ["/from/a", "/from/b", "/from/c", "/from/two", "/from/sub/x"] {
        put(file, file.as_bytes())?;
    }
    put("/to/b", b"there")?;
    create_symlink("/way", "/to")?;
    create_symlink("/from/link", "a")?;
    create_symlink("/to/nowhere", "none")?;

    let moves = rename_new("/from/a", "/to/a").is_ok() && has("/to/a", b"/from/a") && missing("/from/a");
    let keeps = taken("/from/b", "/to/b") && taken("/from/b", "/to/B") && taken("/from/b", "/to/nowhere")
        && taken("/from/b", "/to/sub") && taken("/from/sub", "/to/sub") && taken("/from/b", "/from/B")
        && has("/to/b", b"there") && has("/from/b", b"/from/b");
    let way = rename_new("/from/b", "/way/new").is_err() && rename_new("/way/b", "/from/new").is_err()
        && missing("/to/new") && has("/to/b", b"there");
    let itself = rename_new("/from/link", "/to/link").is_ok()
        && readlink("/to/link").is_ok_and(|to| to == "a") && missing("/from/link");
    let folders = rename_new("/from/sub", "/to/moved").is_ok() && has("/to/moved/x", b"/from/sub/x")
        && rename_new("/to", "/to/sub/in").is_err();
    links::create("/from/two", "/from/second")?;
    let names = taken("/from/two", "/from/second") && rename_new("/from/second", "/to/second").is_ok()
        && has("/to/second", b"/from/two") && has("/from/two", b"/from/two");

    set_owner("/closed", OTHER, OTHER)?;
    set_mode("/closed", 0xF00)?;
    let tid = scheduler::current_tid();
    scheduler::set_thread_identity(tid, 42, 42);
    let rights = matches!(rename_new("/from/c", "/closed/c"), Err(FsError::PermissionDenied));
    scheduler::set_thread_identity(tid, 0, 0);
    let rights = rights && has("/from/c", b"/from/c");

    let documents = "/Users/root/Documents";
    set_owner(documents, linux_admin::UID, linux_admin::GID)?;
    set_mode(documents, 0xF00)?;
    put("/Users/root/Documents/file", b"")?;
    mkdir("/Users/root/Documents/folder")?;
    put("/Users/root/beside", b"")?;
    let admin = owner("/Users/root/Documents/file") == Some(linux_admin::UID)
        && owner("/Users/root/Documents/folder") == Some(linux_admin::UID)
        && owner("/Users/root/beside") == Some(0);
    scheduler::set_thread_abi(tid, AbiPersonality::LinuxX86_64);
    let made = put("/Users/root/Documents/linux", b"");
    scheduler::set_thread_abi(tid, AbiPersonality::AnyOs);
    made?;
    set_mode(documents, 0xFFF)?;
    put("/Users/root/Documents/open", b"")?;
    let others = owner("/Users/root/Documents/linux") == Some(0) && owner("/Users/root/Documents/open") == Some(0);
    Ok([moves, keeps, way, itself, folders, names, rights, admin, others])
}

pub(crate) fn test(ctx: &mut TestContext) {
    let tid = scheduler::current_tid();
    let result = on_test_root(run);
    // Also after an error in the middle
    scheduler::set_thread_identity(tid, 0, 0);
    scheduler::set_thread_abi(tid, AbiPersonality::AnyOs);
    let names = [
        "a file moves to a free name",
        "nothing is replaced, also not in another case or a link to nowhere",
        "no link on the way is followed",
        "a link moves itself",
        "a folder moves with its files, not into itself",
        "one of two names of a file moves",
        "the rights of the folder count",
        "what root adds to a folder of the administrator belongs to its Linux user",
        "not in an open folder, and not from a Linux program of root",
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
