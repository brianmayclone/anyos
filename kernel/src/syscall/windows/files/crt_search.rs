// SPDX-License-Identifier: MIT
//! CRT file searches use their own record layout and handle table.
use super::*;

fn write_crt_entry(
    entry: &crate::fs::file::DirEntry,
    exact: Option<crate::fs::timestamps::FileTimes>,
    out: u64,
    wide: bool,
) -> Option<()> {
    let mut buf = [0u8; 560];
    buf[0] = (flags(entry.file_type, entry.mode, entry.dos_attrs) & !FILE_ATTRIBUTE_NORMAL) as u8;
    // As in FindFirstFile, a directory listing supplies only a write time.
    // Exact queries use the write time as a substitute for creation.
    let seconds = |s: u32, ns: u32| {
        if s == 0 && ns == 0 {
            -1i64
        } else {
            i64::from(s)
        }
    };
    let (created, accessed, modified) = match exact {
        Some(t) => {
            let modified = seconds(t.mtime, t.mtime_nsec);
            (modified, seconds(t.atime, 0), modified)
        }
        None => (-1, -1, seconds(entry.mtime, 0)),
    };
    buf[8..16].copy_from_slice(&created.to_le_bytes());
    buf[16..24].copy_from_slice(&accessed.to_le_bytes());
    buf[24..32].copy_from_slice(&modified.to_le_bytes());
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

pub(super) fn run(op: u32, arg: u64, out: u64) -> Result<u64, u32> {
    let pd = current_process_pd().ok_or(6u32)?;
    let wide = matches!(op, CRT_FIND_FIRST_W | CRT_FIND_NEXT_W);
    if op == CRT_FIND_FIRST || op == CRT_FIND_FIRST_W {
        let pattern = read_wxe_string(arg, wide).ok_or(87u32)?;
        let path = dos_path_to_native(&pattern).ok_or(123u32)?;
        let mut search = search_entries(&path)?;
        let first = search.next().ok_or(2u32)?; // ERROR_FILE_NOT_FOUND
        let exact = if path.contains(['*', '?']) || matches!(first.name.as_str(), "." | "..") {
            None
        } else {
            // Use the spelling returned by the case-insensitive match.
            let (dir, _) = path.rsplit_once('/').ok_or(123u32)?;
            query_stat(&alloc::format!("{dir}/{}", first.name))
                .ok()
                .map(|stat| stat.times)
        };
        write_crt_entry(&first, exact, out, wide).ok_or(87u32)?;
        let mut table = WXE_PROCESSES.lock();
        let process = table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?;
        let slots = &mut process.crt_searches;
        let i = slots
            .iter()
            .position(Option::is_none)
            .unwrap_or(slots.len());
        if i >= 32 {
            return Err(4); // ERROR_TOO_MANY_OPEN_FILES
        }
        if i == slots.len() {
            slots.push(None);
        }
        slots[i] = Some(search);
        return Ok(CRT_HANDLE + i as u64);
    }
    let i = arg.checked_sub(CRT_HANDLE).ok_or(6u32)? as usize;
    let mut table = WXE_PROCESSES.lock();
    let process = table.iter_mut().find(|p| p.pd == pd).ok_or(6u32)?;
    let slot = process.crt_searches.get_mut(i).ok_or(6u32)?;
    if op == CRT_FIND_CLOSE {
        let search = slot.take().ok_or(6u32)?;
        drop(table);
        drop(search);
    } else {
        let cursor = slot.as_mut().ok_or(6u32)?;
        let entry = cursor.next().ok_or(18u32)?; // ERROR_NO_MORE_FILES
        drop(table);
        write_crt_entry(&entry, None, out, wide).ok_or(87u32)?;
    }
    Ok(0)
}
