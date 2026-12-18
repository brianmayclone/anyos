//! PE32 process snapshots expose only the current user's WXE processes.
//! Capture metadata once. A snapshot grants no access to a process object.
use super::*;
use crate::sync::mutex::Mutex;
use crate::syscall::handlers::helpers;
use alloc::sync::Arc;

pub(super) const CREATE: u32 = 0x02de;
pub(super) const NEXT: u32 = 0x02df;
const ENTRY_SIZE: usize = 36 + 260 * 2; // PROCESSENTRY32W on i386

struct Row {
    pid: u32,
    parent: u32,
    threads: u32,
    name: String,
}

pub(super) struct Snapshot {
    rows: Vec<Row>,
    cursor: Mutex<usize>,
}

fn capture(flags: u32) -> Result<u64, u32> {
    if flags != 2 {
        return Err(50); // Only TH32CS_SNAPPROCESS. No inherited handles.
    }
    let pd = current_process_pd().ok_or(6u32)?;
    let mut rows = {
        let processes = WXE_PROCESSES.lock();
        let (_, uid) = processes
            .iter()
            .find(|p| p.pd == pd)
            .and_then(|p| p.identity)
            .ok_or(5u32)?;
        let mut rows = Vec::new();
        for p in processes.iter() {
            let Some((pid, owner)) = p.identity else {
                continue;
            };
            if owner != uid {
                continue;
            }
            let name = p.image_path.rsplit(['/', '\\']).next().unwrap_or("");
            rows.push(Row {
                pid,
                parent: 0,
                threads: p.workers.count(),
                name: name.into(),
            });
        }
        rows
    };
    // Never enter the scheduler with the WXE process table locked. Hide
    // native and other-user parents, including the native WXE launcher.
    for i in 0..rows.len() {
        let parent = crate::task::scheduler::get_thread_parent_tid(rows[i].pid);
        if rows.iter().any(|row| row.pid == parent) {
            rows[i].parent = parent;
        }
    }
    let state = Snapshot {
        rows,
        cursor: Mutex::new(0),
    };
    let h = handles::open(handles::Object::ProcessSnapshot(Arc::new(state)));
    if h == 0 {
        Err(4)
    } else {
        Ok(h)
    }
}

fn next(h: u64, out: u64, first: bool) -> Result<u64, u32> {
    let Some(handles::Object::ProcessSnapshot(s)) = handles::lookup(h) else {
        return Err(6);
    };
    if read_user_u32(out).ok_or(998u32)? < ENTRY_SIZE as u32 {
        return Err(24); // ERROR_BAD_LENGTH
    }
    let mut cursor = s.cursor.lock();
    let index = if first { 0 } else { *cursor };
    let row = s.rows.get(index).ok_or(18u32)?; // ERROR_NO_MORE_FILES
    let mut data = [0u8; ENTRY_SIZE];
    for (offset, value) in [
        (0, ENTRY_SIZE as u32),
        (8, row.pid),
        (20, row.threads),
        (24, row.parent),
        (28, 8),
    ] {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    for (dst, unit) in data[36..]
        .chunks_exact_mut(2)
        .take(259)
        .zip(row.name.encode_utf16())
    {
        dst.copy_from_slice(&unit.to_le_bytes());
    }
    if !helpers::copy_to_user_bytes(out, &data, ENTRY_SIZE) {
        return Err(998);
    }
    *cursor = index + 1;
    Ok(1)
}

pub(super) fn dispatch(nr: u32, a: u64, b: u64, c: u64) -> u64 {
    let result = if crate::task::scheduler::current_thread_abi()
        != crate::task::abi::AbiPersonality::WindowsI386
    {
        Err(50)
    } else if nr == CREATE {
        capture(a as u32)
    } else {
        next(a, b, c != 0)
    };
    result.unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        if nr == CREATE {
            u32::MAX as u64
        } else {
            0
        }
    })
}
