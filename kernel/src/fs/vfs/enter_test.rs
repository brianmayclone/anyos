//! Nothing below a folder can be reached by somebody who may not enter it.
use super::*;
use super::extent_test::{on_test_volume, MOUNT};
use crate::fs::permissions::posix;
use crate::kunit::TestContext;
use crate::task::scheduler;
use alloc::format;

const OWNER: u16 = 1041;
const CALLER: u16 = 1042;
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
        ("grouped", OWNER, 0xFF0, (OWNER, 0xF00)),
        ("grouped-other", CALLER, 0xFF0, (CALLER, 0xFF0)),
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
    let new = format!("{MOUNT}/new-account");
    crate::task::users::make_home(&new, OWNER, OWNER);
    for path in [&new, &format!("{new}/Documents")] {
        let st = lstat(path)?;
        right &= (st.uid, st.gid, st.mode) == (OWNER, OWNER, 0xF00);
    }
    Ok(right)
}

/// The folder that all accounts share: everybody adds something, nobody deletes
/// or renames what belongs to others.
fn shared(tid: u32) -> Result<bool, FsError> {
    let mut right = true;
    let sticky = posix::encode(0o1777, true);
    for (name, uid, mode, after) in [
        ("shared", 0, 0xFFF, sticky),
        ("older", 0, posix::encode(0o777, true), sticky),
        ("chosen", 0, 0xF11, 0xF11),
        ("theirs", OWNER, 0xFFF, 0xFFF),
    ] {
        let path = format!("{MOUNT}/{name}");
        mkdir(&path)?;
        set_owner(&path, uid, uid)?;
        set_mode(&path, mode)?;
        for _ in 0..2 {
            crate::task::users::keep_apart(&path)?;
            let st = lstat(&path)?;
            right &= (st.uid, st.mode) == (uid, after);
        }
    }
    let [first, second, moved] = ["first", "second", "moved"].map(|name| format!("{MOUNT}/shared/{name}"));
    scheduler::set_thread_identity(tid, OWNER, OWNER);
    let added = opens(&first, CREATE).is_ok();
    scheduler::set_thread_identity(tid, CALLER, CALLER);
    right &= added
        && opens(&second, CREATE).is_ok()
        && matches!(delete(&first), Err(FsError::PermissionDenied))
        && matches!(rename(&first, &moved), Err(FsError::PermissionDenied))
        && matches!(rename(&second, &first), Err(FsError::PermissionDenied))
        && rename(&second, &moved).is_ok()
        && delete(&moved).is_ok();
    scheduler::set_thread_identity(tid, 0, 0);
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

/// Volumes inside closed folders, and who may mount and unmount.
fn volumes(tid: u32) -> Result<[bool; 4], FsError> {
    let closed = folder("closed", 0xF00)?;
    let at = format!("{closed}/volume");
    let file = format!("{at}/public/sub/file");
    {
        // The test volume once more, at a second place.
        let mut vfs = vfs_lock();
        let state = vfs.as_mut().ok_or(FsError::IoError)?;
        let (driver, id) = {
            let driver = state.mounted_exfat.iter().find(|(path, _)| path == MOUNT).map(|(_, driver)| Arc::clone(driver));
            let mount = state.mount_points.iter().find(|mp| mp.path == MOUNT).ok_or(FsError::NotFound)?;
            (driver.ok_or(FsError::NotFound)?, mount.device_id)
        };
        state.mounted_exfat.push((at.clone(), driver));
        state.mount_points.push(MountPoint { path: at.clone(), fs_type: FsType::ExFat, device_id: id, owner: 0, way: Vec::new() });
    }
    let own = format!("{MOUNT}/own");
    mkdir(&own)?;
    set_owner(&own, CALLER, CALLER)?;
    mkdir(&format!("{own}/drive"))?;
    set_owner(&format!("{own}/drive"), CALLER, CALLER)?;
    create_symlink(&format!("{own}/link"), "../closed")?;
    let become_user = |uid| scheduler::set_thread_identity(tid, uid, uid);
    let refused = |result: Result<(), FsError>| matches!(result, Err(FsError::PermissionDenied));

    become_user(OWNER);
    mounts::claim(&at, false);
    let owner = stat(&file).is_ok() && mounts::may_unmount(&at).is_ok();
    become_user(CALLER);
    let hidden = refused(stat(&file).map(|_| ())) && refused(opens(&file, FileFlags::READ_ONLY));
    become_user(0);
    set_mode(&closed, 0xFFF)?;
    become_user(CALLER);
    let opened = stat(&file).is_ok();
    become_user(0);
    set_mode(&closed, 0xF00)?;
    let kept = matches!(rename(&closed, &format!("{MOUNT}/moved")), Err(FsError::Busy));
    become_user(CALLER);
    let hidden = hidden && opened && refused(stat(&file).map(|_| ()));
    let unmount = refused(mounts::may_unmount(&at)) && kept;
    let mut places = true;
    for (path, expected) in [
        (closed.clone(), Err(FsError::PermissionDenied)),
        (format!("{closed}/sub"), Err(FsError::PermissionDenied)),
        (format!("{own}/link/sub"), Err(FsError::PermissionDenied)),
        (format!("{MOUNT}/public"), Err(FsError::PermissionDenied)),
        (String::from(MOUNT), Err(FsError::AlreadyExists)),
        (format!("{own}/none/drive"), Err(FsError::NotFound)),
        (format!("{own}/drive"), Ok(())),
        (String::from("/Volumes/kunit-new"), Ok(())),
    ] {
        let result = mounts::may_mount(&path);
        if format!("{result:?}") != format!("{expected:?}") {
            crate::serial_println!("    mount at {path} gives {result:?}, not {expected:?}");
            places = false;
        }
    }
    // The disk of the system and its start partition stay with the administrator.
    let places = places
        && crate::drivers::storage::blockdev::list_devices().iter().filter(|d| d.disk_id == 0).all(|d| {
            let device = format!("{}", d.id);
            refused(mounts::may_use(&device, 0)) && refused(mounts::may_use(&device, 7))
        })
        && refused(mounts::may_use("", 4))
        && mounts::may_use("//server/share", 5).is_ok();
    become_user(0);

    let mut vfs = vfs_lock();
    let state = vfs.as_mut().ok_or(FsError::IoError)?;
    state.mount_points.retain(|mp| mp.path != at);
    state.mounted_exfat.retain(|(path, _)| *path != at);
    Ok([owner, hidden, unmount, places])
}

/// A folder that everybody shares. What native programs create there without
/// naming rights can only be changed by its owner. In a folder that others only
/// pass through it is for its owner alone.
fn shared_new(tid: u32) -> Result<bool, FsError> {
    let (sticky, plain) = (folder("shared-new", posix::encode(0o1777, true))?, folder("plain", 0xFFF)?);
    let passage = folder("passage-new", posix::encode(0o711, true))?;
    let mut right = true;
    for (path, mode) in [(&sticky, 0xF11), (&plain, 0xFFF), (&passage, 0xF00)] {
        scheduler::set_thread_identity(tid, OWNER, OWNER);
        let (new, dir) = (format!("{path}/new"), format!("{path}/dir"));
        close(open(&new, CREATE)?)?;
        mkdir(&dir)?;
        close(open(&format!("{dir}/inside"), CREATE)?)?;
        mkdir_with_mode(&format!("{path}/named"), Some(0xF33))?;
        right &= lstat(&new)?.mode == mode && lstat(&dir)?.mode == mode && lstat(&format!("{path}/named"))?.mode == 0xF33;
        scheduler::set_thread_identity(tid, CALLER, CALLER);
        let open_to_all = mode == 0xFFF;
        right &= mode == 0xF00 || opens(&format!("{dir}/inside"), WRITE).is_ok() == open_to_all;
        right &= opens(&new, FileFlags::READ_ONLY).is_ok() == (mode != 0xF00)
            && opens(&new, WRITE).is_ok() == open_to_all
            && opens(&format!("{dir}/new"), CREATE).is_ok() == open_to_all
            && rename(&new, &format!("{path}/taken")).is_ok() == open_to_all;
    }
    // The same for the packages that approved installations unpack
    use crate::task::users::windows_setup::{GID, UID};
    scheduler::set_thread_identity(tid, UID, GID);
    let (dir, inside) = (format!("{sticky}/program"), format!("{sticky}/program/inside"));
    mkdir(&dir)?;
    close(open(&inside, CREATE)?)?;
    right &= lstat(&dir)?.mode == 0xF11 && lstat(&inside)?.mode == 0xF11;
    scheduler::set_thread_identity(tid, 0, 0);
    Ok(right)
}

fn run() -> Result<[bool; 20], FsError> {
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
    let [g, h, i, j] = volumes(tid)?;
    Ok([a, b, c, d, e, f, through, open_to_all, linked, missing, kernel, own, homes()?, places(), g, h, i, j, shared_new(tid)?, shared(tid)?])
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
        "a volume in a closed folder for its owner",
        "a volume in a closed folder for others",
        "only the owner unmounts, the folder keeps its name",
        "where users may mount",
        "new files in a folder that everybody shares or passes through",
        "a folder that all accounts share",
    ];
    match on_test_volume(run) {
        Some(Ok(checks)) => for (ok, name) in checks.into_iter().zip(names) { ctx.expect_true(ok, name); },
        Some(Err(_)) => ctx.expect_true(false, "files for the test"),
        None => ctx.expect_true(false, "volume for the test"),
    }
}
