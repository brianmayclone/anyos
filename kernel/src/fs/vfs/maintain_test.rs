//! LXE changes the Linux environment while it may, whoever owns the files.
//! Nobody else gets that right, and no link carries it to another place.
use super::*;
use super::extent_test::{on_test_volume, MOUNT};
use crate::fs::permissions::posix;
use crate::kunit::TestContext;
use crate::task::scheduler;
use alloc::format;

const CALLER: u16 = 42;
/// See `protected::system_image`.
const LXE: u32 = 4;
const WRITE: FileFlags = FileFlags { write: true, ..FileFlags::READ_ONLY };
const CREATE: FileFlags = FileFlags { create: true, ..WRITE };

fn opens(path: &str, flags: FileFlags) -> Result<(), FsError> {
    open_posix(path, flags, None).and_then(close)
}

/// A folder of root with a file that only root may read.
fn folder(path: &str) -> Result<(), FsError> {
    mkdir(path)?;
    let file = format!("{path}/file");
    opens(&file, CREATE)?;
    set_mode(&file, posix::encode(0o600, false))?;
    set_mode(path, posix::encode(0o755, true))
}

fn refused(result: Result<(), FsError>) -> bool {
    matches!(result, Err(FsError::PermissionDenied))
}

/// None of the changes is possible in this folder.
fn closed(folder: &str) -> bool {
    refused(mkdir(&format!("{folder}/new")))
        && refused(opens(&format!("{folder}/new"), CREATE))
        && refused(create_symlink(&format!("{folder}/new"), "file"))
        && refused(opens(&format!("{folder}/file"), WRITE))
        && refused(opens(&format!("{folder}/file"), FileFlags::READ_ONLY))
        && refused(delete(&format!("{folder}/file")))
        && refused(rename(&format!("{folder}/file"), &format!("{folder}/new")))
}

fn changes(folder: &str) -> Result<bool, FsError> {
    let (dir, file, link) = (format!("{folder}/dir"), format!("{folder}/dir/new"), format!("{folder}/link"));
    mkdir(&dir)?;
    opens(&file, CREATE)?;
    create_symlink(&link, "dir")?;
    let mut right = true;
    for path in [&dir, &file, &link] {
        let st = lstat(path)?;
        right &= (st.uid, st.gid) == (0, 0);
    }
    set_mode(&dir, posix::encode(0o755, true))?;
    opens(&format!("{folder}/file"), WRITE)?;
    opens(&format!("{folder}/file"), FileFlags::READ_ONLY)?;
    rename(&file, &format!("{dir}/moved"))?;
    delete(&format!("{dir}/moved"))?;
    delete(&link)?;
    delete(&dir)?;
    Ok(right)
}

fn run() -> Result<[bool; 6], FsError> {
    let outside = format!("{MOUNT}/outside");
    folder(&outside)?;
    for path in ["System", "System/var", "System/var/lxe", "System/var/lxe/rootfs", "System/var/lxe/rootfs/var"] {
        mkdir(&format!("{MOUNT}/{path}"))?;
        set_mode(&format!("{MOUNT}/{path}"), posix::encode(0o755, true))?;
    }
    let rootfs = format!("{MOUNT}/System/var/lxe/rootfs");
    let (usr, lib, home, link) =
        (format!("{rootfs}/usr"), format!("{rootfs}/var/lib"), format!("{rootfs}/home"), format!("{rootfs}/usr/out"));
    for path in [&usr, &lib, &home] {
        folder(path)?;
    }
    create_symlink(&link, "../../../../../outside")?;

    let tid = scheduler::current_tid();
    // An administrator who is not root needs no question, so this stands for
    // an account with an answer. The mode of the folders refuses both.
    let become_program = |image, gid| {
        scheduler::set_thread_identity(tid, CALLER, gid);
        scheduler::set_system_image(tid, image);
    };
    become_program(LXE, 0);
    let inside = changes(&usr)? && changes(&lib)?;
    let data = closed(&home) && closed(&outside);
    let away = opens(&format!("{link}/file"), WRITE).is_err() && opens(&format!("{link}/new"), CREATE).is_err()
        && opens(&format!("{link}/file"), FileFlags::READ_ONLY).is_err()
        && create_symlink(&format!("{link}/new"), "file").is_err()
        && mkdir(&format!("{link}/new")).is_err() && delete(&format!("{link}/file")).is_err()
        && set_mode(&format!("{link}/file"), 0xFFF).is_err();
    become_program(0, 0);
    let program = closed(&usr) && closed(&lib);
    become_program(LXE, CALLER);
    let unasked = closed(&usr) && closed(&lib);
    scheduler::set_thread_identity(tid, 0, 0);
    scheduler::set_system_image(tid, 0);
    let kept = stat(&format!("{outside}/file"))?.mode == posix::encode(0o600, false)
        && matches!(stat(&format!("{outside}/new")), Err(FsError::NotFound));
    Ok([inside, data, away, program, unasked, kept])
}

/// Whom a new entry belongs to in a folder that LXE maintains, one that an
/// approved Windows installation closed, and an ordinary one.
fn new_owners() -> [bool; 4] {
    use crate::task::users::windows_setup::{GID, UID};
    let folder = |uid, mode, maintained| ResolvedEntry {
        dos_attrs: 0, inode: 0, file_type: FileType::Directory, size: 0, is_symlink: false,
        uid, gid: uid, mode, maintained, times: FileTimes::default(),
    };
    let (package, closed, open) = (folder(0, 0xF11, true), folder(UID, 0xF11, false), folder(UID, 0xFFF, false));
    let plain = folder(0, 0xF11, false);
    let tid = scheduler::current_tid();
    let root = [
        package.owner_of_new(true) == (0, 0),
        closed.owner_of_new(true) == (UID, GID) && closed.owner_of_new(false) == (0, 0),
        plain.owner_of_new(true) == (0, 0) && open.owner_of_new(true) == (0, 0),
    ];
    scheduler::set_thread_identity(tid, CALLER, CALLER);
    let own = (CALLER, CALLER);
    let user = [
        package.owner_of_new(true) == (0, 0),
        closed.owner_of_new(true) == own,
        plain.owner_of_new(true) == own && open.owner_of_new(true) == own,
    ];
    scheduler::set_thread_identity(tid, 0, 0);
    [root[0] && user[0], root[1], root[2] && user[2], user[1]]
}

pub(crate) fn test(ctx: &mut TestContext) {
    for (ok, name) in new_owners().into_iter().zip([
        "a new file in a package of Linux belongs to root",
        "a closed folder of Windows installations passes on its owner to root, on the system volume",
        "in an ordinary or open folder it belongs to whoever creates it",
        "nobody else gets the owner of a closed folder",
    ]) {
        ctx.expect_true(ok, name);
    }
    let names = [
        "LXE changes the folders of root, and what is new belongs to root",
        "not the data of accounts or other folders",
        "not through a link that leads out",
        "no other program of the same account",
        "not without permission",
        "nothing outside has changed",
    ];
    match on_test_volume(run) {
        Some(Ok(checks)) => for (ok, name) in checks.into_iter().zip(names) { ctx.expect_true(ok, name); },
        Some(Err(e)) => {
            crate::serial_println!("    {e:?}");
            ctx.expect_true(false, "files for the test");
        }
        None => ctx.expect_true(false, "volume for the test"),
    }
    let tid = scheduler::current_tid();
    scheduler::set_thread_identity(tid, 0, 0);
    scheduler::set_system_image(tid, 0);
}
