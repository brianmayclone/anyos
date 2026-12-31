//! The folders on drive C: that all users of Windows programs share, and the
//! change of older installations in them. They ran as root and closed some
//! files for everybody else. Approved installations and services have an
//! account of their own now and could not update these files.
use super::*;
use crate::task::users::windows_setup::{GID, UID};

pub(super) const DRIVE: &str = "/System/var/wxe/drive_c";
const SHARED: [&str; 4] = ["Windows", "Program Files", "Program Files (x86)", "ProgramData"];

/// How far the start of the system is with the libraries of Windows programs,
/// `adopt` and the automatic services: 0 not begun, 1 busy, 2 finished,
/// 3 not planned, as in the text console.
/// Programs wait for it.
static PREPARED: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
/// The thread that does it. Nobody waits any more once it has ended.
static PREPARING: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(0);
pub(crate) fn prepared() -> u32 {
    use core::sync::atomic::Ordering::Acquire;
    match PREPARED.load(Acquire) {
        1 if !crate::task::scheduler::thread_exists(PREPARING.load(Acquire)) => 2,
        3 => 2,
        state => state,
    }
}
/// Only the first one since the start counts.
pub(crate) fn begin_preparing(tid: u32) {
    use core::sync::atomic::Ordering::{AcqRel, Acquire};
    if PREPARING.compare_exchange(0, tid, AcqRel, Acquire).is_ok() {
        let _ = PREPARED.fetch_update(AcqRel, Acquire, |state| matches!(state, 0 | 3).then_some(1));
    }
}
/// Nothing prepares Windows programs, so they need not wait. If somebody does
/// it later nevertheless, programs wait from then on.
pub(crate) fn not_planned() {
    use core::sync::atomic::Ordering::{AcqRel, Acquire};
    let _ = PREPARED.compare_exchange(0, 3, AcqRel, Acquire);
}
pub(crate) fn finish_preparing() {
    PREPARED.store(2, core::sync::atomic::Ordering::Release);
}

/// Whether a name in this folder is part of an installation. The settings of
/// a user are not, also not those of root.
fn part(folder: &str, name: &str) -> bool {
    if folder == DRIVE {
        return SHARED.iter().any(|s| s.eq_ignore_ascii_case(name));
    }
    let registry = folder.strip_prefix(DRIVE).is_some_and(|f| f.eq_ignore_ascii_case("/Windows/WXERegistry"));
    !(registry && name.get(..8) == Some("80000001"))
}

/// Whether installations own this path.
fn shared(path: &str) -> bool {
    path .strip_prefix(DRIVE).and_then(|rest| rest.strip_prefix('/')).is_some_and(|rest| {
        let mut folder = String::from(DRIVE);
        rest.split('/').all(|name| {
            let ours = part(&folder, name);
            folder = alloc::format!("{folder}/{name}");
            ours
        })
    })
}

/// Give what `owner` has at this path another mode. If root closes something in
/// the folders of installations, it then belongs to their account, as if `adopt`
/// had found it. Everything is checked again under the lock of the volume,
/// because others can write to some of these folders.
pub(crate) fn protect(path: &str, owner: u16, mode: u16) -> Result<(), FsError> {
    let root = owner == 0 && crate::task::scheduler::current_thread_is_root();
    let to = (root && mode & 0xF != 0xF && shared(path) && crate::task::users::windows_setup::available()).then_some((UID, GID));
    change_mode(path, mode, |path| match prepare_detached_stat(path, false) {
        Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path: inner, .. }) => {
            // Another name of the file can be anywhere, so it keeps its owner.
            let to = to.filter(|_| !links::object(path));
            driver.lock_inner().protect(inner, owner, mode, to)
        }
        _ => Err(FsError::NotSupported),
    })
}

/// Give the closed files of root there to approved installations. Returns the
/// number of changed files, of files with several names, and of folders that
/// could not be read.
pub(crate) fn adopt() -> Result<[u32; 3], FsError> {
    let mut counts = [0; 3];
    let mut folders = alloc::vec![String::from(DRIVE)];
    while let Some(folder) = folders.pop() {
        match adopt_folder(&folder) {
            Ok(Some(found)) => {
                counts[0] += found.changed;
                counts[1] += found.linked;
                folders.extend(found.folders.iter().map(|name| alloc::format!("{folder}/{name}")));
            }
            Ok(None) => {}
            // Somebody removed or replaced it since.
            Err(FsError::NotFound | FsError::NotADirectory) if folder != DRIVE => {}
            Err(e) if folder == DRIVE => return Err(e),
            Err(_) => counts[2] += 1,
        }
    }
    if counts[0] != 0 {
        mounts::rights_changed(DRIVE);
    }
    Ok(counts)
}

/// `None` for a folder on another volume, such as the volatile registry.
fn adopt_folder(folder: &str) -> Result<Option<crate::fs::exfat::adopt::Adopted>, FsError> {
    if !matches!(tmpfs::route(folder), tmpfs::Route::Native) {
        return Ok(None);
    }
    protected::change(folder)?;
    match prepare_detached_stat(folder, false) {
        Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path, .. }) if path == folder => {
            driver.lock_inner().adopt(folder, (UID, GID), |name| part(folder, name)).map(Some)
        }
        _ if folder == DRIVE => Err(FsError::NotSupported),
        _ => Ok(None),
    }
}

/// Close the programs that older versions left open to everybody. What the
/// system installed belongs to approved installations then. What an account
/// installed for itself stays its own. A program with files of several stays
/// open, as they could not go on writing there, and so does Steam, which updates
/// itself. Doing it again changes only what is left. Returns the number of
/// changed entries, of files with several names, and of programs that stay open.
pub(crate) fn close_programs() -> Result<[u32; 3], FsError> {
    let mut counts = [0; 3];
    let result = close_each(&mut counts);
    if counts[0] != 0 {
        mounts::rights_changed(DRIVE);
    }
    result.map(|_| counts)
}

