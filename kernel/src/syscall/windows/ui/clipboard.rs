//! Text and file lists between USER32 and the clipboard of anyOS. The kernel keeps no copy.
use super::*;
use crate::task::restriction::{JOB_READ_CLIPBOARD, JOB_WRITE_CLIPBOARD};
use libwxeui::clipboard::{Transfer, FILE_BYTES, READ, READ_FILES, TEXT_BYTES, WRITE, WRITE_FILES};

const ACCESS_DENIED: u32 = 5;
const NOT_ENOUGH_MEMORY: u32 = 8;
const INVALID_PARAMETER: u32 = 87;
const BUSY: u32 = 170;
const TIMEOUT: u32 = 1460;

// One in-flight transfer per desktop generation. A dying session cannot
// block a new login, but even overlapping generations have a fixed bound.
static OWNERS: Spinlock<[(u32, u32); 4]> = Spinlock::new([(0, 0); 4]);

fn claim(session: u32, tid: u32) -> Result<(), u32> {
    if session == 0 || tid == 0 {
        return Err(ACCESS_DENIED);
    }
    // Give an existing transfer time to start its host and to publish
    // the desktop sequence. Contenders hold neither a slot nor a buffer.
    for attempt in 0..=400 {
        if attempt != 0 {
            crate::syscall::handlers::sys_sleep(10);
        }
        let mut owners = OWNERS.lock();
        if crate::syscall::handlers::desktop_clipboard_sequence(session) == 0 {
            return Err(ACCESS_DENIED);
        }
        if !owners.iter().any(|&(s, _)| s == session) {
            if let Some(slot) = owners.iter_mut().find(|(_, t)| *t == 0) {
                *slot = (session, tid);
                return Ok(());
            }
        }
    }
    Err(BUSY)
}

// Also called on forced exit, when the syscall frame may never unwind.
pub(crate) fn forget(tid: u32) {
    if let Some(slot) = OWNERS.lock().iter_mut().find(|(_, t)| *t == tid) {
        *slot = (0, 0);
    }
}

fn buffer(size: usize) -> Result<Vec<u8>, u32> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(size).map_err(|_| NOT_ENOUGH_MEMORY)?;
    Ok(bytes)
}

/// Runs the host once. It speaks to the desktop with the rights of the user.
fn carry(direction: u32, text: String) -> Result<Vec<u8>, u32> {
    match direction {
        READ | WRITE => exchange::<TEXT_BYTES>(direction, text),
        READ_FILES | WRITE_FILES => exchange::<FILE_BYTES>(direction, text),
        _ => Err(INVALID_PARAMETER),
    }
}

