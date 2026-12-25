//! Nothing below a folder can be reached by somebody who may not enter it.
use super::*;
use super::extent_test::{on_test_volume, MOUNT};
use crate::fs::permissions::posix;
use crate::kunit::TestContext;
use crate::task::scheduler;
use alloc::format;

const OWNER: u16 = 41;
const CALLER: u16 = 42;
const WRITE: FileFlags = FileFlags { write: true, ..FileFlags::READ_ONLY };
const CREATE: FileFlags = FileFlags { create: true, ..WRITE };

fn folder(name: &str, mode: u16) -> Result<String, FsError> {
    let path = format!("{MOUNT}/{name}");
    mkdir(&path)?;
    mkdir(&format!("{path}/sub"))?;
    // Everybody may use what is in it, as with files of native programs.
    for file in ["file", "sub/file"] {
        let fd = open(&format!("{path}/{file}"), CREATE)?;
        write_back(fd, b"text")?;
        close(fd)?;
        set_mode(&format!("{path}/{file}"), 0xFFF)?;
    }
    set_mode(&format!("{path}/sub"), 0xFFF)?;
    set_owner(&path, OWNER, OWNER)?;
    set_mode(&path, mode)?;
    Ok(path)
}

fn opens(path: &str, flags: FileFlags) -> Result<(), FsError> {
    open_posix(path, flags, None).and_then(close)
}

/// Every way to a file in the folder. True if all of them are refused.
fn closed(path: &str, outside: &str) -> bool {
    let mut all = true;
    let mut denied = |what: &str, result: Result<(), FsError>| {
        if !matches!(result, Err(FsError::PermissionDenied)) {
            crate::serial_println!("    {path}: {what} gives {result:?}");
            all = false;
        }
    };
    for name in ["file", "sub/file"] {
        let file = format!("{path}/{name}");
        denied("open", opens(&file, FileFlags::READ_ONLY));
        denied("open for writing", opens(&file, WRITE));
        denied("stat", stat(&file).map(|_| ()));
        denied("lstat", lstat(&file).map(|_| ()));
        denied("rights", get_permissions(&file).map(|_| ()));
        denied("truncate", truncate(&file));
        denied("delete", delete(&file));
        denied("rename", rename(&file, outside));
        denied("readlink", readlink(&file).map(|_| ()));
        denied("chmod", set_mode(&file, 0xFFF));
    }
    denied("new file", opens(&format!("{path}/new"), CREATE));
    denied("new file below", opens(&format!("{path}/sub/new"), CREATE));
    denied("mkdir", mkdir(&format!("{path}/sub/dir")));
    denied("link", create_symlink(&format!("{path}/sub/link"), "file"));
    denied("list", read_dir(&format!("{path}/sub")).map(|_| ()));
    denied("chdir", enter_folder(&format!("{path}/sub")));
    all
}

/// Folders of accounts, also one where only the first of two steps was done.
fn homes() -> Result<bool, FsError> {
    let mut right = true;
    for (name, uid, mode, after) in [
        ("open", 0, 0xFFF, (OWNER, 0xF00)),
        ("half", 0, 0xF00, (OWNER, 0xF00)),
        ("owned", CALLER, 0xFFF, (CALLER, 0xFFF)),
        ("custom", 0, 0xF11, (0, 0xF11)),
    ] {
        let path = format!("{MOUNT}/{name}");
        mkdir(&path)?;
        set_owner(&path, uid, uid)?;
        set_mode(&path, mode)?;
        for _ in 0..2 {
            crate::task::users::claim_home(&path, OWNER, OWNER)?;
            let st = lstat(&path)?;
            right &= (st.uid, st.mode) == after;
        }
    }
    Ok(right)
}

/// A thread that ends without cleaning up gives its places back, and what it
/// still does afterwards leaves those of others alone.
fn places() -> bool {
    let free = enter::places();
    let late = enter::Internal::begin();
    let lost = enter::Internal::begin();
    core::mem::forget(lost);
    let used = enter::places() + 2 == free;
    let tid = scheduler::current_tid();
    enter::thread_gone(tid);
    enter::thread_gone(tid);
    let back = enter::places() == free;
    drop(late);
    used && back && enter::places() == free
}