fn close_each(counts: &mut [u32; 3]) -> Result<(), FsError> {
    for parent in ["Program Files", "Program Files (x86)"].map(|name| alloc::format!("{DRIVE}/{name}")) {
        let programs = match change_programs(&parent, &|_| true, &|_, _| None) {
            Ok(found) => found.folders,
            Err(FsError::NotFound | FsError::NotADirectory) => continue,
            Err(e) => return Err(e),
        };
        for name in programs.iter().filter(|name| !name.eq_ignore_ascii_case("Common Files")) {
            let owner = if name.eq_ignore_ascii_case("Steam") { None } else { only_owner(&parent, name) };
            let Some(owner) = owner else {
                counts[2] += 1;
                continue;
            };
            each_folder(&parent, name, &|uid, mode| closed(owner, uid, mode), |found| {
                counts[0] += found.changed;
                counts[1] += found.linked;
            })?;
        }
    }
    Ok(())
}

/// Rights that somebody has chosen stay.
pub(crate) fn closed(owner: u16, uid: u16, mode: u16) -> Option<crate::fs::exfat::adopt::Rights> {
    (owner_of(uid) == owner && mode == 0xFFF).then_some(((owner == UID).then_some((UID, GID)), 0xF11))
}

/// Older installations ran as root.
fn owner_of(uid: u16) -> u16 {
    if uid == 0 { UID } else { uid }
}

/// Whom all of this program belongs to. `None` if that is not one alone, or
/// not certain.
fn only_owner(parent: &str, name: &str) -> Option<u16> {
    let (owner, several) = (core::cell::Cell::new(None), core::cell::Cell::new(false));
    let look = |uid, _| {
        let uid = owner_of(uid);
        several.set(several.get() || owner.get().is_some_and(|known| known != uid));
        owner.set(Some(uid));
        None
    };
    each_folder(parent, name, &look, |_| ()).ok()?;
    owner.get().filter(|_| !several.get())
}

/// The folder of the program comes first, and each other one before its content.
/// Nobody can put something else in its place or add to it while that follows.
fn each_folder(
    parent: &str, name: &str, change: crate::fs::exfat::adopt::Change, mut seen: impl FnMut(&crate::fs::exfat::adopt::Adopted),
) -> Result<(), FsError> {
    seen(&change_programs(parent, &|other| other == name, change)?);
    let mut waiting = alloc::vec![alloc::format!("{parent}/{name}")];
    while let Some(folder) = waiting.pop() {
        match change_programs(&folder, &|_| true, change) {
            Ok(found) => {
                seen(&found);
                waiting.extend(found.folders.iter().map(|name| alloc::format!("{folder}/{name}")));
            }
            // Somebody removed it since.
            Err(FsError::NotFound | FsError::NotADirectory) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

fn change_programs(folder: &str, wanted: &dyn Fn(&str) -> bool, change: crate::fs::exfat::adopt::Change) -> Result<crate::fs::exfat::adopt::Adopted, FsError> {
    protected::change(folder)?;
    match prepare_detached_stat(folder, false) {
        Some(DetachedStat { backend: DetachedStatBackend::ExFat(driver), path, .. }) if path == folder => {
            driver.lock_inner().change_folder(folder, wanted, change)
        }
        _ => Err(FsError::NotSupported),
    }
}

pub(crate) enum SetupFolder {
    Create(Option<u16>),
    Remove,
}

/// Only the two directory syscalls can ask for this exception to the rights of C:.
/// Stay on the system volume and check the actual entry under the mutation lock.
pub(crate) fn setup_folder(path: &str, operation: SetupFolder) -> Result<(), FsError> {
    let denied = FsError::PermissionDenied;
    if !protected::setup_adds(path) || !matches!(tmpfs::route(path), tmpfs::Route::Native) {
        return Err(denied);
    }
    confinement::change(path)?;
    if matches!(operation, SetupFolder::Remove) {
        protected::replace(path)?;
        foreign::delete(path)?;
    } else {
        foreign::create(path)?;
    }
    let _change = file_bind::changing(path, None)?;
    let Some(DetachedMkdir { backend: DetachedMkdirBackend::ExFat(driver), name, system: true, .. })
        = prepare_detached_mkdir(path)? else { return Err(denied) };
    let mut fs = driver.lock_inner();
    let dir = fs.folder(DRIVE)?;
    if dir.file_type != FileType::Directory || dir.is_symlink {
        return Err(denied);
    }
    let cluster = crate::fs::exfat::decode_inode(dir.inode).0;
    if let SetupFolder::Create(requested) = operation {
        match fs.lookup_in_dir(cluster, &name) {
            Err(FsError::NotFound) => (),
            Ok(_) | Err(FsError::HardLink(_)) => return Err(FsError::AlreadyExists),
            Err(error) => return Err(error),
        }
        let mode = protected::setup_mode(requested);
        fs.create_dir_with_mode(cluster, &name, Some(mode), (UID, GID)).map(|_| ())
    } else {
        // lookup_in_dir does not follow the leaf. delete_file checks emptiness
        // before removing anything, still holding this same volume lock.
        let (_, kind, _, link, owner, ..) = fs.lookup_in_dir(cluster, &name)?;
        if !protected::setup_removes(path, owner, kind == FileType::Directory, link) {
            return Err(denied);
        }
        fs.delete_file(cluster, &name)
    }
}
