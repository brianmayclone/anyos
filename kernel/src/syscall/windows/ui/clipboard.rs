//! Text between USER32 and the clipboard of anyOS. The kernel keeps no copy.
use super::*;
use crate::task::restriction::{JOB_READ_CLIPBOARD, JOB_WRITE_CLIPBOARD};
use libwxeui::clipboard::{Transfer, READ, TEXT_BYTES, WRITE};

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

/// READ: buffer and its size in UTF-16 units. Returns the units of the text.
fn read(ptr: u64, capacity: usize) -> Result<u64, u32> {
    if restrict::job_forbids(JOB_READ_CLIPBOARD) {
        return Err(ACCESS_DENIED);
    }
    let bytes = carry(READ, &[])?;
    let mut out = Vec::with_capacity(bytes.len() * 2);
    for unit in String::from_utf8_lossy(&bytes).encode_utf16() {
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
fn write(ptr: u64, units: usize) -> Result<u64, u32> {
    if restrict::job_forbids(JOB_WRITE_CLIPBOARD) {
        return Err(ACCESS_DENIED);
    }
    if units == 0 || units > TEXT_BYTES {
        return Err(NOT_ENOUGH_MEMORY);
    }
    let bytes = helpers::copy_user_bytes(ptr, units * 2, TEXT_BYTES * 2).ok_or(INVALID_PARAMETER)?;
    let text = String::from_utf16_lossy(
        &bytes.chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect::<Vec<u16>>());
    let session = crate::syscall::handlers::sys_desktop_session(0);
    let sequence = || crate::syscall::handlers::desktop_clipboard_sequence(session);
    let before = sequence();
    if before == 0 {
        return Err(ACCESS_DENIED);
    }
    carry(WRITE, text.as_bytes())?;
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
        READ => read(regs.rdx, count),
        WRITE => write(regs.rdx, count),
        _ => Err(INVALID_PARAMETER),
    }
    .unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        0
    })
}
