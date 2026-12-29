//! Text and file lists between USER32 and the clipboard of anyOS. The kernel keeps no copy.
use super::*;
use crate::task::restriction::{JOB_READ_CLIPBOARD, JOB_WRITE_CLIPBOARD};
use libwxeui::clipboard::{Transfer, READ, READ_FILES, TEXT_BYTES, WRITE, WRITE_FILES};

const ACCESS_DENIED: u32 = 5;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const TIMEOUT: u32 = 1460;

/// Runs the host once. It speaks to the desktop with the rights of the user.
fn carry(direction: u32, text: &[u8]) -> Result<Vec<u8>, u32> {
    let owner = scheduler::current_tid();
    let size = core::mem::size_of::<Transfer>();
    let region = shm::create(size, owner).ok_or(NOT_ENOUGH_MEMORY)?;
    let address = shm::map_into_current(region);
    if address == 0 {
        shm::destroy(region, owner);
        return Err(NOT_ENOUGH_MEMORY);
    }
    let result = (|| {
        let transfer = unsafe { &*(address as *const Transfer) };
        if !transfer.set(text) {
            return Err(NOT_ENOUGH_MEMORY);
        }
        let args = alloc::format!("wxeui clipboard {region} {owner} {direction}");
        let host = crate::task::loader::load_and_run_with_args("/System/bin/wxeui", "wxeui", &args)
            .map_err(|_| NOT_ENOUGH_MEMORY)?;
        for _ in 0..3000 {
            if scheduler::try_waitpid(host) != u32::MAX - 1 {
                if !helpers::is_user_range_accessible(address, size as u64)
                    || transfer.done.load(Ordering::Acquire) != 1
                {
                    return Err(ACCESS_DENIED);
                }
                let mut buf = alloc::vec![0; TEXT_BYTES];
                return transfer.get(&mut buf).map(<[u8]>::to_vec).ok_or(INVALID_PARAMETER);
            }
            crate::syscall::handlers::sys_sleep(1);
        }
        Err(TIMEOUT)
    })();
    shm::unmap_from_current(region);
    shm::destroy(region, owner);
    result
}

// No relative paths, other drives, device prefixes or implicit changes of
// directory. Never return only the representable subset of a selection.
fn native_file(name: &str) -> Option<String> {
    let drive = name.get(..3)?;
    if !drive.eq_ignore_ascii_case("C:\\") || files::forbidden_name(name)
        || name[3..].split('\\').any(|part| part.is_empty() || part.ends_with(['.', ' '])
            || part.contains(['/', ':']))
    {
        return None;
    }
    let path = dos_path_to_native(name)?;
    let relative = path.strip_prefix(WXE_DRIVE_C_ROOT)?.strip_prefix('/')?;
    if relative.is_empty() || !relative.chars().eq(name[3..].chars().map(|c| if c == '\\' { '/' } else { c })) {
        return None;
    }
    Some(path)
}

fn map_files(input: &str, to_native: bool) -> Result<String, u32> {
    let mut out = String::new();
    for item in input.strip_suffix('\0').ok_or(INVALID_PARAMETER)?.split('\0') {
        let path = if to_native {
            native_file(item).ok_or(INVALID_PARAMETER)?
        } else {
            let dos = crt::native_to_dos_path(item);
            if native_file(&dos).as_deref() != Some(item) {
                return Err(INVALID_PARAMETER);
            }
            dos
        };
        if out.len() + path.len() + 1 > TEXT_BYTES {
            return Err(NOT_ENOUGH_MEMORY);
        }
        out.push_str(&path);
        out.push('\0');
    }
    Ok(out)
}

/// READ: buffer and its size in UTF-16 units. Returns the units of the text.
fn read(direction: u32, ptr: u64, capacity: usize) -> Result<u64, u32> {
    if restrict::job_forbids(JOB_READ_CLIPBOARD) {
        return Err(ACCESS_DENIED);
    }
    let bytes = carry(direction, &[])?;
    let text = if direction == READ_FILES {
        let paths = core::str::from_utf8(&bytes).map_err(|_| INVALID_PARAMETER)?;
        alloc::borrow::Cow::Owned(map_files(paths, false)?)
    } else {
        String::from_utf8_lossy(&bytes)
    };
    let mut out = Vec::with_capacity(bytes.len() * 2);
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    if out.len() / 2 > capacity {
        return Err(NOT_ENOUGH_MEMORY);
    }
    if !out.is_empty() && !helpers::copy_to_user_bytes(ptr, &out, out.len()) {
        return Err(INVALID_PARAMETER);
    }
    Ok(out.len() as u64 / 2)
}

/// WRITE: text and its size in UTF-16 units. Returns the sequence number that
/// belongs to this text, or zero when another program was faster.
fn write(direction: u32, ptr: u64, units: usize) -> Result<u64, u32> {
    if restrict::job_forbids(JOB_WRITE_CLIPBOARD) {
        return Err(ACCESS_DENIED);
    }
    if units == 0 || units > TEXT_BYTES {
        return Err(NOT_ENOUGH_MEMORY);
    }
    let bytes = helpers::copy_user_bytes(ptr, units * 2, TEXT_BYTES * 2).ok_or(INVALID_PARAMETER)?;
    let wide: Vec<u16> = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
    let text = if direction == WRITE_FILES {
        map_files(&String::from_utf16(&wide).map_err(|_| INVALID_PARAMETER)?, true)?
    } else {
        String::from_utf16_lossy(&wide)
    };
    let session = crate::syscall::handlers::sys_desktop_session(0);
    let sequence = || crate::syscall::handlers::desktop_clipboard_sequence(session);
    let before = sequence();
    if before == 0 {
        return Err(ACCESS_DENIED);
    }
    carry(direction, text.as_bytes())?;
    // The desktop takes the text over on its own time.
    for _ in 0..500 {
        let now = sequence();
        if now != before {
            return Ok(if now == before.wrapping_add(1).max(1) { now as u64 } else { 0 });
        }
        crate::syscall::handlers::sys_sleep(1);
    }
    Err(TIMEOUT)
}

pub(super) fn dispatch(regs: &SyscallRegs) -> u64 {
    let count = regs.r8 as u32 as usize;
    match regs.r10 as u32 {
        op @ (READ | READ_FILES) => read(op, regs.rdx, count),
        op @ (WRITE | WRITE_FILES) => write(op, regs.rdx, count),
        _ => Err(INVALID_PARAMETER),
    }
    .unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        0
    })
}
