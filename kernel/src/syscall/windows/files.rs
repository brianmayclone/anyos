//! Win32 text and synchronous file helpers. Preserve explicit lengths and
//! validate the complete destination before copying. Query calls with zero
//! capacity return the required element count without writing any output.
use super::*;
use crate::syscall::handlers::{self, helpers};

const MAX_CONVERSION: usize = 1 << 20;
const FIND_HANDLE: u64 = 0x1_0000_0000;

fn file_position(handle: u64) -> Option<(u32, u64, u64)> {
    let fd = map_fd_handle(handle)?;
    let crate::fs::fd_table::FdKind::File { global_id } =
        crate::task::scheduler::current_fd_get(fd)?.kind
    else {
        return None;
    };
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
