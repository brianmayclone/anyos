//! Tool Help snapshots expose only the current user's WXE processes, their
//! threads and the modules of one of them.
//! Capture metadata once. A snapshot grants no access to a process object.
use super::*;
use crate::sync::mutex::Mutex;
use crate::syscall::handlers::helpers;
use alloc::sync::Arc;

pub(super) const CREATE: u32 = 0x02de;
pub(super) const NEXT: u32 = 0x02df;
const PROCESS: u32 = 2;
const HEAP_LIST: u32 = 1;
const THREAD: u32 = 4;
const MODULE: u32 = 8;
const MODULE32: u32 = 0x10;
/// Modes of NEXT, besides bit 0 for the first entry and none for processes
const STEP_THREAD: u64 = 2;
const STEP_MODULE: u64 = 4;
const STEP_HEAP: u64 = 8;
const THREAD_SIZE: usize = 28;
const PROCESS_SIZE: usize = 568; // PROCESSENTRY32W on Win64

struct Row {
    pid: u32,
    parent: u32,
    threads: u32,
    priority: u32,
    name: String,
}

struct ThreadRow {
    pid: u32,
    tid: u32,
    priority: u32,
}

struct ModuleRow {
    base: u64,
    size: u32,
    path: String,
}

pub(super) struct Snapshot {
    /// The process whose modules and heaps are listed
    target: u32,
    modules: Vec<ModuleRow>,
    module_cursor: Mutex<usize>,
    heaps: bool,
    threads: Vec<ThreadRow>,
    thread_cursor: Mutex<usize>,
    rows: Vec<Row>,
    cursor: Mutex<usize>,
}

/// The modules of process `target` in the order of loading, its program first.
fn modules_of(processes: &[WxeProcessState], uid: u16, target: u32, narrow: bool) -> Result<Vec<ModuleRow>, u32> {
    let process = processes
        .iter()
        .find(|p| p.identity.is_some_and(|(pid, _)| pid == target))
        .ok_or(87u32)?;
    if process.identity.is_none_or(|(_, owner)| owner != uid) {
        return Err(5);
    }
    if narrow && process.pe32_imports.is_none() {
        return Err(299); // ERROR_PARTIAL_COPY: a 32-bit program asks for a 64-bit one
    }
    let row = |m: &WxeProcessModule| ModuleRow {
        base: m.base,
        size: m.size,
        path: if m.base == process.main_image_base { process.image_path.clone() } else { m.path.clone() },
    };
    Ok(process.modules.iter().filter(|m| m.base != 0).map(row).collect())
}

