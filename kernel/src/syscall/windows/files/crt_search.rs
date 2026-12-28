// SPDX-License-Identifier: MIT
//! CRT file searches use their own record layout and handle table.
use super::*;

fn write_crt_entry(entry: &crate::fs::file::DirEntry, out: u64, wide: bool) -> Option<()> {
    let mut buf = [0u8; 560];
    buf[0] = (flags(entry.file_type, entry.mode, entry.dos_attrs) & !FILE_ATTRIBUTE_NORMAL) as u8;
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

pub(super) fn run(op: u32, arg: u64, out: u64) -> Option<u64> {
    let pd = current_process_pd()?;
    let wide = matches!(op, CRT_FIND_FIRST_W | CRT_FIND_NEXT_W);
    if op == CRT_FIND_FIRST || op == CRT_FIND_FIRST_W {
        let path = dos_path_to_native(&read_wxe_string(arg, wide)?)?;
        let mut search = search_entries(&path).ok()?;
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
