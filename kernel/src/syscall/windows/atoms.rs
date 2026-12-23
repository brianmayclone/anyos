//! Global Win32 atoms are shared by PE processes of one anyOS user.
//! Window messages and clipboard formats have independent lifetimes.
use super::*;
use alloc::sync::Arc;

const BASE: u16 = 0xc000;
const MAX_NAME: usize = 255;
const USER_LIMIT: usize = 1024;
const TOTAL_LIMIT: usize = 4096;
const INVALID: u32 = 87;
const NOT_FOUND: u32 = 2;
const NO_MEMORY: u32 = 8;

struct Atom {
    uid: u16,
    id: u16,
    name: Arc<str>,
    key: String,
    refs: u32,
}

static TABLE: Spinlock<Vec<Atom>> = Spinlock::new(Vec::new());

fn integer(number: u64) -> Result<u32, u32> {
    if (1..BASE as u64).contains(&number) {
        Ok(number as u32)
    } else {
        Err(INVALID)
    }
}

fn lookup(uid: u16, ptr: u64, add: bool) -> Result<u32, u32> {
    if ptr <= u16::MAX as u64 {
        return integer(ptr);
    }
    let name = read_user_utf16_z(ptr, MAX_NAME + 1).ok_or(INVALID)?;
    if name.is_empty() {
        return Err(INVALID);
    }
    if let Some(digits) = name.strip_prefix('#') {
        if !digits.is_empty() && digits.bytes().all(|c| c.is_ascii_digit()) {
            return integer(digits.parse().map_err(|_| INVALID)?);
        }
    }
    let key = name.to_lowercase();
    let mut table = TABLE.lock();
    let mut used = [0u64; USER_LIMIT / 64];
    for atom in table.iter_mut().filter(|a| a.uid == uid) {
        if atom.key == key {
            if add {
                atom.refs = atom.refs.checked_add(1).ok_or(NO_MEMORY)?;
            }
            return Ok(atom.id as u32);
        }
        let i = (atom.id - BASE) as usize;
        used[i / 64] |= 1u64 << (i % 64);
    }
    if !add {
        return Err(NOT_FOUND);
    }
    let block = used.iter().position(|v| *v != u64::MAX).ok_or(NO_MEMORY)?;
    let id = BASE + (block * 64 + used[block].trailing_ones() as usize) as u16;
    if table.len() == TOTAL_LIMIT || table.try_reserve(1).is_err() {
        return Err(NO_MEMORY);
    }
    table.push(Atom {
        uid,
        id,
        key,
        name: Arc::from(name),
        refs: 1,
    });
    Ok(id as u32)
}

fn remove(uid: u16, id: u16) -> Result<u32, u32> {
    if id < BASE {
        return integer(id as u64).map(|_| 0);
    }
    let mut table = TABLE.lock();
    let i = table
        .iter()
        .position(|a| a.uid == uid && a.id == id)
        .ok_or(INVALID)?;
    table[i].refs -= 1;
    if table[i].refs == 0 {
        table.swap_remove(i);
    }
    Ok(0)
}

fn name(uid: u16, id: u16, dest: u64, capacity: i32) -> Result<u32, u32> {
    if id == 0 || dest == 0 || capacity < 1 {
        return Err(INVALID);
    }
    let text: Arc<str> = if id < BASE {
        Arc::from(alloc::format!("#{id}"))
    } else {
        TABLE
            .lock()
            .iter()
            .find(|a| a.uid == uid && a.id == id)
            .map(|a| a.name.clone())
            .ok_or(INVALID)?
    };
    // The string stays alive even if another PE deletes the atom while
    // we copy it. Do not touch user memory while holding the table lock.
    let n = crt::write_user_wide(dest, &text, capacity as usize);
    if n == 0 && capacity > 1 {
        return Err(INVALID);
    }
    Ok(n as u32)
}

pub(super) fn dispatch(op: u64, value: u64, dest: u64, size: u64) -> u64 {
    let uid = crate::task::scheduler::current_thread_uid();
    let result = match op {
        // A job with this limit has no table of its own. It gets no atoms.
        _ if restrict::job_forbids(crate::task::restriction::JOB_GLOBAL_ATOMS) => Err(5),
        1 | 2 => lookup(uid, value, op == 1),
        3 => remove(uid, value as u16),
        4 => name(uid, value as u16, dest, size as i32),
        _ => Err(INVALID),
    };
    result.unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        0
    }) as u64
}
