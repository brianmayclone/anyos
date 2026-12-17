//! USER32 registered clipboard format names. Share identifiers among WXE
//! processes of the same anyOS user, even before a window has been created.
//! The catalog holds no clipboard content or user pointers.
use super::*;
use alloc::sync::Arc;

const BASE: u32 = 0xc000;
const MAX_NAME: usize = 255;
const PER_USER: usize = 512;
const TOTAL: usize = 4096;

struct Format {
    uid: u16,
    name: Arc<str>,
    key: String,
}

static FORMATS: Spinlock<Vec<Format>> = Spinlock::new(Vec::new());

fn register_format(uid: u16, name: String) -> Result<u32, u32> {
    if name.is_empty() {
        return Err(87);
    }
    let key = name.to_lowercase();
    let name = Arc::from(name.as_str());
    let mut formats = FORMATS.lock();
    let mut index = 0;
    for entry in formats.iter().filter(|entry| entry.uid == uid) {
        if entry.key == key {
            return Ok(BASE + index as u32);
        }
        index += 1;
    }
    // Keep entries stable until reboot, with a bounded per-user budget.
    if index >= PER_USER || formats.len() >= TOTAL || formats.try_reserve(1).is_err() {
        return Err(8); // ERROR_NOT_ENOUGH_MEMORY
    }
    formats.push(Format { uid, name, key });
    Ok(BASE + index as u32)
}

fn get_name(uid: u16, id: u32, dest: u64, capacity: i32) -> Result<u32, u32> {
    let index = id.checked_sub(BASE).ok_or(87u32)? as usize;
    if index >= PER_USER || dest == 0 || capacity < 1 {
        return Err(87);
    }
    let name = FORMATS
        .lock()
        .iter()
        .filter(|entry| entry.uid == uid)
        .nth(index)
        .map(|entry| entry.name.clone())
        .ok_or(87u32)?;
    // Drop the spinlock before accessing the caller's memory.
    let n = crt::write_user_wide(dest, &name, capacity as usize);
    if n == 0 && capacity > 1 {
        return Err(87);
    }
    Ok(n as u32)
}

pub(super) fn dispatch(nr: u32, regs: &SyscallRegs) -> u64 {
    let uid = scheduler::current_thread_uid();
    let result = if nr == REGISTER_CLIPBOARD_FORMAT_W {
        read_user_utf16_z(regs.r10, MAX_NAME + 1)
            .ok_or(87u32)
            .and_then(|name| register_format(uid, name))
    } else {
        get_name(uid, regs.r10 as u32, regs.rdx, regs.r8 as i32)
    };
    result.unwrap_or_else(|error| {
        write_user_u32(current_process_teb_base() + 0x68, error);
        0
    }) as u64
}
