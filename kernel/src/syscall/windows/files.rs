//! Win32 text and synchronous file helpers. Preserve explicit lengths and
//! validate the complete destination before copying. Query calls with zero
//! capacity return the required element count without writing any output.
use super::*;
use crate::syscall::handlers::helpers;

// anyOS stores one RMDC nibble per class, including for encoded POSIX
// modes. The owner modify bit is 0x200, not Unix octal 0200.
pub(super) fn read_only(mode: u16) -> bool {
    mode & (crate::fs::permissions::PERM_MODIFY * 0x111) == 0
}

const MAX_CONVERSION: usize = 1 << 20;

// Search handles are independent of file descriptors. Never truncate the
// Win64 tag to zero through the i386 gate.
fn find_handle_base() -> u64 {
    if crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386
    {
        0x5700_0000
    } else {
        0x1_0000_0000
    }
}

pub(super) const CRT_OPEN_HANDLE: u32 = 0x0241;
pub(super) const CRT_CLOSE: u32 = 0x0242;
pub(super) const CRT_FSTAT64: u32 = 0x0243;

pub(super) fn regular_file(fd: u32) -> Option<u32> {
    match crate::task::scheduler::current_fd_get(fd)?.kind {
        crate::fs::fd_table::FdKind::File { global_id } => Some(global_id),
        _ => None,
    }
}

/// _open_osfhandle transfers ownership to a CRT descriptor. WXE can use
/// the same slot for both interfaces since an OS handle is already an fd.
pub(super) fn crt_descriptor(op: u32, arg: u64, out: u64) -> Option<u64> {
    let fd = if op == CRT_OPEN_HANDLE {
        map_fd_handle(arg)?
    } else {
        arg as u32
    };
    let id = regular_file(fd)?;
    match op {
        CRT_OPEN_HANDLE => Some(fd as u64),
        CRT_CLOSE => Some(sharing::close(fd) as u64),
        CRT_FSTAT64 => {
            let (kind, size, _, modified) = crate::fs::vfs::fstat(id).ok()?;
            if kind != crate::fs::file::FileType::Regular {
                return None;
            }
            let flags = crate::fs::vfs::get_fd_flags(id).ok()?;
            let mut stat = [0u8; 56]; // x64 struct _stat64
            let mode = 0x8000u16 | (flags.read as u16) << 8 | (flags.write as u16) << 7;
            stat[6..8].copy_from_slice(&mode.to_le_bytes());
            stat[8..10].copy_from_slice(&1u16.to_le_bytes());
            stat[24..32].copy_from_slice(&size.to_le_bytes());
            stat[40..48].copy_from_slice(&(modified as u64).to_le_bytes());
            helpers::copy_to_user_bytes(out, &stat, stat.len()).then_some(0)
        }
        _ => None,
    }
}

fn file_position(handle: u64) -> Option<(u32, u64, u64)> {
    let fd = map_fd_handle(handle)?;
    let global_id = regular_file(fd)?;
    let (_, size, pos, _) = crate::fs::vfs::fstat(global_id).ok()?;
    Some((fd, size, pos))
}

pub(super) fn file_size(handle: u64, high: u64, extended: bool) -> Option<u64> {
    let (_, size, _) = file_position(handle)?;
    if extended {
        return Some(write_user_u64(high, size) as u64);
    }
    if high != 0 && !write_user_u32(high, (size >> 32) as u32) {
        return None;
    }
    Some(size as u32 as u64)
}

pub(super) fn seek(
    handle: u64,
    distance: u64,
    output: u64,
    method: u64,
    extended: bool,
) -> Option<u64> {
    let fd = map_fd_handle(handle)?;
    let crate::fs::fd_table::FdKind::File { global_id } =
        crate::task::scheduler::current_fd_get(fd)?.kind
    else {
        return None;
    };
    let whence = match method {
        FILE_BEGIN => 0,
        FILE_CURRENT => 1,
        FILE_END => 2,
        _ => return None,
    };
    let distance = if extended {
        distance as i64
    } else if output == 0 {
        distance as i32 as i64
    } else {
        (i64::from(read_user_u32(output)?) << 32) | i64::from(distance as u32)
    };
    let state = sharing::io(fd);
    let _guard = state.as_ref().map(|s| s.position.lock());
    let pos = match crate::fs::vfs::lseek(global_id, distance, whence) {
        Ok(pos) => pos,
        // A validated whence and a negative displacement below the
        // beginning of the file leave the native cursor untouched.
        Err(crate::fs::vfs::FsError::InvalidPath) if distance < 0 => {
            write_user_u32(last_error_address(), 131); // ERROR_NEGATIVE_SEEK
            return Some(if extended { 0 } else { u32::MAX as u64 });
        }
        Err(_) => return None,
    };
    if extended {
        return Some((output == 0 || write_user_u64(output, pos)) as u64);
    }
    if output != 0 && !write_user_u32(output, (pos >> 32) as u32) {
        return None;
    }
    Some(pos as u32 as u64)
}

/// Resizes to the file position, or to `size` without moving the position.
pub(super) fn set_end(handle: u64, size: Option<u64>) -> Result<u64, u32> {
    use crate::fs::vfs;
    let fd = map_fd_handle(handle).ok_or(6u32)?;
    let io = sharing::io(fd).ok_or(6u32)?;
    if !io.can_write || sharing::withheld(fd, FILE_WRITE_DATA as u32) {
        return Err(5);
    }
    // DuplicateHandle aliases share the cursor. Keep it stable from the
    // position lookup through the native resize and reject a reused fd.
    let _guard = io.position.lock();
    if !sharing::io(fd).is_some_and(|s| alloc::sync::Arc::ptr_eq(&s, &io)) {
        return Err(6);
    }
    let id = regular_file(fd).ok_or(6u32)?;
    if vfs::get_fd_flags(id).map_err(file_error)?.append {
        return Err(5);
    }
    let (_, old, pos, _) = vfs::fstat(id).map_err(file_error)?;
    let new = size.unwrap_or(pos.into());
    if sharing::ranges::resize_denied(&io, old.into(), new) {
        return Err(33); // ERROR_LOCK_VIOLATION
    }
    if new < old.into() && vfs::get_fd_path(id).is_ok_and(|path| vfs::mapped::viewed(&path)) {
        return Err(1224); // ERROR_USER_MAPPED_FILE
    }
    vfs::ftruncate_to(id, new).map_err(file_error)?;
    Ok(1)
}

// The DOS namespace currently mounts only C:. Never manufacture a DOS
// name for an unrelated native descriptor or expose its host-side path.
pub(super) fn final_path(handle: u64, out: u64, capacity: u32, flags: u32) -> Result<u64, u32> {
    let slot = map_fd_handle(handle).and_then(regular_file).ok_or(6u32)?;
    let prefix = match flags & !8 { // FILE_NAME_OPENED
        0 => r"\\?\",
        4 => "", // VOLUME_NAME_NONE
        1 | 2 => return Err(50), // No volume GUID or NT device namespace.
        _ => return Err(87),
    };
    let path = crate::fs::vfs::get_fd_path(slot).map_err(file_error)?;
    let dos = super::crt::native_to_dos_path(&path);
    let name = alloc::format!("{prefix}{}", if prefix.is_empty() { &dos[2..] } else { &dos });
    let units = name.encode_utf16().count();
    if capacity as usize <= units {
        return Ok(units as u64 + 1);
    }
    if crt::write_user_wide(out, &name, units + 1) != units {
        return Err(998);
    }
    Ok(units as u64)
}

/// Whether a standard stream without a terminal of its own leads elsewhere: the
/// program has a terminal for the others, or it was started between plain pipes.
pub(super) fn redirected(slot: u32) -> bool {
    use crate::task::scheduler;
    let pipe = || if slot == 0 { scheduler::current_thread_stdin_pipe() } else { scheduler::current_thread_stdout_pipe() };
    scheduler::current_thread_pty_id() != 0 || pipe() != 0
}

pub(super) fn is_folder(handle: u64) -> bool {
    use crate::fs::{fd_table::FdKind, file::FileType, vfs};
    let entry = map_fd_handle(handle).and_then(crate::task::scheduler::current_fd_get);
    matches!(entry.map(|e| e.kind), Some(FdKind::File { global_id })
        if matches!(vfs::fstat(global_id), Ok((FileType::Directory, ..))))
}

pub(super) fn file_type(handle: u64) -> Option<u64> {
    use crate::fs::fd_table::FdKind;
    let slot = map_fd_handle(handle)?;
    Some(match crate::task::scheduler::current_fd_get(slot)?.kind {
        FdKind::File { global_id } => match crate::fs::vfs::fstat(global_id) {
            Ok((crate::fs::file::FileType::Device, ..)) => 2, // the null device
            _ => 1,
        },
        FdKind::Tty if redirected(slot) => 3,
        FdKind::PtySlave { pty_id } if !crate::ipc::pty::is_terminal(pty_id) => 3,
        FdKind::Tty | FdKind::PtySlave { .. } => 2,
        FdKind::PipeRead { .. } | FdKind::PipeWrite { .. } => 3,
        _ => 0,
    })
}

// Distinguish an absent leaf from a missing parent directory. In
// particular, filesystem::exists checks GetLastError after a failed
// attribute query before opening its directory iterator.
fn directory_error(error: crate::fs::vfs::FsError) -> u32 {
    use crate::fs::vfs::FsError;
    match error {
        FsError::NotFound | FsError::NotADirectory => 3,
        _ => file_error(error),
    }
}

/// A name was not found. Is the folder that should hold it missing as well?
pub(super) fn folder_missing(path: &str) -> bool {
    let dir = path.rsplit_once('/').map_or("", |(dir, _)| dir);
    !dir.is_empty() && !matches!(crate::fs::vfs::stat(dir), Ok(st) if st.file_type == crate::fs::file::FileType::Directory)
}

fn query_path(ptr: u64, wide: bool) -> Result<String, u32> {
    let name = read_wxe_string(ptr, wide).ok_or(87u32)?;
    if forbidden_name(&name) {
        return Err(123);
    }
    named_path(&name)
}

