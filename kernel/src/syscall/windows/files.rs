//! Win32 text and synchronous file helpers. Preserve explicit lengths and
//! validate the complete destination before copying. Query calls with zero
//! capacity return the required element count without writing any output.
use super::*;
use crate::syscall::handlers::{self, helpers};

const MAX_CONVERSION: usize = 1 << 20;
const FIND_HANDLE: u64 = 0x1_0000_0000;

pub(super) const CRT_OPEN_HANDLE: u32 = 0x0241;
const CRT_CLOSE: u32 = 0x0242;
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
        CRT_CLOSE => Some(handlers::sys_close(fd) as u64),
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
    let pos = crate::fs::vfs::lseek(global_id, distance, whence).ok()?;
    if extended {
        return Some((output == 0 || write_user_u64(output, pos)) as u64);
    }
    if output != 0 && !write_user_u32(output, (pos >> 32) as u32) {
        return None;
    }
    Some(pos as u32 as u64)
}

pub(super) fn set_end(handle: u64) -> Option<u64> {
    let (fd, _, pos) = file_position(handle)?;
    Some((handlers::sys_ftruncate(fd, u32::try_from(pos).ok()?) == 0) as u64)
}

/// Exact-name FindFirstFileW. Use independent search handles, so FindClose
/// can never close an unrelated file descriptor in the process.
pub(super) fn find_first(ptr: u64, out: u64) -> Option<u64> {
    let name = read_wxe_string(ptr, true)?;
    if name.contains(['*', '?']) {
        return None;
    }
    let native = dos_path_to_native(&name)?;
    let stat = crate::fs::vfs::stat(&native).ok()?;
    let title = native.rsplit('/').next()?;
    if title.encode_utf16().count() >= 260 {
        return None;
    }
    let mut data = [0u8; 592]; // WIN32_FIND_DATAW
    let mut attrs = if stat.file_type == crate::fs::file::FileType::Directory {
        FILE_ATTRIBUTE_DIRECTORY
    } else {
        FILE_ATTRIBUTE_NORMAL
    };
    if stat.mode & 0o222 == 0 {
        attrs |= FILE_ATTRIBUTE_READONLY;
    }
    data[0..4].copy_from_slice(&attrs.to_le_bytes());
    if stat.mtime != 0 {
        let ticks = (stat.mtime as u64 + UNIX_TO_WINDOWS_EPOCH_SECS) * WINDOWS_TICK_HZ;
        data[20..28].copy_from_slice(&ticks.to_le_bytes());
    }
    data[28..32].copy_from_slice(&((stat.size >> 32) as u32).to_le_bytes());
    data[32..36].copy_from_slice(&(stat.size as u32).to_le_bytes());
    for (dst, src) in data[44..564].chunks_exact_mut(2).zip(title.encode_utf16()) {
        dst.copy_from_slice(&src.to_le_bytes());
    }
    if !helpers::copy_to_user_bytes(out, &data, data.len()) {
        return None;
    }
    let pd = current_process_pd()?;
    let mut table = WXE_PROCESSES.lock();
    let slots = &mut table.iter_mut().find(|p| p.pd == pd)?.find_slots;
    let bit = slots.trailing_ones();
    *slots |= 1u64.checked_shl(bit)?;
    Some(FIND_HANDLE + bit as u64)
}