fn capture(flags: u32, target: u32, narrow: bool) -> Result<u64, u32> {
    if flags == 0 || flags & !(HEAP_LIST | PROCESS | THREAD | MODULE | MODULE32) != 0 {
        return Err(50); // No inherited handles.
    }
    let mut target = target;
    let mut modules = Vec::new();
    let pd = current_process_pd().ok_or(6u32)?;
    let mut threads = Vec::new();
    let mut rows = {
        let processes = WXE_PROCESSES.lock();
        let (own, uid) = processes
            .iter()
            .find(|p| p.pd == pd)
            .and_then(|p| p.identity)
            .ok_or(5u32)?;
        if target == 0 {
            target = own;
        }
        if flags & (MODULE | MODULE32) != 0 {
            modules = modules_of(&processes, uid, target, narrow)?;
        }
        let mut rows = Vec::new();
        for p in processes.iter() {
            let Some((pid, owner)) = p.identity else {
                continue;
            };
            if owner != uid {
                continue;
            }
            let priority = (8 + i32::from(p.boost)) as u32;
            if flags & THREAD != 0 {
                for tid in core::iter::once(pid).chain(p.workers.worker_ids()).filter(|&tid| !p.events.is_listener(tid)) {
                    threads.push(ThreadRow {
                        pid,
                        tid,
                        priority,
                    });
                }
            }
            if flags & PROCESS == 0 {
                continue;
            }
            let name = p.image_path.rsplit(['/', '\\']).next().unwrap_or("");
            rows.push(Row {
                pid,
                parent: 0,
                threads: p.workers.count() - p.events.hidden_threads(),
                priority,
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
    for thread in &mut threads {
        if let Some(priority) = crate::task::scheduler::thread_priority(thread.tid) {
            let relative = priority as i32 - super::threads::NORMAL_PRIORITY as i32;
            thread.priority = (8 + relative).clamp(1, 15) as u32;
        }
    }
    let state = Snapshot {
        target,
        modules,
        module_cursor: Mutex::new(0),
        heaps: flags & HEAP_LIST != 0,
        threads,
        thread_cursor: Mutex::new(0),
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

/// MODULEENTRY32W
fn module_entry(row: &ModuleRow, pid: u32, narrow: bool) -> Vec<u8> {
    let (size, base, bytes, handle, name) = if narrow { (1064, 20, 24, 28, 32) } else { (1080, 24, 32, 40, 48) };
    let mut data = alloc::vec![0u8; size];
    let width = if narrow { 4 } else { 8 };
    for (offset, value) in [(0, size as u32), (4, 1), (8, pid), (12, 0xffff), (16, 0xffff), (bytes, row.size)] {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    for offset in [base, handle] {
        data[offset..offset + width].copy_from_slice(&row.base.to_le_bytes()[..width]);
    }
    let file = row.path.rsplit(['/', '\\']).next().unwrap_or("");
    for (text, offset, units) in [(file, name, 256), (row.path.as_str(), name + 512, 260)] {
        for (dst, unit) in data[offset..].chunks_exact_mut(2).take(units - 1).zip(text.encode_utf16()) {
            dst.copy_from_slice(&unit.to_le_bytes());
        }
    }
    data
}

fn next(h: u64, out: u64, mode: u64, narrow: bool) -> Result<u64, u32> {
    let Some(handles::Object::ProcessSnapshot(s)) = handles::lookup(h) else {
        return Err(6);
    };
    let first = mode & 1 != 0;
    if mode & STEP_HEAP != 0 {
        // The library knows its one heap and fills in the entry.
        return if s.heaps && first { Ok(u64::from(s.target)) } else { Err(18) };
    }
    let capacity = read_user_u32(out).ok_or(998u32)? as usize;
    if mode & STEP_MODULE != 0 {
        if capacity < if narrow { 1064 } else { 1080 } {
            return Err(24);
        }
        let mut cursor = s.module_cursor.lock();
        let index = if first { 0 } else { *cursor };
        let row = s.modules.get(index).ok_or(18u32)?;
        let data = module_entry(row, s.target, narrow);
        if !helpers::copy_to_user_bytes(out, &data, data.len()) {
            return Err(998);
        }
        *cursor = index + 1;
        return Ok(1);
    }
    if mode & STEP_THREAD != 0 {
        if capacity < THREAD_SIZE {
            return Err(24);
        }
        let mut cursor = s.thread_cursor.lock();
        let index = if first { 0 } else { *cursor };
        let row = s.threads.get(index).ok_or(18u32)?;
        let mut data = [0u8; THREAD_SIZE];
        for (offset, value) in [
            (0, THREAD_SIZE as u32),
            (8, row.tid),
            (12, row.pid),
            (16, row.priority),
        ] {
            data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
        }
        if !helpers::copy_to_user_bytes(out, &data, THREAD_SIZE) {
            return Err(998);
        }
        *cursor = index + 1;
        return Ok(1);
    }
    // Win64 aligns th32DefaultHeapID to eight bytes.
    let (size, shift) = if narrow { (556, 0) } else { (PROCESS_SIZE, 8) };
    if capacity < size {
        return Err(24); // ERROR_BAD_LENGTH
    }
    let mut cursor = s.cursor.lock();
    let index = if first { 0 } else { *cursor };
    let row = s.rows.get(index).ok_or(18u32)?; // ERROR_NO_MORE_FILES
    let mut data = [0u8; PROCESS_SIZE];
    for (offset, value) in [
        (0, size as u32),
        (8, row.pid),
        (20 + shift, row.threads),
        (24 + shift, row.parent),
        (28 + shift, row.priority),
    ] {
        data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    for (dst, unit) in data[36 + shift..]
        .chunks_exact_mut(2)
        .take(259)
        .zip(row.name.encode_utf16())
    {
        dst.copy_from_slice(&unit.to_le_bytes());
    }
    if !helpers::copy_to_user_bytes(out, &data[..size], size) {
        return Err(998);
    }
    *cursor = index + 1;
    Ok(1)
}

pub(super) fn dispatch(nr: u32, a: u64, b: u64, c: u64) -> u64 {
    let narrow = crate::task::scheduler::current_thread_abi()
        == crate::task::abi::AbiPersonality::WindowsI386;
    let result = if nr == CREATE {
        capture(a as u32, b as u32, narrow)
    } else {
        next(a, b, c, narrow)
    };
    result.unwrap_or_else(|error| {
        write_user_u32(last_error_address(), error);
        if nr == CREATE {
            if narrow {
                u32::MAX as u64
            } else {
                u64::MAX
            }
        } else {
            0
        }
    })
}