/// Whether a path holds characters that Windows allows in no file name. Such
/// a name must not get onto the disk, other programs fail when they meet it.
pub(super) fn forbidden_name(path: &str) -> bool {
    let name = [r"\\?\", r"\??\", r"\\.\"].iter().find_map(|p| path.strip_prefix(p)).unwrap_or(path);
    // Paths of anyOS itself follow its own rules.
    !name.starts_with('/') && name.chars().any(|c| c < ' ' || matches!(c, '"' | '<' | '>' | '|' | '?' | '*'))
}

fn named_path(name: &str) -> Result<String, u32> {
    if name.is_empty() {
        return Err(123);
    }
    if name.starts_with(r"\\") && !name.starts_with(r"\\?\") && !name.starts_with(r"\\.\") {
        return Err(3);
    }
    dos_path_to_native(name).ok_or(3)
}

pub(super) fn query_stat(path: &str) -> Result<crate::fs::vfs::StatResult, u32> {
    use crate::fs::vfs::{self, FsError};
    if matches!(vfs::confined::query(path), Err(FsError::PermissionDenied)) { return Err(5); }
    match vfs::lstat(path) {
        Ok(st) => Ok(st),
        Err(FsError::NotFound) => {
            let (parent, _) = path.rsplit_once('/').ok_or(3u32)?;
            let dir = if parent.is_empty() { "/" } else { parent };
            match vfs::stat(dir) {
                Ok(st) if st.file_type == crate::fs::file::FileType::Directory => Err(2),
                Ok(_) => Err(3),
                Err(err) => Err(directory_error(err)),
            }
        }
        Err(err) => Err(directory_error(err)),
    }
}

/// Read-only ownership query. Reject links and places that programs cannot edit.
pub(super) fn named_principal(ptr: u64, out: u64, mode: u64) -> Result<(), u32> {
    use crate::fs::permissions::{check_permission, PERM_READ};
    let path = query_path(ptr, true)?;
    if !places::editable(&path) {
        return Err(5);
    }
    let st = query_stat(&path)?;
    if st.is_symlink || !check_permission(st.uid, st.gid, st.mode, PERM_READ) {
        return Err(5);
    }
    let identity = u32::from(st.uid) | (u32::from(st.gid) << 16);
    let bits = u32::from(st.mode & crate::fs::permissions::DEFAULT_MODE);
    (write_user_u32(out, identity) && write_user_u32(mode, bits)).then_some(()).ok_or(87)
}

pub(super) fn file_attributes(ptr: u64, wide: bool) -> Result<u64, u32> {
    if let Some(found) = read_wxe_string(ptr, wide).and_then(|p| pipe_files::attributes(&p)) {
        return found.map(|d| u32::from_le_bytes([d[0], d[1], d[2], d[3]]) as u64);
    }
    let stat = query_stat(&query_path(ptr, wide)?)?;
    Ok(attribute_flags(&stat) as u64)
}

pub(super) fn attributes_ex(ptr: u64, level: u32, out: u64) -> Result<u64, u32> {
    if level != 0 || out == 0 {
        return Err(87);
    }
    let data = match read_wxe_string(ptr, true).and_then(|p| pipe_files::attributes(&p)) {
        Some(found) => found?,
        None => attributes(&query_stat(&query_path(ptr, true)?)?),
    };
    if !helpers::copy_to_user_bytes(out, &data, data.len()) {
        return Err(87);
    }
    Ok(1)
}

/// CREATE_ALWAYS replaces a hidden or a system file only if the program
/// names the same attribute. Otherwise it would lose it without a word.
pub(super) fn would_unhide(ptr: u64, marks: u32, wide: bool) -> bool {
    const HIDDEN_OR_SYSTEM: u32 = 6;
    query_path(ptr, wide)
        .and_then(|path| query_stat(&path))
        .is_ok_and(|stat| u32::from(stat.dos_attrs) & HIDDEN_OR_SYSTEM & !marks != 0)
}

pub(super) fn set_attributes(ptr: u64, attrs: u32, wide: bool) -> Result<u64, u32> {
    set_path_attributes(&query_path(ptr, wide)?, attrs)
}

fn set_path_attributes(path: &str, attrs: u32) -> Result<u64, u32> {
    use crate::fs::{exfat::DOS_MASK, permissions, vfs};
    if !places::editable(path) {
        return Err(5);
    }
    let st = query_stat(path)?;
    if st.is_symlink || !permissions::check_permission(st.uid, st.gid, st.mode, permissions::PERM_MODIFY) {
        return Err(5);
    }
    // DIRECTORY is structural. A read/modify/write of a directory's
    // existing attributes must not turn it into a regular file.
    // TEMPORARY, OFFLINE and NOT_CONTENT_INDEXED are hints for caches and
    // search. As on FAT volumes under Windows, they are taken and not kept.
    const HINTS: u32 = 0x0100 | 0x1000 | 0x2000;
    if attrs & !(u32::from(DOS_MASK) | FILE_ATTRIBUTE_DIRECTORY | FILE_ATTRIBUTE_NORMAL | HINTS) != 0 {
        return Err(50);
    }
    let selected = attrs as u8 & DOS_MASK;
    vfs::dos::set_attributes(path, selected, (st.uid, st.gid, st.mode)).map_err(|err| match err {
        vfs::FsError::NotSupported => 50,
        _ => file_error(err),
    })?;
    Ok(1)
}

fn flags(kind: crate::fs::file::FileType, mode: u16, dos: u8) -> u32 {
    let mut attrs = u32::from(dos & crate::fs::exfat::DOS_MASK);
    if kind == crate::fs::file::FileType::Directory {
        attrs |= FILE_ATTRIBUTE_DIRECTORY;
    }
    if read_only(mode) {
        attrs |= FILE_ATTRIBUTE_READONLY;
    }
    if attrs == 0 { FILE_ATTRIBUTE_NORMAL } else { attrs }
}

fn attribute_flags(stat: &crate::fs::vfs::StatResult) -> u32 {
    if stat.is_symlink { return 0x400; } // FILE_ATTRIBUTE_REPARSE_POINT
    flags(stat.file_type, stat.mode, stat.dos_attrs)
}

/// Creation, access and write time as FILETIME. Queries by name and by handle
/// must agree to the tick: programs compare them to detect a changed file.
fn file_times(times: &crate::fs::timestamps::FileTimes) -> [u8; 24] {
    let mut data = [0u8; 24];
    // VFS does not supply an independent creation time. Programs show an empty
    // one as the year 1601, so the last change stands in for it.
    let changed = (times.mtime, times.mtime_nsec);
    for (offset, (seconds, nanos)) in [(0, changed), (8, (times.atime, 0)), (16, changed)] {
        if seconds != 0 || nanos != 0 {
            let ticks = (seconds as u64 + UNIX_TO_WINDOWS_EPOCH_SECS) * WINDOWS_TICK_HZ
                + u64::from(nanos / 100);
            data[offset..offset + 8].copy_from_slice(&ticks.to_le_bytes());
        }
    }
    data
}

// WIN32_FILE_ATTRIBUTE_DATA is also the prefix of WIN32_FIND_DATAW.
fn attributes(stat: &crate::fs::vfs::StatResult) -> [u8; 36] {
    let mut data = [0u8; 36];
    data[0..4].copy_from_slice(&attribute_flags(stat).to_le_bytes());
    data[4..28].copy_from_slice(&file_times(&stat.times));
    data[28..32].copy_from_slice(&((stat.size >> 32) as u32).to_le_bytes());
    data[32..36].copy_from_slice(&(stat.size as u32).to_le_bytes());
    data
}

fn time_argument(addr: u64) -> Result<u64, u32> {
    if addr == 0 { Ok(0) } else { read_user_u64(addr).ok_or(998) }
}

fn time_value(raw: u64) -> Result<Option<(u32, u32)>, u32> {
    if raw == 0 {
        return Ok(None);
    }
    // Per-handle suppression of future timestamp updates needs VFS support.
    if raw == u64::MAX {
        return Err(50);
    }
    let seconds = (raw / WINDOWS_TICK_HZ)
        .checked_sub(UNIX_TO_WINDOWS_EPOCH_SECS)
        .and_then(|s| u32::try_from(s).ok())
        .ok_or(87u32)?;
    Ok(Some((seconds, (raw % WINDOWS_TICK_HZ) as u32 * 100)))
}

pub(super) fn set_file_time(handle: u64, created: u64, access: u64, modified: u64) -> Result<u64, u32> {
    set_times(handle, time_argument(created)?, time_argument(access)?, time_argument(modified)?)
}

fn set_times(handle: u64, created: u64, access: u64, modified: u64) -> Result<u64, u32> {
    use crate::fs::{permissions, timestamps::TimeUpdate, vfs};
    let fd = map_fd_handle(handle).ok_or(6u32)?;
    let io = sharing::io(fd).ok_or(6u32)?;
    if !io.write_attributes || sharing::withheld(fd, 0x100) {
        return Err(5);
    }
    // anyOS exFAT stores GID and mode at the creation-time offset. As on
    // Windows file systems without that field, the time is checked and dropped
    // when it comes with others. Alone it would have no effect at all.
    let created = time_value(created)?.is_some();
    let change = TimeUpdate {
        atime: time_value(access)?.map(|t| t.0),
        mtime: time_value(modified)?,
    };
    if created && change.atime.is_none() && change.mtime.is_none() {
        return Err(50);
    }
    let _guard = io.position.lock();
    if !sharing::io(fd).is_some_and(|s| alloc::sync::Arc::ptr_eq(&s, &io)) {
        return Err(6);
    }
    let id = regular_file(fd).ok_or(6u32)?;
    if change.atime.is_none() && change.mtime.is_none() {
        return Ok(1);
    }
    let path = vfs::path_for_times(id, false).map_err(file_error)?;
    let st = vfs::stat(&path).map_err(file_error)?;
    if st.is_symlink || !permissions::check_permission(st.uid, st.gid, st.mode, permissions::PERM_MODIFY) {
        return Err(5);
    }
    vfs::set_times(&path, change, (st.uid, st.gid, st.mode)).map_err(|e| match e {
        vfs::FsError::InvalidPath => 87,
        vfs::FsError::NotSupported => 50,
        _ => file_error(e),
    })?;
    Ok(1)
}

// FILE_BASIC_INFO and BY_HANDLE_FILE_INFORMATION must refer to the open
// object even after rename or replacement. Never re-open its old path.
fn handle_basic(id: u32) -> Option<([u8; 40], u64)> {
    let (kind, size, _, times, mode, dos) = crate::fs::vfs::fstat_with_dos(id).ok()?;
    let mut basic = [0u8; 40];
    basic[..24].copy_from_slice(&file_times(&times));
    let attrs = flags(kind, mode, dos);
    basic[32..36].copy_from_slice(&attrs.to_le_bytes());
    Some((basic, size))
}

/// The link behind a handle opened with FILE_FLAG_OPEN_REPARSE_POINT.
fn link_info(handle: u64) -> Option<(crate::fs::vfs::StatResult, String)> {
    let entry = crate::task::scheduler::current_fd_get(map_fd_handle(handle)?)?;
    let crate::fs::fd_table::FdKind::LinuxPath { id } = entry.kind else { return None };
    super::super::linux::symlink_info(id)
}

/// Open the link itself instead of its target. None means that the name is
/// not a link and the ordinary open applies. Errors are NTSTATUS values.
pub(super) fn open_reparse_point(name: &str, access: u64, share: u32) -> Option<Result<u64, u32>> {
    let native = dos_path_to_native(name)?;
    let stat = crate::fs::vfs::lstat(&native).ok().filter(|st| st.is_symlink)?;
    let open = || {
        let reservation = sharing::Reservation::acquire(&native, access, share)?;
        let fd = super::super::linux::open_symlink(&native, stat).ok_or(STATUS_NO_MEMORY)?;
        reservation.attach(fd, false).inspect_err(|_| {
            crate::syscall::handlers::sys_close(fd);
        })
    };
    Some(open())
}

/// Zero keeps a field. So does -1, which also stops later writes through this
/// handle from changing it. That is not supported and rarely visible.
fn set_basic_info(handle: u64, fd: u32, data: u64, bytes: u32) -> Result<u64, u32> {
    if bytes < 40 { return Err(24); }
    let info = helpers::copy_user_bytes(data, 40, 40).ok_or(998u32)?;
    let field = |i: usize| u64::from_le_bytes(info[i * 8..i * 8 + 8].try_into().unwrap());
    let time = |raw: u64| if raw == u64::MAX { 0 } else { raw };
    let attrs = u32::from_le_bytes(info[32..36].try_into().unwrap());
    // The time of the last metadata change (field 3) is not kept separately.
    set_times(handle, time(field(0)), time(field(1)), time(field(2)))?;
    if attrs != 0 {
        let id = regular_file(fd).ok_or(6u32)?;
        let path = crate::fs::vfs::path_for_times(id, false).map_err(file_error)?;
        set_path_attributes(&path, attrs)?;
    }
    Ok(1)
}

/// SetFileInformationByHandle: FileDispositionInfo removes the name with the
/// last handle, FileDispositionInfoEx with POSIX semantics removes it now.
pub(super) fn set_handle_info(handle: u64, class: u32, data: u64, bytes: u32) -> Result<u64, u32> {
    use crate::fs::{file::FileType, vfs};
    let fd = map_fd_handle(handle).ok_or(6u32)?;
    if class == 6 { // FileEndOfFileInfo
        if bytes < 8 { return Err(24); }
        let size = read_user_u64(data).ok_or(998u32)?;
        return if size > i64::MAX as u64 { Err(87) } else { set_end(handle, Some(size)) };
    }
    if class == 0 { // FileBasicInfo
        return set_basic_info(handle, fd, data, bytes);
    }
    if class == 3 { // FileRenameInfo
        return super::rename::by_handle(fd, data, bytes);
    }
    let flags = match class {
        4 if bytes >= 1 => u32::from(helpers::copy_user_bytes(data, 1, 1).ok_or(998u32)?[0] != 0),
        21 if bytes >= 4 => read_user_u32(data).ok_or(998u32)?,
        4 | 21 => return Err(24),
        _ => return Err(50),
    };
    // DELETE, POSIX_SEMANTICS, FORCE_IMAGE_SECTION_CHECK, IGNORE_READONLY_ATTRIBUTE
    if flags & !0x17 != 0 { return Err(87); }
    let path = sharing::deletable(fd)?;
    if flags & 1 == 0 { return sharing::set_delete_pending(fd, false).map(|()| 1); }
    may_edit(&path, false)?;
    let st = vfs::lstat(&path).map_err(file_error)?;
    if !st.is_symlink {
        if flags & 0x10 == 0 && (read_only(st.mode) || st.dos_attrs & 1 != 0) { return Err(5); }
        if st.file_type == FileType::Directory
            && vfs::read_dir(&path).map_err(file_error)?.iter().any(|e| e.name != "." && e.name != "..")
        {
            return Err(145); // ERROR_DIR_NOT_EMPTY
        }
    }
    if flags & 2 == 0 {
        return sharing::set_delete_pending(fd, true).map(|()| 1);
    }
    vfs::shm::unlink(&path).map_err(file_error)?;
    sharing::set_delete_pending(fd, false).map(|()| 1)
}

/// FSCTL_GET_REPARSE_POINT: a REPARSE_DATA_BUFFER for a symbolic link.
fn reparse_data(target: &str) -> Option<Vec<u8>> {
    let relative = !target.starts_with('/');
    let print = if relative {
        target.replace('/', "\\")
    } else {
        // symbolic_link() marks a verbatim target with a second slash.
        let (prefix, path) = target.strip_prefix("//").map_or(("", target), |_| (r"\\?\", &target[1..]));
        let tail = path.strip_prefix(WXE_DRIVE_C_ROOT).filter(|s| s.starts_with('/'))?;
        alloc::format!("{prefix}C:{}", tail.replace('/', "\\"))
    };
    let substitute = if relative {
        print.clone()
    } else {
        alloc::format!(r"\??\{}", print.strip_prefix(r"\\?\").unwrap_or(&print))
    };
    let wide = |s: &str| s.encode_utf16().flat_map(u16::to_le_bytes).collect::<Vec<u8>>();
    let (substitute, print) = (wide(&substitute), wide(&print));
    let len = |n: usize| u16::try_from(n).ok().filter(|&n| n <= 16 * 1024 - 20);
    let total = len(12 + substitute.len() + print.len())?;
    let mut data = Vec::with_capacity(8 + total as usize);
    data.extend_from_slice(&SYMLINK_TAG.to_le_bytes());
    for value in [total, 0, 0, substitute.len() as u16, substitute.len() as u16, print.len() as u16] {
        data.extend_from_slice(&value.to_le_bytes());
    }
    data.extend_from_slice(&u32::from(relative).to_le_bytes()); // SYMLINK_FLAG_RELATIVE
    data.extend_from_slice(&substitute);
    data.extend_from_slice(&print);
    Some(data)
}

const SYMLINK_TAG: u32 = 0xa000_000c; // IO_REPARSE_TAG_SYMLINK

pub(super) fn handle_info(handle: u64, out: u64) -> Option<u64> {
    if let Some((stat, _)) = link_info(handle) {
        let mut data = [0u8; 52];
        data[..28].copy_from_slice(&attributes(&stat)[..28]);
        data[40..44].copy_from_slice(&1u32.to_le_bytes());
        return Some(helpers::copy_to_user_bytes(out, &data, data.len()) as u64);
    }
    let id = regular_file(map_fd_handle(handle)?)?;
    let (basic, size) = handle_basic(id)?;
    let mut data = [0u8; 52]; // BY_HANDLE_FILE_INFORMATION
    data[..4].copy_from_slice(&basic[32..36]);
    data[4..28].copy_from_slice(&basic[..24]);
    data[32..36].copy_from_slice(&((size >> 32) as u32).to_le_bytes());
    data[36..40].copy_from_slice(&(size as u32).to_le_bytes());
    data[40..44].copy_from_slice(&1u32.to_le_bytes());
    if let Some((volume, index)) = crate::fs::vfs::ofd::exfat_identity(id) {
        data[28..32].copy_from_slice(&volume.to_le_bytes());
        data[48..52].copy_from_slice(&index.to_le_bytes());
    }
    Some(helpers::copy_to_user_bytes(out, &data, data.len()) as u64)
}

pub(super) fn handle_info_ex(handle: u64, class: u32, out: u64, bytes: u32) -> Result<u64, u32> {
    if class == 9 { // FileAttributeTagInfo
        if bytes < 8 { return Err(24); }
        let (attrs, tag) = if let Some((stat, _)) = link_info(handle) {
            (attribute_flags(&stat), SYMLINK_TAG)
        } else {
            let id = map_fd_handle(handle).and_then(regular_file).ok_or(6u32)?;
            let (basic, _) = handle_basic(id).ok_or(6u32)?;
            (u32::from_le_bytes([basic[32], basic[33], basic[34], basic[35]]), 0)
        };
        let mut data = [0u8; 8];
        data[..4].copy_from_slice(&attrs.to_le_bytes());
        data[4..].copy_from_slice(&tag.to_le_bytes());
        if !helpers::copy_to_user_bytes(out, &data, data.len()) { return Err(998); }
        return Ok(1);
    }
    if let (0, Some((stat, _))) = (class, link_info(handle)) {
        if bytes < 40 { return Err(24); }
        let source = attributes(&stat);
        let mut data = [0u8; 40];
        data[..24].copy_from_slice(&source[4..28]);
        data[32..36].copy_from_slice(&source[..4]);
        if !helpers::copy_to_user_bytes(out, &data, data.len()) { return Err(998); }
        return Ok(1);
    }
    if class == 0 { // FileBasicInfo
        if bytes < 40 { return Err(24); }
        let id = map_fd_handle(handle).and_then(regular_file).ok_or(6u32)?;
        let (data, _) = handle_basic(id).ok_or(6u32)?;
        if !helpers::copy_to_user_bytes(out, &data, data.len()) { return Err(998); }
        return Ok(1);
    }
    if class == 1 { // FileStandardInfo
        if bytes < 24 { return Err(24); }
        let id = map_fd_handle(handle).and_then(regular_file).ok_or(6u32)?;
        let (size, allocated, directory, retired) =
            crate::fs::vfs::ofd::exfat_sizes(id).ok_or(50u32)?;
        let links = u32::from(!retired);
        let mut data = [0u8; 24];
        data[..8].copy_from_slice(&allocated.to_le_bytes());
        data[8..16].copy_from_slice(&size.to_le_bytes());
        data[16..20].copy_from_slice(&links.to_le_bytes());
        data[20] = retired as u8;
        data[21] = directory as u8;
        if !helpers::copy_to_user_bytes(out, &data, data.len()) { return Err(998); }
        return Ok(1);
    }
    if class == 2 { // FileNameInfo, without the volume or the pipe device
        if bytes < 8 { return Err(24); }
        let name = match super::named_pipe::lookup(handle) {
            Some(pipe) => String::from(pipe.title()),
            None => {
                let id = map_fd_handle(handle).and_then(regular_file).ok_or(6u32)?;
                let path = crate::fs::vfs::get_fd_path(id).map_err(file_error)?;
                super::crt::native_to_dos_path(&path).split_off(2)
            }
        };
        let name: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let fits = name.len().min(bytes as usize - 4) & !1;
        let mut data = (name.len() as u32).to_le_bytes().to_vec();
        data.extend_from_slice(&name[..fits]);
        if !helpers::copy_to_user_bytes(out, &data, data.len()) { return Err(998); }
        return if fits == name.len() { Ok(1) } else { Err(234) };
    }
    if class != 18 { return Err(87); } // FileIdInfo
    if bytes < 24 { return Err(24); } // ERROR_BAD_LENGTH
    let id = map_fd_handle(handle).and_then(regular_file).ok_or(6u32)?;
    let (volume, index) = crate::fs::vfs::ofd::exfat_identity(id).ok_or(50u32)?;
    let mut data = [0u8; 24];
    data[..4].copy_from_slice(&volume.to_le_bytes());
    data[8..12].copy_from_slice(&index.to_le_bytes());
    if !helpers::copy_to_user_bytes(out, &data, data.len()) { return Err(998); }
    Ok(1)
}

fn search_entries(path: &str) -> Result<CrtSearch, u32> {
    let (dir, pattern) = path.rsplit_once('/').ok_or(123u32)?;
    let dir = if dir.is_empty() { "/" } else { dir };
    let (uid, gid, mode) = crate::fs::vfs::get_permissions(dir).map_err(directory_error)?;
    if !crate::fs::permissions::check_permission(
        uid,
        gid,
        mode,
        crate::fs::permissions::PERM_READ,
    ) {
        return Err(5);
    }
    let mut entries = crate::fs::vfs::read_dir(dir).map_err(directory_error)?;
    let listed = places::listed(dir);
    entries.retain(|entry| listed(&entry.name));
    // exFAT stores no dot entries. Enumerate them for every folder, including
    // empty ones, but not for the root of the drive.
    if places::on_drive(dir) != Some("") {
        for name in [".", ".."] {
            if matches_name(pattern, name) && !entries.iter().any(|e| e.name == name) {
                entries.push(crate::fs::file::DirEntry {
                    atime: 0,
                    mtime_nsec: 0,
                    mtime: 0,
                    dos_attrs: 0,
                    name: String::from(name),
                    file_type: crate::fs::file::FileType::Directory,
                    size: 0,
                    is_symlink: false,
                    uid, gid, mode,
                });
            }
        }
    }
    entries.retain(|entry| matches_name(pattern, &entry.name));
    if entries.len() > 65536 {
        return Err(8);
    }
    // Programs skip the first two entries as "." and "..", and expect the
    // other names in the order of an NTFS directory.
    let dots = |name: &str| match name { "." => 0, ".." => 1, _ => 2 };
    let upper = |name: &str| name.chars().flat_map(char::to_uppercase).collect::<String>();
    entries.sort_by_cached_key(|entry| (dots(&entry.name), upper(&entry.name)));
    entries.shrink_to_fit();
    Ok(entries.into_iter())
}

fn write_find_data(attrs: &[u8; 36], title: &str, out: u64) -> Option<()> {
    if title.encode_utf16().count() >= 260 {
        return None;
    }
    let mut data = [0u8; 592]; // WIN32_FIND_DATAW
    data[..36].copy_from_slice(attrs);
    if attrs[1] & 4 != 0 { // dwReserved0 holds the tag of a reparse point.
        data[36..40].copy_from_slice(&SYMLINK_TAG.to_le_bytes());
    }
    for (dst, src) in data[44..564].chunks_exact_mut(2).zip(title.encode_utf16()) {
        dst.copy_from_slice(&src.to_le_bytes());
    }
    helpers::copy_to_user_bytes(out, &data, data.len()).then_some(())
}

/// The times of a listed file. One without an own access time counts as used
/// when it was written.
fn entry_times(entry: &crate::fs::file::DirEntry) -> crate::fs::timestamps::FileTimes {
    let atime = if entry.atime != 0 { entry.atime } else { entry.mtime };
    crate::fs::timestamps::FileTimes { atime, mtime: entry.mtime, mtime_nsec: entry.mtime_nsec }
}

fn write_find_entry(entry: &crate::fs::file::DirEntry, out: u64) -> Option<()> {
    let mut attrs = [0u8; 36];
    let flags = if entry.is_symlink { 0x400 } else { flags(entry.file_type, entry.mode, entry.dos_attrs) };
    attrs[..4].copy_from_slice(&flags.to_le_bytes());
    attrs[4..28].copy_from_slice(&file_times(&entry_times(entry)));
    attrs[28..32].copy_from_slice(&((entry.size >> 32) as u32).to_le_bytes());
    attrs[32..36].copy_from_slice(&(entry.size as u32).to_le_bytes());
    write_find_data(&attrs, &entry.name, out)
}

pub(super) fn find_first(ptr: u64, out: u64) -> Result<u64, u32> {
    let pd = current_process_pd().ok_or(6u32)?;
    let pipes = read_wxe_string(ptr, true).and_then(|p| pipe_files::search(&p));
    let native = if pipes.is_some() { String::new() } else { named_path(&read_wxe_string(ptr, true).ok_or(87u32)?)? };
    let search = if let Some(found) = pipes {
        let mut search = found?;
        write_find_entry(&search.next().ok_or(2u32)?, out).ok_or(87u32)?;
        search
    } else if native.contains(['*', '?']) {
        let mut search = search_entries(&native)?;
        write_find_entry(&search.next().ok_or(2u32)?, out).ok_or(87u32)?;
        search
    } else {
        let stat = query_stat(&native)?;
        let title = native.rsplit('/').next().ok_or(123u32)?;
        write_find_data(&attributes(&stat), title, out).ok_or(87u32)?;
        Vec::new().into_iter()
    };
    let base = find_handle_base();
    let mut table = WXE_PROCESSES.lock();
    let slots = &mut table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?.find_slots;
    let index = slots.iter().position(Option::is_none).unwrap_or(slots.len());
    if index >= 64 {
        return Err(4);
    }
    if index == slots.len() {
        slots.push(None);
    }
    slots[index] = Some(search);
    Ok(base + index as u64)
}

pub(super) fn find_next(handle: u64, out: u64) -> Option<u64> {
    let index = usize::try_from(handle.checked_sub(find_handle_base())?).ok()?;
    let pd = current_process_pd()?;
    let mut table = WXE_PROCESSES.lock();
    let slots = &mut table.iter_mut().find(|p| p.pd == pd)?.find_slots;
    let entry = slots.get_mut(index)?.as_mut()?.next();
    drop(table);
    let Some(entry) = entry else {
        write_user_u32(last_error_address(), 18); // ERROR_NO_MORE_FILES
        return Some(0);
    };
    write_find_entry(&entry, out)?;
    Some(1)
}

pub(super) const LIST_DIRECTORY: u32 = 0x031a;

/// Mode 0 describes the next entry of an open directory without taking it,
/// 1 starts again with `pattern` before that, and 2 takes the entry.
pub(super) fn list_directory(handle: u64, mode: u64, pattern: u64, out: u64) -> Result<u64, u32> {
    if let Some(pipes) = pipe_files::listing(handle) {
        let name = if pattern == 0 { None } else { Some(read_wxe_string(pattern, true).ok_or(87u32)?) };
        if let Some(entry) = pipe_files::next(&pipes, mode, name.as_deref())? {
            write_find_entry(&entry, out).ok_or(87u32)?;
        }
        return Ok(1);
    }
    let pd = current_process_pd().ok_or(6u32)?;
    let fd = map_fd_handle(handle).ok_or(6u32)?;
    let slot = regular_file(fd).ok_or(6u32)?;
    let known = {
        let mut table = WXE_PROCESSES.lock();
        let process = table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?;
        let listing = process.listings.iter_mut().find(|l| l.0 == fd);
        if mode == 2 {
            return Ok(listing.and_then(|l| l.1.next()).is_some() as u64);
        }
        listing.is_some()
    };
    if mode == 1 || !known {
        let mut path = crate::fs::vfs::get_fd_path(slot).map_err(file_error)?;
        path.push_str("/*");
        let mut search = search_entries(&path)?;
        if pattern != 0 {
            let name = read_wxe_string(pattern, true).ok_or(87u32)?;
            let mut entries: Vec<_> = search.collect();
            entries.retain(|entry| in_expression(&name, &entry.name));
            search = entries.into_iter();
        }
        let mut table = WXE_PROCESSES.lock();
        let listings = &mut table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?.listings;
        listings.retain(|l| l.0 != fd);
        listings.push((fd, search));
    }
    let entry = {
        let table = WXE_PROCESSES.lock();
        table.iter().find(|p| p.pd == pd)
            .and_then(|p| p.listings.iter().find(|l| l.0 == fd))
            .and_then(|l| l.1.as_slice().first().cloned())
    };
    write_find_entry(&entry.ok_or(18u32)?, out).ok_or(87u32)?;
    Ok(1)
}

pub(super) fn end_listing(fd: u32) {
    let Some(pd) = current_process_pd() else { return };
    let mut table = WXE_PROCESSES.lock();
    if let Some(process) = table.iter_mut().find(|p| p.pd == pd) {
        process.listings.retain(|l| l.0 != fd);
    }
}

pub(super) const SYSTEM_TIMES: u32 = 0x031b;

/// Idle and total time of all processors in units of 100 nanoseconds
pub(super) fn system_times(out: u64) -> u64 {
    use crate::task::scheduler;
    let unit = WINDOWS_TICK_HZ / crate::arch::hal::timer_frequency_hz().max(1);
    let (mut idle, mut total) = (0u64, 0u64);
    for cpu in 0..crate::arch::hal::cpu_count() {
        idle += u64::from(scheduler::per_cpu_idle_ticks(cpu)) * unit;
        total += u64::from(scheduler::per_cpu_total_ticks(cpu)) * unit;
    }
    let mut bytes = [0u8; 16];
    bytes[..8].copy_from_slice(&idle.to_le_bytes());
    bytes[8..].copy_from_slice(&total.max(idle).to_le_bytes());
    helpers::copy_to_user_bytes(out, &bytes, 16) as u64
}

pub(super) fn find_close(handle: u64) -> Option<u64> {
    let index = usize::try_from(handle.checked_sub(find_handle_base())?).ok()?;
    let pd = current_process_pd()?;
    let mut table = WXE_PROCESSES.lock();
    let slots = &mut table.iter_mut().find(|p| p.pd == pd)?.find_slots;
    let search = slots.get_mut(index)?.take()?;
    drop(table);
    drop(search);
    Some(1)
}

pub(super) fn is_unicode(ptr: u64, len: u32, tests: u64) -> Option<u64> {
    let bytes = helpers::copy_user_bytes(ptr, len as usize, MAX_CONVERSION)?;
    let mask = if tests == 0 {
        u32::MAX
    } else {
        read_user_u32(tests)?
    };
    let flags = codepage::signature(&bytes, mask);
    if tests != 0 && !write_user_u32(tests, flags) {
        return None;
    }
    Some((flags == 8) as u64)
}

fn input(ptr: u64, len: i32, wide: bool) -> Option<Vec<u8>> {
    if len == -1 {
        return terminated(ptr, MAX_CONVERSION, wide);
    }
    let bytes = usize::try_from(len).ok()? * (1 + wide as usize);
    helpers::copy_user_bytes(ptr, bytes, MAX_CONVERSION)
}

/// Copy a terminated string including its NUL. Start small for UI strings
/// and proceed a page at a time for documents. Never assume that the page
/// after the terminator is mapped, even for an unaligned UTF-16 pointer.
pub(super) fn terminated(ptr: u64, max_bytes: usize, wide: bool) -> Option<Vec<u8>> {
    let step = 1 + wide as usize;
    let limit = max_bytes.min(MAX_CONVERSION);
    let mut result = Vec::new();
    while result.len() < limit {
        let addr = ptr.checked_add(result.len() as u64)?;
        let chunk = if result.is_empty() { 64 } else { 4096 };
        let n = (4096 - (addr as usize & 4095))
            .min(limit - result.len())
            .min(chunk);
        let bytes = helpers::copy_user_bytes(addr, n, 4096)?;
        let previous = result.len() / step * step;
        result.extend_from_slice(&bytes);
        let mut units = result[previous..].chunks_exact(step);
        if let Some(i) = units.position(|unit| unit.iter().all(|&b| b == 0)) {
            result.truncate(previous + (i + 1) * step);
            return Some(result);
        }
    }
    None
}

// MultiByteToWideChar counts UTF-16 code units, even if the buffer
// ends between two surrogates. Windows writes the available prefix on
// ERROR_INSUFFICIENT_BUFFER. A size query never touches the destination.
fn to_wide_chars(regs: &SyscallRegs) -> Result<u64, u32> {
    let cp = regs.r10 as u32;
    let flags = regs.rdx as u32;
    let len = regs.r9 as i32;
    let dst = stack_arg(regs, 5).ok_or(87u32)?;
    let cap = usize::try_from(stack_arg(regs, 6).ok_or(87u32)? as i32).map_err(|_| 87u32)?;
    if len == 0 || regs.r8 == 0 || (cap != 0 && (dst == 0 || dst == regs.r8))
        || !matches!(cp, 0 | 1 | 3 | 1252 | 65001)
    {
        return Err(87); // ERROR_INVALID_PARAMETER
    }
    let data = input(regs.r8, len, false).ok_or(87u32)?;
    let invalid = cp == 65001 && flags & 8 != 0 && core::str::from_utf8(&data).is_err();
    let text = codepage::decode(cp, &data, false).ok_or(1113u32)?;
    let mut units = text.encode_utf16();
    let mut count = 0;
    if cap != 0 {
        let out: Vec<u8> = units.by_ref().take(cap).flat_map(u16::to_le_bytes).collect();
        if !helpers::copy_to_user_bytes(dst, &out, 2 * MAX_CONVERSION) {
            return Err(87);
        }
        count = out.len() / 2;
        if units.next().is_some() {
            return Err(122);
        }
    }
    if invalid {
        return Err(1113); // ERROR_NO_UNICODE_TRANSLATION
    }
    Ok(if cap == 0 { units.count() } else { count } as u64)
}

pub(super) fn convert(regs: &SyscallRegs, to_wide: bool) -> Option<u64> {
    if to_wide {
        return match to_wide_chars(regs) {
            Ok(count) => Some(count),
            Err(error) => {
                write_user_u32(last_error_address(), error);
                None
            }
        };
    }
    let cp = regs.r10 as u32;
    let flags = regs.rdx as u32;
    let data = input(regs.r8, regs.r9 as i32, true)?;
    let dst = stack_arg(regs, 5)?;
    let cap = usize::try_from(stack_arg(regs, 6)? as i32).ok()?;
    let default = stack_arg(regs, 7)?;
    let used = stack_arg(regs, 8)?;
    // Windows 10 1709+ permits both optional arguments for CP_UTF8.
    // No scalar needs a fallback byte, so leave that pointer untouched.
    if cp == 65001 && flags & !0x6f0 != 0 {
        write_user_u32(last_error_address(), 1004); // ERROR_INVALID_FLAGS
        return None;
    }
    let fallback = if cp == 65001 || default == 0 {
        b'?'
    } else {
        helpers::copy_user_bytes(default, 1, 1)?[0]
    };
    let units: Vec<_> = data
        .chunks_exact(2)
        .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
        .collect();
    let Some((bytes, replaced)) = codepage::encode(cp, &units, flags & 0x80 != 0, fallback) else {
        write_user_u32(last_error_address(), if cp == 65001 { 1113 } else { 87 });
        return None;
    };
    if used != 0 && !write_user_u32(used, replaced as u32) {
        return None;
    }
    if cap != 0 && bytes.len() > cap {
        write_user_u32(last_error_address(), 122); // ERROR_INSUFFICIENT_BUFFER
        return None;
    }
    if cap != 0 && !helpers::copy_to_user_bytes(dst, &bytes, 2 * MAX_CONVERSION) {
        write_user_u32(last_error_address(), 87);
        return None;
    }
    Some(bytes.len() as u64)
}

// MSVCRT's _[w]finddata64_t has a different layout from WIN32_FIND_DATA.
// Its end-of-search status is -1, whereas FindNextFile returns FALSE.
pub(super) const CRT_FIND_FIRST: u32 = 0x0268;
const CRT_FIND_FIRST_W: u32 = 0x0269;
const CRT_FIND_NEXT_W: u32 = 0x026b;
pub(super) const CRT_FIND_CLOSE: u32 = 0x026c;
const CRT_HANDLE: u64 = 0x3_0000_0000;
pub(super) type CrtSearch = alloc::vec::IntoIter<crate::fs::file::DirEntry>;

/// Name matching of the NT directory query. Besides * and ? there are three
/// wildcards into which Win32 translates DOS patterns: < stops before the
/// last dot, > matches no dot but nothing at a dot or the end, and " is a dot
/// or the end.
pub(super) fn in_expression(pattern: &str, name: &str) -> bool {
    let pattern: Vec<char> = pattern.chars().collect();
    let last_dot = name.chars().count() - name.chars().rev().position(|c| c == '.').map_or(0, |i| i + 1);
    let has_dot = name.contains('.');
    // Which prefixes of the pattern match the name so far
    let mut states = alloc::vec![false; pattern.len() + 1];
    states[0] = true;
    for (i, c) in name.chars().map(Some).chain(core::iter::once(None)).enumerate() {
        for (j, &p) in pattern.iter().enumerate() {
            let empty = match p {
                '*' | '<' => true,
                '>' => matches!(c, None | Some('.')),
                '"' => c.is_none(),
                _ => false,
            };
            if states[j] && empty { states[j + 1] = true; }
        }
        let Some(c) = c else { break };
        let mut next = alloc::vec![false; pattern.len() + 1];
        for (j, &p) in pattern.iter().enumerate() {
            if !states[j] { continue; }
            match p {
                '*' => next[j] = true,
                '<' => next[j] |= !(has_dot && i == last_dot),
                '?' => next[j + 1] = true,
                '>' => next[j + 1] |= c != '.',
                '"' => next[j + 1] |= c == '.',
                _ => next[j + 1] |= p == c || p.to_uppercase().eq(c.to_uppercase()),
            }
        }
        states = next;
    }
    states[pattern.len()]
}

pub(super) fn matches_name(pattern: &str, name: &str) -> bool {
    if pattern == "*.*" || pattern == "*" {
        return true;
    }
    let (mut pat, mut text) = (pattern, name);
    let mut star = None;
    while !text.is_empty() {
        let c = text.chars().next().unwrap();
        match pat.chars().next() {
            Some('*') => {
                pat = &pat[1..];
                star = Some((pat, text));
            }
            Some(p) if p == '?' || c.eq_ignore_ascii_case(&p) => {
                text = &text[c.len_utf8()..];
                pat = &pat[p.len_utf8()..];
            }
            _ => {
                let Some((rest, matched)) = star else {
                    return false;
                };
                let Some(first) = matched.chars().next() else {
                    return false;
                };
                text = &matched[first.len_utf8()..];
                pat = rest;
                star = Some((pat, text));
            }
        }
    }
    pat.trim_matches('*').is_empty()
}

mod crt_search;

pub(super) fn crt_find(op: u32, arg: u64, out: u64) -> Option<u64> {
    // The table guard in run has gone out of scope before touching the TEB.
    crt_search::run(op, arg, out).map_err(|error| {
        write_user_u32(last_error_address(), error);
    }).ok()
}

/// The path of something that a program makes, changes or removes.
pub(super) fn valid_path(name: &str) -> Result<String, u32> {
    Some(name).filter(|n| !forbidden_name(n)).and_then(dos_path_to_native).ok_or(123)
}

fn edit_path(name: &str, create: bool) -> Result<String, u32> {
    let native = valid_path(name)?;
    may_edit(&native, create)?;
    Ok(native)
}

/// Whether the program may make (`create`) or change this name.
pub(super) fn may_edit(native: &str, create: bool) -> Result<(), u32> {
    checked_parent(native, create, true).map(|_| ())
        .map_err(|e| if matches!(e, crate::fs::vfs::FsError::NotFound) { 3 } else { 5 })
}

use crate::task::users::windows_setup::installer;

// Reuse the one parent lookup for permission checking and inheritance.
// get_permissions can fall back to 0xFFF on lookup failure. Never widen
// access when the backing directory could not be inspected.
fn checked_parent(path: &str, create: bool, require_drive: bool) -> Result<Option<u16>, crate::fs::vfs::FsError> {
    use crate::fs::permissions::{check_permission, needed_to_delete, PERM_CREATE};
    use crate::fs::vfs::{self, FsError};
    let (parent, _) = path.rsplit_once('/').ok_or(FsError::NotFound)?;
    let parent = if parent.is_empty() { "/" } else { parent };
    let mapped = places::on_drive(parent).is_some();
    if require_drive && !places::editable(parent) || !create && places::fixed(path) {
        return Err(FsError::PermissionDenied);
    }
    let st = vfs::stat(parent)?;
    let modify = create || vfs::tmpfs::volume(parent).is_some();
    if !check_permission(st.uid, st.gid, st.mode, if modify { PERM_CREATE } else { needed_to_delete(st.mode) }) {
        return Err(FsError::PermissionDenied);
    }
    // Below the shared folders everything of a program belongs to who installed
    // it, see `mode_of_new` for the first level.
    let passes_on = installer(st.uid) || places::programs(parent);
    Ok((mapped && passes_on && matches!(st.mode, 0xf00 | 0xf11)).then_some(st.mode))
}

pub(super) fn inherited_directory_mode(path: &str) -> Result<Option<u16>, crate::fs::vfs::FsError> {
    checked_parent(path, true, false)
}

/// Create a file link on the mapped local drive. Keep relative targets
/// relative to the link's directory, independent of the process CWD.
pub(super) fn symbolic_link(to: u64, from: u64, flags: u32) -> Result<u64, u32> {
    use crate::fs::{file::FileType, vfs::{self, FsError}};
    if flags & !3 != 0 { return Err(87); }
    // The backing link metadata cannot distinguish a dangling directory link.
    if flags & 1 != 0 { return Err(50); }
    if !super::super::syscall_capability_allowed(super::super::SYS_SYMLINK) {
        return Err(5);
    }
    let local = |ptr| -> Result<String, u32> {
        let path = read_wxe_string(ptr, true).filter(|s| !s.is_empty()).ok_or(87u32)?;
        let name = path.strip_prefix(r"\\?\").unwrap_or(&path);
        let drive = name.get(..2).is_some_and(|s| s.eq_ignore_ascii_case("C:"));
        if name.starts_with(r"\\") || name.starts_with('/') || name.starts_with(r"\??\")
            || (drive && !name[2..].starts_with(['\\', '/']))
            || (!drive && (name.contains(':') || path != name))
            || name.ends_with(['\\', '/']) || path.trim() != path
        {
            return Err(123);
        }
        Ok(path)
    };
    let link = edit_path(&local(to)?, true)?;
    let target = local(from)?;
    let (parent, _) = link.rsplit_once('/').ok_or(123u32)?;
    let (stored, resolved) = if target.starts_with('\\') || target.as_bytes().get(1) == Some(&b':') {
        let path = dos_path_to_native(&target).ok_or(123u32)?;
        // Resolution ignores a doubled slash. It records that the caller
        // used the verbatim form, which reading the link must return.
        let mark = if target.starts_with(r"\\?\") { "/" } else { "" };
        (alloc::format!("{mark}{path}"), path)
    } else {
        let path = target.replace('\\', "/");
        let absolute = crate::fs::path::normalize(&alloc::format!("{parent}/{path}"));
        (path, absolute)
    };
    // Disallow redirections through other links, including links in parents.
    // The target may be absent, but its resolved location must remain local.
    for path in [parent, resolved.as_str()] {
        if path != WXE_DRIVE_C_ROOT && !path.starts_with("/System/var/wxe/drive_c/") {
            return Err(5);
        }
        let mut rest = path;
        loop {
            match vfs::lstat(rest) {
                Ok(st) if st.is_symlink => return Err(5),
                Ok(st) if rest == resolved && st.file_type == FileType::Directory => return Err(267),
                Ok(_) | Err(FsError::NotFound) => {}
                Err(e) => return Err(file_error(e)),
            }
            if rest == WXE_DRIVE_C_ROOT { break; }
            rest = rest.rsplit_once('/').ok_or(5u32)?.0;
        }
    }
    if link.eq_ignore_ascii_case(&resolved) { return Err(87); }
    vfs::create_symlink(&link, &stored).map_err(|e| match e {
        FsError::NotSupported => 50,
        FsError::InvalidPath => 123,
        _ => file_error(e),
    })?;
    Ok(1)
}

/// Checks its arguments, but no volume supports this for Windows programs yet.
pub(super) fn hard_link(to: u64, from: u64, reserved: u64) -> Result<u64, u32> {
    if reserved != 0 { return Err(87); }
    for ptr in [from, to] {
        let path = read_wxe_string(ptr, true).filter(|s| !s.is_empty()).ok_or(87u32)?;
        let native = dos_path_to_native(&path).ok_or(123u32)?;
        if !native.starts_with("/System/var/wxe/drive_c/") { return Err(5); }
    }
    Err(50)
}

/// Create a directory with one of the three modes that stand for a Windows
/// access list (private to root, readable by all, open to all), or give it to an `existing` file or directory. Mode zero
/// restores what the parent directory passes on.
/// `what` is 0 for a new directory, 1 for an existing entry and 2 to ask
/// whether 1 is allowed, without a change.
pub(super) fn restricted_directory(ptr: u64, mode: u64, what: u64) -> Result<u64, u32> {
    let existing = what != 0;
    use crate::task::users::windows_setup;
    // The account alone is not enough: a sandbox has no such right.
    let (uid, _, limits) = crate::task::scheduler::current_thread_credentials();
    let may = windows_setup::manages() || windows_setup::own_private(uid, limits.is_none(), mode, existing);
    if !super::super::syscall_capability_allowed(super::super::SYS_MKDIR) || !may {
        return Err(5);
    }
    if !(matches!(mode, 0xf00 | 0xf11 | 0xfff) || existing && mode == 0) {
        return Err(87);
    }
    if existing {
        return protect_existing(ptr, mode as u16, what == 2);
    }
    mkdir_mode(ptr, Some(mode as u16))
}

fn protect_existing(ptr: u64, mode: u16, ask: bool) -> Result<u64, u32> {
    use crate::fs::vfs::{self, FsError};
    let code = |error| match error {
        FsError::NotFound | FsError::NotADirectory => 2u32,
        _ => 5,
    };
    if !super::super::syscall_capability_allowed(super::super::SYS_CHMOD) {
        return Err(5);
    }
    let name = read_wxe_string(ptr, true).ok_or(87u32)?;
    let path = valid_path(&name)?;
    checked_parent(&path, true, true).map_err(code)?;
    // Links could lead out of the mapped drive, other owners keep their files.
    let st = vfs::lstat(&path).map_err(code)?;
    let caller = crate::task::scheduler::current_thread_uid();
    if st.is_symlink || !installer(st.uid) || (caller != 0 && caller != st.uid) {
        return Err(5);
    }
    // A program opens and closes its own folders, not those that all share.
    if crate::fs::permissions::posix::sticky(st.mode) || mode == 0xfff && vfs::protected::shared_windows(&path) {
        return Err(5);
    }
    let mode = if mode != 0 { mode } else {
        let (parent, _) = path.rsplit_once('/').ok_or(5u32)?;
        // Not the rights of a shared folder: they are for folders only.
        match vfs::stat(parent).map_err(code)?.mode {
            mode if crate::fs::permissions::posix::sticky(mode) => 0xf11,
            0xfff if vfs::protected::shared_windows(&path) => 0xf11,
            mode => mode,
        }
    };
    if !ask {
        vfs::windows_shared::protect(&path, st.uid, mode).map_err(code)?;
    }
    Ok(1)
}

pub(super) fn create_directory(ptr: u64) -> Result<u64, u32> {
    mkdir_mode(ptr, None)
}

fn mkdir_mode(ptr: u64, requested: Option<u16>) -> Result<u64, u32> {
    make_directory(&read_wxe_string(ptr, true).ok_or(87u32)?, requested)
}

pub(super) fn make_directory(name: &str, requested: Option<u16>) -> Result<u64, u32> {
    use crate::fs::vfs::{self, FsError};
    let path = valid_path(name)?;
    // Programs create a path level by level and rely on 183 for the levels that
    // exist, also below a folder in which they may not create anything.
    let refused = || if path != WXE_DRIVE_C_ROOT && vfs::stat(&path).is_ok() { 183u32 } else { 5 };
    if vfs::protected::setup_adds(&path) {
        return vfs::windows_shared::setup_folder(&path, vfs::windows_shared::SetupFolder::Create(requested))
            .map(|_| 1).map_err(file_error);
    }
    let inherited = checked_parent(&path, true, true)
        .map_err(|e| if matches!(e, FsError::NotFound) { 3 } else { refused() })?;
    if requested.is_some() {
        let kind = vfs::list_mounts().into_iter()
            .filter(|(root, _, _)| root == "/" || path.strip_prefix(root.as_str()).is_some_and(|s| s.starts_with('/')))
            .max_by_key(|(root, _, _)| root.len()).map(|(_, kind, _)| kind);
        if !matches!(kind, Some("exfat")) { return Err(50); }
    }
    let (requested, mode) = places::mode_of_new(&path, requested, inherited);
    match places::make(&path, mode) {
        Ok(()) => {
            // The account of installations gets what root closes.
            if let Some(mode) = requested.filter(|&mode| mode != 0xfff && crate::task::scheduler::current_thread_is_root()) {
                if vfs::windows_shared::protect(&path, 0, mode).is_err() {
                    crate::serial_println!("wxe: {} keeps its owner", path);
                }
            }
            Ok(1)
        }
        Err(FsError::AlreadyExists) => Err(183),
        Err(FsError::NotFound | FsError::NotADirectory) => Err(3),
        Err(FsError::NoSpace) => Err(112),
        Err(_) => Err(refused()),
    }
}

pub(super) fn temp_path(capacity: u32, out: u64) -> Result<u64, u32> {
    let pd = current_process_pd().ok_or(87u32)?;
    let path = crate::task::loader::windows_temp::directory(|key| crt::environment_value(pd, key));
    let units = path.encode_utf16().count();
    let fits = capacity as usize > units;
    // Windows fills the rest of the buffer with zeros, and programs append a
    // name without its end. A path that does not fit leaves an empty string.
    let room = if fits { capacity.min(32767) } else { capacity.min(1) } as usize;
    let text = path.encode_utf16().take(if fits { units } else { 0 }).chain(core::iter::repeat(0)).take(room);
    let bytes: Vec<u8> = text.flat_map(u16::to_le_bytes).collect();
    if room != 0 && !helpers::copy_to_user_bytes(out, &bytes, bytes.len()) {
        return Err(87);
    }
    Ok(units as u64 + u64::from(!fits))
}

pub(super) fn temp_file(dir: u64, prefix: u64, unique: u32, out: u64) -> Result<u64, u32> {
    use core::sync::atomic::{AtomicU32, Ordering};
    static NEXT: AtomicU32 = AtomicU32::new(1);
    let dir = read_wxe_string(dir, true).ok_or(87u32)?;
    let dir = dir.trim_end_matches(['/', '\\']);
    // A caller can omit the stem and request a numeric temporary name.
    // Keep rejecting unreadable non-null pointers.
    let prefix: String = if prefix == 0 {
        String::new()
    } else {
        read_wxe_string(prefix, true).ok_or(87u32)?.chars().take(3).collect()
    };
    if prefix.contains(['/', '\\', ':']) || dir.is_empty() {
        return Err(123);
    }
    for _ in 0..256 {
        let n = if unique == 0 { NEXT.fetch_add(1, Ordering::Relaxed) & 0xffff } else { unique };
        if n == 0 {
            continue;
        }
        let path = alloc::format!("{}\\{}{:04X}.tmp", dir, prefix, n & 0xffff);
        let len = path.encode_utf16().count();
        if len >= 260 || !helpers::is_user_range_writable(out, 2 * (len as u64 + 1)) {
            return Err(87);
        }
        // A caller-supplied number requests only a name. With zero, create
        // and close a new file without truncating an existing entry.
        if unique == 0 {
            edit_path(&path, true)?;
            match open_wxe_file_handle(&path, GENERIC_WRITE, CREATE_NEW, 0, false) {
                Ok((fd, _)) => { sharing::close(fd as u32); }
                Err(STATUS_OBJECT_NAME_COLLISION) => continue,
                Err(STATUS_OBJECT_NAME_NOT_FOUND | STATUS_OBJECT_PATH_NOT_FOUND) => return Err(3),
                Err(_) => return Err(5),
            }
        }
        if crt::write_user_wide(out, &path, 260) != len {
            return Err(87);
        }
        return Ok(n as u64);
    }
    Err(80)
}

pub(super) fn file_error(error: crate::fs::vfs::FsError) -> u32 {
    use crate::fs::vfs::FsError;
    match error {
        FsError::NotFound => 2,
        FsError::AlreadyExists => 183,
        FsError::DirectoryNotEmpty => 145,
        FsError::NoSpace => 112,
        _ => 5,
    }
}

fn existing_file(ptr: u64) -> Result<String, u32> {
    checked_file(ptr, false)
}

fn checked_file(ptr: u64, unlink: bool) -> Result<String, u32> {
    let path = edit_path(&read_wxe_string(ptr, true).ok_or(87u32)?, false)?;
    if unlink && crate::fs::vfs::lstat(&path).map_err(file_error)?.is_symlink { return Ok(path); }
    plain_file(&path)?;
    Ok(path)
}

/// Neither a folder nor a link, and not read-only.
pub(super) fn plain_file(path: &str) -> Result<(), u32> {
    let st = crate::fs::vfs::lstat(path).map_err(file_error)?;
    if st.file_type != crate::fs::file::FileType::Regular || st.is_symlink || read_only(st.mode) || st.dos_attrs & 1 != 0 {
        return Err(5);
    }
    Ok(())
}

/// RemoveDirectoryW only operates on empty directories on the WXE drive.
/// The backing filesystem enforces emptiness during deletion, including
/// when another thread has created an entry after the type check.
pub(super) fn remove_directory(ptr: u64) -> Result<u64, u32> {
    use crate::fs::{file::FileType, vfs::{self, FsError}};
    let name = read_wxe_string(ptr, true).ok_or(87u32)?;
    if name.is_empty() {
        return Err(3);
    }
    let path = valid_path(&name)?;
    let setup = vfs::protected::setup_adds(&path);
    if !setup {
        may_edit(&path, false)?;
    }
    let mut buf = [0u8; 512];
    let len = crate::task::scheduler::current_thread_cwd(&mut buf);
    if path.as_bytes().eq_ignore_ascii_case(&buf[..len]) {
        return Err(16); // ERROR_CURRENT_DIRECTORY
    }
    let removal_error = |e| match e {
        FsError::NotFound => 3,
        FsError::NotADirectory => 267,
        _ => file_error(e),
    };
    if setup {
        return vfs::windows_shared::setup_folder(&path, vfs::windows_shared::SetupFolder::Remove)
            .map(|_| 1).map_err(removal_error);
    }
    let stat = vfs::stat(&path).map_err(removal_error)?;
    if stat.is_symlink {
        return Err(5);
    }
    if stat.file_type != FileType::Directory {
        return Err(267);
    }
    vfs::delete(&path).map_err(removal_error)?;
    Ok(1)
}

pub(super) fn delete_file(ptr: u64) -> Result<u64, u32> {
    let path = checked_file(ptr, true)?;
    let _delete = sharing::Reservation::deletion(&path)?;
    crate::fs::vfs::shm::unlink(&path).map_err(file_error)?;
    Ok(1)
}

/// Move a directory with its contents. Windows refuses to replace anything
/// and to move a directory with open files below it.
fn move_directory(old: &str, dst: u64) -> Result<u64, u32> {
    use crate::fs::vfs::{self, FsError};
    let new = edit_path(&read_wxe_string(dst, true).ok_or(87u32)?, true)?;
    if old == new {
        return Ok(1);
    }
    let inside = new.get(..old.len()).is_some_and(|p| p.eq_ignore_ascii_case(old));
    if inside && new.as_bytes().get(old.len()) == Some(&b'/') {
        return Err(5);
    }
    match vfs::lstat(&new) {
        // Another spelling of the same name is a rename, not a conflict.
        Ok(_) if !new.eq_ignore_ascii_case(old) => return Err(183),
        Ok(_) | Err(FsError::NotFound) => {}
        Err(e) => return Err(file_error(e)),
    }
    if sharing::open_below(old) {
        return Err(5);
    }
    vfs::rename(old, &new).map_err(file_error)?;
    Ok(1)
}

/// Only what an installation or root owns, see `vfs::installed`. The start of
/// the system asks for this (`win32/pending_moves.c`).
const MOVE_INSTALLED: u32 = 0x100;

fn move_installed(src: u64, dst: u64, replace: bool) -> Result<u64, u32> {
    let old = edit_path(&read_wxe_string(src, true).ok_or(87u32)?, false)?;
    let new = edit_path(&read_wxe_string(dst, true).ok_or(87u32)?, true)?;
    if sharing::open_below(&old) {
        return Err(5);
    }
    let _source = sharing::Reservation::deletion(&old)?;
    let _target = sharing::Reservation::further_deletion(&new)?;
    crate::fs::vfs::installed::rename(&old, &new, replace).map_err(file_error)?;
    Ok(1)
}

/// MoveFileExW within the WXE drive. Reuse the same
/// permission checks and durable replacement path as ReplaceFileW.
///
/// 2 instead of 1: nothing has happened, the caller has to copy the file. An
/// approved installation takes over a file of the user like that. A renamed
/// one would still belong to the user, who could change what the installation
/// has already checked, also through a handle that is open.
pub(super) fn move_file(src: u64, dst: u64, flags: u32) -> Result<u64, u32> {
    use crate::fs::vfs::{self, FsError};
    if flags & !1 == MOVE_INSTALLED {
        return move_installed(src, dst, flags & 1 != 0);
    }
    if dst == 0 || flags & !0xb != 0 {
        return Err(50);
    }
    let old = edit_path(&read_wxe_string(src, true).ok_or(87u32)?, false)?;
    let st = vfs::lstat(&old).map_err(file_error)?;
    if st.file_type == crate::fs::file::FileType::Directory && !st.is_symlink {
        return move_directory(&old, dst);
    }
    let old = existing_file(src)?;
    let new = edit_path(&read_wxe_string(dst, true).ok_or(87u32)?, true)?;
    if old == new {
        return Ok(1);
    }
    // Another spelling of its own name is the file itself.
    let of_asker = !old.eq_ignore_ascii_case(&new) && st.uid >= 1000 && st.uid == crate::task::scheduler::current_asker()
        && installer(crate::task::scheduler::current_thread_uid());
    match vfs::stat(&new) {
        Ok(_) if flags & 1 == 0 => return Err(183),
        Ok(_) | Err(FsError::NotFound) if of_asker => return Ok(2),
        Ok(_) => return replace_file(dst, src, 0, (flags >> 3) & 1),
        Err(FsError::NotFound) => {}
        Err(e) => return Err(file_error(e)),
    }
    let _source = sharing::Reservation::deletion(&old)?;
    let _target = sharing::Reservation::further_deletion(&new)?;
    if flags & 8 != 0 {
        sync_path(&old)?;
    }
    vfs::shm::rename(&old, &new).map_err(file_error)?;
    sharing::renamed(&old, &new);
    Ok(1)
}

fn sync_path(path: &str) -> Result<(), u32> {
    use crate::fs::vfs;
    let fd = vfs::open(path, crate::fs::file::FileFlags::READ_ONLY).map_err(file_error)?;
    let result = vfs::fsync(fd);
    vfs::decref(fd);
    result.map_err(file_error)
}

/// ReplaceFileW. Without a backup, both regular files stay intact until the
/// filesystem performs its rename. Never delete the destination first.
/// With a backup, the replaced file takes that name before it is replaced.
pub(super) fn replace_file(dst: u64, src: u64, backup: u64, flags: u32) -> Result<u64, u32> {
    use crate::fs::vfs::{self, FsError};
    if flags & !7 != 0 {
        return Err(50);
    }
    let old = existing_file(dst)?;
    let new = existing_file(src)?;
    edit_path(&old, true)?;
    if old.eq_ignore_ascii_case(&new) {
        return Err(87);
    }
    let backup = if backup == 0 {
        None
    } else {
        let name = edit_path(&read_wxe_string(backup, true).ok_or(87u32)?, true)?;
        if name.eq_ignore_ascii_case(&old) || name.eq_ignore_ascii_case(&new) {
            return Err(87);
        }
        match vfs::lstat(&name) {
            Ok(_) => _ = existing_file(backup)?,
            Err(FsError::NotFound) => {}
            Err(e) => return Err(file_error(e)),
        }
        Some(name)
    };
    let _target = sharing::Reservation::deletion(&old)?;
    let _source = sharing::Reservation::further_deletion(&new)?;
    let _backup = backup.as_deref().map(sharing::Reservation::further_deletion).transpose()?;
    // REPLACEFILE_WRITE_THROUGH requests durable replacement data.
    if flags & 1 != 0 {
        sync_path(&new)?;
    }
    let Some(backup) = backup else {
        vfs::shm::rename(&new, &old).map_err(file_error)?;
        sharing::renamed(&new, &old);
        return Ok(1);
    };
    vfs::shm::rename(&old, &backup).map_err(|_| 1175u32)?; // ERROR_UNABLE_TO_REMOVE_REPLACED
    if vfs::rename(&new, &old).is_err() {
        // ERROR_UNABLE_TO_MOVE_REPLACEMENT: all names are as before.
        // ERROR_UNABLE_TO_MOVE_REPLACEMENT_2: the old file is the backup.
        return Err(if vfs::rename(&backup, &old).is_ok() { 1176 } else { 1177 });
    }
    Ok(1)
}

/// Same EOF and invalid-descriptor sentinels as sys_pipe_bytes_available.
/// Never fault on guest memory under the IPC lock.
pub(super) fn peek_pipe(handle: u64, dst: u64, size: u32) -> Option<u32> {
    use crate::{fs::fd_table::FdKind, ipc::anon_pipe, task::scheduler};
    let fd = map_fd_handle(handle)?;
    if dst == 0 || size == 0 {
        return Some(crate::syscall::handlers::sys_pipe_bytes_available(fd));
    }
    let FdKind::PipeRead { pipe_id } = scheduler::current_fd_get(fd)?.kind else {
        return None;
    };
    let limit = size.min(anon_pipe::capacity(pipe_id)?) as usize;
    let mut data = alloc::vec![0; limit];
    let (count, closed) = anon_pipe::peek(pipe_id, &mut data)?;
    if count == 0 {
        return Some(if closed { u32::MAX - 1 } else { 0 });
    }
    let n = limit.min(count);
    crate::syscall::handlers::helpers::copy_to_user_bytes(dst, &data[..n], n)
        .then_some(count as u32)
}

/// Resolve a mapped directory once for both the capacity and drive-type
/// calls. UNC shares without a WXE mapping must not fall through to C:.
fn volume(dir: u64, wide: bool) -> Result<(String, &'static str, u32), u32> {
    use crate::fs::vfs;
    let path = if dir == 0 {
        let mut buf = [0; 512];
        let n = crate::task::scheduler::current_thread_cwd(&mut buf);
        String::from(core::str::from_utf8(&buf[..n]).map_err(|_| 123u32)?)
    } else {
        let name = read_wxe_string(dir, wide).ok_or(87u32)?;
        if name.starts_with("\\\\") && !name.starts_with("\\\\?\\") {
            return Err(3);
        }
        dos_path_to_native(&name).ok_or(123u32)?
    };
    if vfs::stat(&path).map_err(file_error)?.file_type != crate::fs::file::FileType::Directory {
        return Err(267);
    }
    containing_mount(&path)
}

fn containing_mount(path: &str) -> Result<(String, &'static str, u32), u32> {
    crate::fs::vfs::list_mounts().into_iter()
        .filter(|(root, _, _)| root == "/" || path == root.as_str()
            || path.strip_prefix(root.as_str()).is_some_and(|s| s.starts_with('/')))
        .max_by_key(|(root, _, _)| root.len()).ok_or(3u32)
}

/// Synchronous IOCTL_STORAGE_QUERY_PROPERTY on a file's backing disk.
/// Unknown media must not be reported as SSDs.
pub(super) fn device_control(regs: &SyscallRegs, handle: u64, code: u32,
                            input: u64, len: u32) -> Result<u64, u32> {
    use crate::drivers::storage;
    let arg = |n| stack_arg(regs, n).ok_or(87u32);
    let (out, capacity, returned) = (arg(5)?, arg(6)? as u32, arg(7)?);
    if arg(8)? != 0 { return Err(50); } // no overlapped requests
    if returned == 0 || !write_user_u32(returned, 0) { return Err(87); }
    if code == 0x0009_00a8 { // FSCTL_GET_REPARSE_POINT
        let Some((_, target)) = link_info(handle) else {
            map_fd_handle(handle).and_then(regular_file).ok_or(6u32)?;
            return Err(4390); // ERROR_NOT_A_REPARSE_POINT
        };
        let data = reparse_data(&target).ok_or(4392u32)?; // ERROR_INVALID_REPARSE_DATA
        if (capacity as usize) < 28 { return Err(122); }
        let n = data.len().min(capacity as usize);
        if !helpers::copy_to_user_bytes(out, &data[..n], n) ||
            !write_user_u32(returned, n as u32) { return Err(998); }
        return if n < data.len() { Err(234) } else { Ok(1) };
    }
    let fd = map_fd_handle(handle).ok_or(6u32)?;
    let slot = regular_file(fd).ok_or(6u32)?;
    if code != 0x002d1400 { return Err(1); }
    if len < 12 || input == 0 { return Err(87); }
    let request = helpers::copy_user_bytes(input, 12, 12).ok_or(998u32)?;
    if request[..4] != 7u32.to_le_bytes() { return Err(50); }
    let exists = match &request[4..8] {
        [0,0,0,0] => false,
        [1,0,0,0] => true,
        _ => return Err(87),
    };
    if !exists && (capacity < 8 || out == 0) { return Err(122); }
    let path = crate::fs::vfs::get_fd_path(slot).map_err(file_error)?;
    let (_, kind, device) = containing_mount(&path)?;
    if !matches!(kind, "exfat" | "fat16" | "ntfs") { return Err(50); }
    let penalty = u8::try_from(device).ok().and_then(storage::blockdev::get_device)
        .and_then(|dev| storage::seek_penalty(dev.disk_id)).ok_or(50u32)?;
    if exists { return Ok(1); }
    let mut descriptor = [0u8; 12];
    descriptor[0] = 12; // Version
    descriptor[4] = 12; // Size
    descriptor[8] = penalty as u8;
    let n = if capacity < 12 { 8 } else { 12 };
    if !helpers::copy_to_user_bytes(out, &descriptor[..n], n) ||
        !write_user_u32(returned, n as u32) { return Err(998); }
    Ok(1)
}

pub(super) fn drive_type(dir: u64, wide: bool) -> u64 {
    use crate::drivers::storage::blockdev;
    let (_, kind, device) = match volume(dir, wide) {
        Ok(mount) => mount,
        Err(2 | 3 | 123 | 267) => return 1, // DRIVE_NO_ROOT_DIR
        Err(_) => return 0,
    };
    match kind {
        "smb" => 4, // DRIVE_REMOTE
        "iso9660" => 5, // DRIVE_CDROM
        "exfat" | "fat16" | "ntfs" => {
            match u8::try_from(device).ok().and_then(blockdev::get_device) {
                Some(dev) if blockdev::is_removable(dev.disk_id) => 2,
                Some(_) => 3,
                None => 0,
            }
        }
        _ => 0, // A virtual filesystem need not have a known medium.
    }
}

/// Win64 GetVolumeInformationW. Lengths count UTF-16 units including the NUL.
pub(super) fn volume_information(regs: &SyscallRegs, dir: u64, name: u64,
    name_len: u32, serial: u64) -> Result<u64, u32> {
    let max_component = stack_arg(regs, 5).ok_or(87u32)?;
    let flags = stack_arg(regs, 6).ok_or(87u32)?;
    let fs = stack_arg(regs, 7).ok_or(87u32)?;
    let fs_len = stack_arg(regs, 8).ok_or(87u32)? as u32;
    let (root, kind, _) = volume(dir, true)?;
    if kind != "exfat" { return Err(50); }
    let (id, label) = crate::fs::vfs::ofd::exfat_volume(&root, name != 0).map_err(file_error)?;
    let format = "exFAT".encode_utf16().collect::<Vec<_>>();
    if (name != 0 && name_len as usize <= label.len()) ||
       (fs != 0 && fs_len as usize <= format.len()) {
        return Err(234); // ERROR_MORE_DATA
    }
    for (ptr, text) in [(name, label), (fs, format)] {
        if ptr == 0 { continue; }
        let data: Vec<u8> = text.into_iter().chain(core::iter::once(0))
            .flat_map(u16::to_le_bytes).collect();
        if !helpers::copy_to_user_bytes(ptr, &data, data.len()) { return Err(998); }
    }
    // Case-preserved names and Unicode on disk. No hard links or NTFS ACLs.
    for (ptr, value) in [(serial, id), (max_component, 255), (flags, 0x2 | 0x4)] {
        if ptr != 0 && !write_user_u32(ptr, value) { return Err(998); }
    }
    Ok(1)
}

/// GetDiskFreeSpaceA/W report cluster counts, unlike GetDiskFreeSpaceExW.
pub(super) fn disk_clusters(dir: u64, wide: bool, outputs: [u64; 4]) -> Result<u64, u32> {
    use crate::fs::vfs;
    let (root, _, _) = volume(dir, wide)?;
    let (sector, cluster) = vfs::allocation_geometry(&root).ok_or(50u32)?;
    if sector == 0 || cluster == 0 || cluster % sector != 0 {
        return Err(13);
    }
    let st = vfs::statfs(&root).ok_or(21u32)?;
    let count = |bytes: u64| (bytes / cluster as u64).min(u32::MAX as u64) as u32;
    let values = [cluster / sector, sector, count(st.free_bytes), count(st.total_bytes)];
    for (ptr, val) in outputs.into_iter().zip(values) {
        if ptr != 0 && !write_user_u32(ptr, val) {
            return Err(87);
        }
    }
    Ok(1)
}

/// anyOS has no per-user disk quota.
pub(super) fn disk_space(dir: u64, available: u64, total: u64, free: u64) -> Result<u64, u32> {
    let mount = volume(dir, true)?;
    use crate::fs::vfs;
    let st = vfs::statfs(&mount.0).ok_or(21u32)?;
    for (ptr, val) in [(available, st.free_bytes), (total, st.total_bytes), (free, st.free_bytes)] {
        if ptr != 0 && !write_user_u64(ptr, val) {
            return Err(87);
        }
    }
    Ok(1)
}