fn run() -> Result<[bool; 14], FsError> {
    let private = folder("private", 0xF00)?;
    let linux = folder("linux", posix::encode(0o700, true))?;
    let passage = folder("passage", posix::encode(0o711, true))?;
    let listed = folder("listed", posix::encode(0o744, true))?;
    let public = folder("public", 0xF11)?;
    let link = format!("{MOUNT}/link");
    create_symlink(&link, "private/sub")?;
    let outside = format!("{MOUNT}/outside");
    // The content of a file with two names lies in a folder of the system.
    let (second, hidden) = (format!("{public}/second"), format!("{private}/second"));
    links::create(&format!("{public}/sub/file"), &second)?;
    links::create(&format!("{private}/sub/file"), &hidden)?;

    let tid = scheduler::current_tid();
    scheduler::set_thread_identity(tid, CALLER, CALLER);
    let refused = [
        closed(&private, &outside),
        closed(&linux, &outside),
        closed(&listed, &outside) && read_dir(&listed).is_ok(),
        matches!(opens(&format!("{link}/file"), FileFlags::READ_ONLY), Err(FsError::PermissionDenied))
            && matches!(stat(&format!("{link}/file")), Err(FsError::PermissionDenied)),
        matches!(read_dir(&private), Err(FsError::PermissionDenied))
            && matches!(enter_folder(&private), Err(FsError::PermissionDenied)),
        matches!(opens(&format!("{public}/new"), CREATE), Err(FsError::PermissionDenied))
            && matches!(delete(&format!("{public}/file")), Err(FsError::PermissionDenied)),
    ];
    let through = opens(&format!("{passage}/sub/file"), WRITE).is_ok()
        && enter_folder(&passage).is_ok()
        && matches!(read_dir(&passage), Err(FsError::PermissionDenied));
    let open_to_all = opens(&format!("{public}/sub/file"), WRITE).is_ok() && read_dir(&public).is_ok();
    let linked = opens(&second, FileFlags::READ_ONLY).is_ok()
        && opens(&second, WRITE).is_ok()
        && matches!(opens(&hidden, FileFlags::READ_ONLY), Err(FsError::PermissionDenied))
        && matches!(stat(&hidden), Err(FsError::PermissionDenied));
    let missing = matches!(get_permissions(&format!("{public}/none")), Err(FsError::NotFound));
    let kernel = {
        let _internal = enter::Internal::begin();
        read_file_to_vec(&format!("{private}/file")).is_ok_and(|data| data == b"text")
    } && read_file_to_vec(&format!("{private}/file")).is_err();
    scheduler::set_thread_identity(tid, OWNER, OWNER);
    let own = opens(&format!("{private}/new"), CREATE).is_ok()
        && opens(&format!("{linux}/sub/file"), WRITE).is_ok()
        && delete(&format!("{private}/new")).is_ok()
        && read_dir(&private).is_ok_and(|names| names.iter().any(|entry| entry.name == "sub"));
    scheduler::set_thread_identity(tid, 0, 0);
    let [a, b, c, d, e, f] = refused;
    Ok([a, b, c, d, e, f, through, open_to_all, linked, missing, kernel, own, homes()?, places()])
}

pub(crate) fn test(ctx: &mut TestContext) {
    let names = [
        "a folder of its owner only",
        "a folder with Linux mode 700",
        "a folder that can be listed but not entered",
        "a link that leads into a closed folder",
        "a closed folder itself",
        "no new or deleted names without the right to",
        "a folder that can be entered but not listed",
        "a folder that is open to all",
        "files with several names",
        "rights of a file that does not exist",
        "the kernel for its own work, and only then",
        "the owner",
        "folders of accounts get their owner",
        "places of threads that ended",
    ];
    match on_test_volume(run) {
        Some(Ok(checks)) => for (ok, name) in checks.into_iter().zip(names) { ctx.expect_true(ok, name); },
        Some(Err(_)) => ctx.expect_true(false, "files for the test"),
        None => ctx.expect_true(false, "volume for the test"),
    }
}