pub(super) fn find_close(handle: u64) -> Option<u64> {
    let bit = u32::try_from(handle.checked_sub(FIND_HANDLE)?).ok()?;
    let mask = 1u64.checked_shl(bit)?;
    let pd = current_process_pd()?;
    let mut table = WXE_PROCESSES.lock();
    let slots = &mut table.iter_mut().find(|p| p.pd == pd)?.find_slots;
    let valid = *slots & mask != 0;
    *slots &= !mask;
    Some(valid as u64)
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

pub(super) fn convert(regs: &SyscallRegs, to_wide: bool) -> Option<u64> {
    let cp = regs.r10 as u32;
    let flags = regs.rdx as u32;
    let data = input(regs.r8, regs.r9 as i32, !to_wide)?;
    let dst = stack_arg(regs, 5)?;
    let cap = usize::try_from(stack_arg(regs, 6)? as i32).ok()?;
    let out = if to_wide {
        let text = codepage::decode(cp, &data, flags & 8 != 0)?;
        text.encode_utf16().flat_map(u16::to_le_bytes).collect()
    } else {
        let default = stack_arg(regs, 7)?;
        let used = stack_arg(regs, 8)?;
        if cp == 65001 && (default != 0 || used != 0) {
            return None;
        }
        let fallback = if default == 0 {
            b'?'
        } else {
            helpers::copy_user_bytes(default, 1, 1)?[0]
        };
        let units: Vec<_> = data
            .chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        let (bytes, replaced) = codepage::encode(cp, &units, flags & 0x80 != 0, fallback)?;
        if used != 0 && !write_user_u32(used, replaced as u32) {
            return None;
        }
        bytes
    };
    let count = out.len() / (1 + to_wide as usize);
    if cap != 0 && (count > cap || !helpers::copy_to_user_bytes(dst, &out, 2 * MAX_CONVERSION)) {
        return None;
    }
    Some(count as u64)
}

// MSVCRT's _[w]finddata64_t has a different layout from WIN32_FIND_DATA.
// Its end-of-search status is -1, whereas FindNextFile returns FALSE.
pub(super) const CRT_FIND_FIRST: u32 = 0x0268;
const CRT_FIND_FIRST_W: u32 = 0x0269;
const CRT_FIND_NEXT_W: u32 = 0x026b;
pub(super) const CRT_FIND_CLOSE: u32 = 0x026c;
const CRT_HANDLE: u64 = 0x3_0000_0000;
pub(super) type CrtSearch = alloc::vec::IntoIter<crate::fs::file::DirEntry>;

fn matches_name(pattern: &str, name: &str) -> bool {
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

fn write_crt_entry(entry: &crate::fs::file::DirEntry, out: u64, wide: bool) -> Option<()> {
    let mut buf = [0u8; 560];
    if entry.file_type == crate::fs::file::FileType::Directory {
        buf[0] = FILE_ATTRIBUTE_DIRECTORY as u8;
    }
    if entry.mode & 0o222 == 0 {
        buf[0] |= FILE_ATTRIBUTE_READONLY as u8;
    }
    buf[8..32].fill(0xff); // directory entries do not carry timestamps
    buf[32..40].copy_from_slice(&entry.size.to_le_bytes());
    let size = if wide {
        for (pair, unit) in buf[40..558]
            .chunks_exact_mut(2)
            .zip(entry.name.encode_utf16())
        {
            pair.copy_from_slice(&unit.to_le_bytes());
        }
        560
    } else {
        let len = entry.name.len().min(259);
        buf[40..40 + len].copy_from_slice(&entry.name.as_bytes()[..len]);
        304
    };
    helpers::copy_to_user_bytes(out, &buf[..size], size).then_some(())
}

pub(super) fn crt_find(op: u32, arg: u64, out: u64) -> Option<u64> {
    let pd = current_process_pd()?;
    let wide = matches!(op, CRT_FIND_FIRST_W | CRT_FIND_NEXT_W);
    if op == CRT_FIND_FIRST || op == CRT_FIND_FIRST_W {
        let path = dos_path_to_native(&read_wxe_string(arg, wide)?)?;
        let (dir, pattern) = path.rsplit_once('/')?;
        let dir = if dir.is_empty() { "/" } else { dir };
        let (uid, gid, mode) = crate::fs::vfs::get_permissions(dir).ok()?;
        if !crate::fs::permissions::check_permission(
            uid,
            gid,
            mode,
            crate::fs::permissions::PERM_READ,
        ) {
            return None;
        }
        let mut entries = crate::fs::vfs::read_dir(dir).ok()?;
        entries.retain(|entry| matches_name(pattern, &entry.name));
        if entries.len() > 4096 {
            return None;
        }
        entries.shrink_to_fit();
        let mut search = entries.into_iter();
        write_crt_entry(&search.next()?, out, wide)?;
        let mut table = WXE_PROCESSES.lock();
        let slots = &mut table.iter_mut().find(|p| p.pd == pd)?.crt_searches;
        let i = slots
            .iter()
            .position(Option::is_none)
            .unwrap_or(slots.len());
        if i >= 32 {
            return None;
        }
        if i == slots.len() {
            slots.push(None);
        }
        slots[i] = Some(search);
        return Some(CRT_HANDLE + i as u64);
    }
    let i = arg.checked_sub(CRT_HANDLE)? as usize;
    let mut table = WXE_PROCESSES.lock();
    let slot = table
        .iter_mut()
        .find(|p| p.pd == pd)?
        .crt_searches
        .get_mut(i)?;
    if op == CRT_FIND_CLOSE {
        let search = slot.take()?;
        drop(table);
        drop(search);
    } else {
        let entry = slot.as_mut()?.next()?;
        drop(table);
        write_crt_entry(&entry, out, wide)?;
    }
    Some(0)
}