fn exchange<const N: usize>(direction: u32, text: String) -> Result<Vec<u8>, u32> {
    if text.len() > N {
        return Err(NOT_ENOUGH_MEMORY);
    }
    let owner = scheduler::current_tid();
    let size = core::mem::size_of::<Transfer<N>>();
    let region = shm::create(size, owner).ok_or(NOT_ENOUGH_MEMORY)?;
    let address = shm::map_into_current(region);
    if address == 0 {
        shm::destroy(region, owner);
        return Err(NOT_ENOUGH_MEMORY);
    }
    let result = (|| {
        let transfer = unsafe { &*(address as *const Transfer<N>) };
        if !transfer.set(text.as_bytes()) {
            return Err(NOT_ENOUGH_MEMORY);
        }
        drop(text);
        let args = alloc::format!("wxeui clipboard {region} {owner} {direction}");
        let host = crate::task::loader::load_and_run_with_args("/System/bin/wxeui", "wxeui", &args)
            .map_err(|_| NOT_ENOUGH_MEMORY)?;
        drop(args);
        for _ in 0..3000 {
            if scheduler::try_waitpid(host) != u32::MAX - 1 {
                if !helpers::is_user_range_accessible(address, size as u64)
                    || transfer.done.load(Ordering::Acquire) != 1
                {
                    return Err(ACCESS_DENIED);
                }
                // A write only needs the acknowledgement. Do not copy the
                // entire payload back to the kernel after publishing it.
                if matches!(direction, WRITE | WRITE_FILES) {
                    return Ok(Vec::new());
                }
                let bytes = transfer.bytes().ok_or(INVALID_PARAMETER)?;
                let mut out = buffer(bytes.len())?;
                out.extend(bytes);
                return Ok(out);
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
    dos_path_to_native(name)
}

fn map_files(input: &str, to_native: bool) -> Result<String, u32> {
    let mut out = String::new();
    out.try_reserve_exact(FILE_BYTES).map_err(|_| NOT_ENOUGH_MEMORY)?;
    for item in input.strip_suffix('\0').ok_or(INVALID_PARAMETER)?.split('\0') {
        let path = if to_native {
            native_file(item).ok_or(INVALID_PARAMETER)?
        } else {
            let dos = crt::native_to_dos_path(item);
            let mapped = native_file(&dos).ok_or(INVALID_PARAMETER)?;
            if !places::same_native_path(item, &mapped) {
                return Err(INVALID_PARAMETER);
            }
            dos
        };
        if out.len() + path.len() + 1 > FILE_BYTES {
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
    let bytes = carry(direction, String::new())?;
    let mapped;
    let input = if direction == READ_FILES {
        let paths = core::str::from_utf8(&bytes).map_err(|_| INVALID_PARAMETER)?;
        mapped = map_files(paths, false)?;
        mapped.as_bytes()
    } else {
        &bytes[..]
    };
    // Each input byte contributes at most one UTF-16 unit, including
    // replacements for invalid sequences. Avoid a second lossy string.
    let mut out = buffer(input.len() * 2)?;
    for chunk in input.utf8_chunks() {
        for unit in chunk.valid().encode_utf16() {
            out.extend_from_slice(&unit.to_le_bytes());
        }
        if !chunk.invalid().is_empty() {
            out.extend_from_slice(&(char::REPLACEMENT_CHARACTER as u16).to_le_bytes());
        }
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
fn write(session: u32, direction: u32, ptr: u64, units: usize) -> Result<u64, u32> {
    if restrict::job_forbids(JOB_WRITE_CLIPBOARD) {
        return Err(ACCESS_DENIED);
    }
    let limit = if direction == WRITE_FILES { FILE_BYTES } else { TEXT_BYTES };
    if units == 0 || units > limit {
        return Err(NOT_ENOUGH_MEMORY);
    }
    let mut bytes = buffer(units * 2)?;
    if !helpers::append_user_bytes(&mut bytes, ptr, units * 2) {
        return Err(INVALID_PARAMETER);
    }
    let chars = || {
        let wide = bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]]));
        char::decode_utf16(wide).map(|decoded| match decoded {
            Ok(ch) => Ok(ch),
            Err(_) if direction == WRITE_FILES => Err(INVALID_PARAMETER),
            Err(_) => Ok(char::REPLACEMENT_CHARACTER),
        })
    };
    let mut len = 0;
    for ch in chars() {
        len += ch?.len_utf8();
        if len > limit {
            return Err(NOT_ENOUGH_MEMORY);
        }
    }
    let mut text = String::new();
    text.try_reserve_exact(len).map_err(|_| NOT_ENOUGH_MEMORY)?;
    for ch in chars() {
        text.push(ch?);
    }
    drop(bytes);
    if direction == WRITE_FILES {
        text = map_files(&text, true)?;
    }
    let sequence = || crate::syscall::handlers::desktop_clipboard_sequence(session);
    let before = sequence();
    if before == 0 {
        return Err(ACCESS_DENIED);
    }
    carry(direction, text)?;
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

fn transfer(pd: u64, regs: &SyscallRegs) -> Result<u64, u32> {
    let session = crate::syscall::handlers::sys_desktop_session(0);
    if desktop(pd, |d| d.session) != Some(session) {
        return Err(ACCESS_DENIED);
    }
    let tid = scheduler::current_tid();
    claim(session, tid)?;
    let count = regs.r8 as u32 as usize;
    let result = match regs.r10 as u32 {
        op @ (READ | READ_FILES) => read(op, regs.rdx, count),
        op @ (WRITE | WRITE_FILES) => write(session, op, regs.rdx, count),
        _ => Err(INVALID_PARAMETER),
    };
    forget(tid);
    result
}

pub(super) fn dispatch(pd: u64, regs: &SyscallRegs) -> u64 {
    transfer(pd, regs).unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        0
    })
}
