//! Named and numeric PE resources in a mapped PE32 or PE32+ module. All offsets are read
//! from guest memory and bounded by both the directory and SizeOfImage.
use super::*;

fn entry(root: u64, size: u64, off: u64, wanted: Option<u32>) -> Option<u32> {
    if off + 16 > size {
        return None;
    }
    let dir = root + off;
    let named = read_user_u16(dir + 12)? as u64;
    let ids = read_user_u16(dir + 14)? as u64;
    if ids == 0 || off + 16 + (named + ids) * 8 > size {
        return None;
    }
    // PE ID entries follow the names and are ordered by numeric ID. Use
    // the full u16 count without a proportional number of user accesses.
    // Keep the linear scan for small (occasionally unsorted) tables.
    if ids > 16 {
        let start = dir + 16 + 8 * named;
        let target = wanted.unwrap_or(0x409);
        let (mut lo, mut hi) = (0, ids);
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            let p = start + 8 * mid;
            match read_user_u32(p)?.cmp(&target) {
                core::cmp::Ordering::Less => lo = mid + 1,
                core::cmp::Ordering::Greater => hi = mid,
                core::cmp::Ordering::Equal => return read_user_u32(p + 4),
            }
        }
        // Neutral language (ID zero), when present, is the first entry.
        return if wanted.is_none() { read_user_u32(start + 4) } else { None };
    }
    let mut fallback = None;
    for i in named..named + ids {
        let p = dir + 16 + 8 * i;
        let id = read_user_u32(p)?;
        let value = read_user_u32(p + 4)?;
        if Some(id) == wanted || (wanted.is_none() && id == 0x409) {
            return Some(value);
        }
        // Prefer English (US), then neutral or the first available locale.
        if wanted.is_none() && (fallback.is_none() || id == 0) {
            fallback = Some(value);
        }
    }
    fallback
}

// PE names are compared case-insensitively, one WCHAR at a time. Preserve
// surrogate code units and characters whose full uppercase would expand.
fn resource_upper(unit: u16) -> u16 {
    let Some(c) = char::from_u32(u32::from(unit)) else {
        return unit;
    };
    let mut upper = c.to_uppercase();
    let first = upper.next().unwrap_or(c);
    if upper.next().is_some() {
        return unit;
    }
    u16::try_from(first as u32).unwrap_or(unit)
}

fn named_entry(root: u64, size: u64, off: u64, name: &str) -> Option<u32> {
    if off + 16 > size {
        return None;
    }
    let count = read_user_u16(root + off + 12)? as u64;
    if count > 4096 || off + 16 + count * 8 > size {
        return None;
    }
    let wanted = name.encode_utf16().count();
    for i in 0..count {
        let p = root + off + 16 + 8 * i;
        let pos = read_user_u32(p)?.checked_sub(1 << 31)? as u64;
        if pos + 2 > size {
            return None;
        }
        let len = read_user_u16(root + pos)? as usize;
        if len != wanted || pos + 2 + len as u64 * 2 > size {
            continue;
        }
        let mut matches = true;
        for (j, unit) in name.encode_utf16().enumerate() {
            let actual = read_user_u16(root + pos + 2 + 2 * j as u64)?;
            if unit != actual && resource_upper(unit) != resource_upper(actual) {
                matches = false;
                break;
            }
        }
        if matches {
            return read_user_u32(p + 4);
        }
    }
    None
}

fn resource(
    base: u64,
    kind: u64,
    name: u32,
    named: Option<&str>,
    language: u16,
) -> Option<(u64, u64)> {
    let base = if base == 0 {
        wxe_get_module_handle(0, true)
    } else {
        base
    };
    // Handles of LOAD_LIBRARY_AS_DATAFILE and AS_IMAGE_RESOURCE are tagged in
    // the low bits. Accept only the exact base of a view in this process.
    let (base, limit, flat) = if base & 3 != 0 {
        #[cfg(not(target_arch = "x86_64"))]
        return None;
        #[cfg(target_arch = "x86_64")]
        {
            let start = base & !3;
            let (end, image) = sections::view_end(super::current_process_pd()?, start)?;
            (start, end.checked_sub(start)?, !image)
        }
    } else {
        (base, u64::MAX, false)
    };
    if read_user_u16(base)? != 0x5a4d {
        return None;
    }
    let pe_offset = u64::from(read_user_u32(base + 60)?);
    if pe_offset + 24 + 2 > limit {
        return None;
    }
    let pe = base + pe_offset;
    let opt = pe + 24;
    let directories = match read_user_u16(opt)? {
        0x10b => 96,
        0x20b => 112,
        _ => return None,
    };
    if pe_offset + 24 + directories + 24 > limit
        || read_user_u32(pe)? != 0x4550
        || u64::from(read_user_u16(pe + 20)?) < directories + 24
        || read_user_u32(opt + directories - 4)? < 3
    {
        return None;
    }
    let image_size = read_user_u32(opt + 56)? as u64;
    let rva = read_user_u32(opt + directories + 16)? as u64;
    let size = read_user_u32(opt + directories + 20)? as u64;
    if (!flat && image_size > limit) || rva == 0 || rva + size > image_size {
        return None;
    }
    // Where the bytes of an RVA are. A view of the file as it is on disk has
    // them at the place that the section headers tell.
    let table = pe + 24 + u64::from(read_user_u16(pe + 20)?);
    let count = u64::from(read_user_u16(pe + 6)?).min(96);
    let place = |rva: u64, len: u64| -> Option<u64> {
        if !flat {
            return (rva + len <= image_size).then_some(base + rva);
        }
        (0..count).find_map(|i| {
            let header = table + 40 * i;
            if header + 40 > base + limit {
                return None;
            }
            let start = u64::from(read_user_u32(header + 12)?);
            let bytes = u64::from(read_user_u32(header + 16)?);
            let raw = u64::from(read_user_u32(header + 20)?);
            let inside = rva >= start && rva + len <= start + bytes && raw + bytes <= limit;
            inside.then(|| base + raw + rva - start)
        })
    };
    let root = place(rva, size)?;
    let mut off = 0;
    let named_kind = if kind > 65535 {
        Some(read_user_utf16_z(kind, 256)?)
    } else {
        None
    };
    for (id, label) in [(kind as u32, named_kind.as_deref()), (name, named)] {
        let child = if let Some(label) = label {
            named_entry(root, size, off, label)?
        } else {
            entry(root, size, off, Some(id))?
        };
        if child >> 31 == 0 {
            return None;
        }
        off = (child & 0x7fff_ffff) as u64;
    }
    // A neutral request retains the existing host-language selection.
    // For an explicit LANGID, avoid silently taking a different translation.
    let leaf = if language == 0 {
        // The language of the user comes first, then what `entry` prefers.
        let own = u32::from(child_language());
        entry(root, size, off, Some(own))
            .or_else(|| entry(root, size, off, Some(own & 0x3ff)))
            .or_else(|| entry(root, size, off, None))
    } else {
        let lang = u32::from(language);
        entry(root, size, off, Some(lang))
            .or_else(|| entry(root, size, off, Some(lang & 0x3ff)))
            .or_else(|| entry(root, size, off, Some(0)))
    }? as u64;
    if leaf >> 31 != 0 || leaf + 16 > size {
        return None;
    }
    let addr = read_user_u32(root + leaf)? as u64;
    let len = read_user_u32(root + leaf + 4)? as u64;
    Some((place(addr, len)?, len))
}

/// Expose a bounded view of a resource in the calling process's mapped
/// module. Template decoding and callbacks stay in the PE runtime.
pub(super) fn find(base: u64, kind: u64, key: u64, size: u64, language: u16) -> Option<u64> {
    let name = if key > 65535 {
        Some(read_user_utf16_z(key, 256)?)
    } else {
        None
    };
    let (ptr, len) = resource(base, kind, key as u32, name.as_deref(), language)?;
    if len == 0 || !write_user_u32(size, len as u32) {
        return None;
    }
    Some(ptr)
}

/// RT_MANIFEST, CREATEPROCESS_MANIFEST_RESOURCE_ID. Probe only the
/// executable's embedded manifest, once on its first USER32/GDI service.
pub(super) fn system_dpi_aware() -> Option<bool> {
    let (ptr, len) = resource(0, 24, 1, None, 0)?;
    let bytes = crate::syscall::handlers::helpers::copy_user_bytes(ptr, len as usize, 32768)?;
    if let Some(utf16) = bytes.strip_prefix(&[0xff, 0xfe]) {
        let units: Vec<_> = utf16.chunks_exact(2)
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();
        return libwxeui::display::manifest_awareness(&String::from_utf16(&units).ok()?);
    }
    libwxeui::display::manifest_awareness(core::str::from_utf8(&bytes).ok()?)
}

fn string_range(base: u64, id: u32) -> Option<(u64, usize)> {
    let (mut p, len) = resource(base, 6, 1 + (id >> 4), None, 0)?;
    let end = p + len;
    for index in 0..=id % 16 {
        if p + 2 > end {
            return None;
        }
        let count = read_user_u16(p)? as usize;
        p += 2;
        if p + count as u64 * 2 > end {
            return None;
        }
        if index == id % 16 {
            return Some((p, count));
        }
        p += count as u64 * 2;
    }
    None
}

/// MSGBOXPARAMSW accepts either a pointer or a resource ID.
pub(super) fn message_string(base: u64, value: u64, default: &str) -> Option<String> {
    if value == 0 {
        return Some(default.to_string());
    }
    if value > u16::MAX as u64 {
        return read_user_utf16_z(value, MAX_WXE_STRING);
    }
    let (p, count) = string_range(base, value as u32)?;
    if count == 0 {
        return Some(String::new());
    }
    let bytes =
        crate::syscall::handlers::helpers::copy_user_bytes(p, count * 2, MAX_WXE_STRING * 2)?;
    let units = bytes
        .chunks_exact(2)
        .map(|p| u16::from_le_bytes([p[0], p[1]]));
    Some(
        core::char::decode_utf16(units)
            .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
            .collect(),
    )
}

/// LoadStringW reads a block of 16 length-prefixed UTF-16 strings. With
/// cchBufferMax == 0 the caller receives a pointer into its own image.
pub(super) fn load_string_w(base: u64, id: u32, dst: u64, cap: i32) -> Option<u64> {
    let (p, count) = string_range(base, id)?;
    if cap == 0 {
        return write_user_u64(dst, p).then_some(count as u64);
    }
    if cap < 0 {
        return None;
    }
    let n = count.min(cap as usize - 1);
    let mut value = if n == 0 {
        Vec::new()
    } else {
        crate::syscall::handlers::helpers::copy_user_bytes(p, n * 2, 131070)?
    };
    value.extend_from_slice(&[0, 0]);
    return crate::syscall::handlers::helpers::copy_to_user_bytes(dst, &value, 131072)
        .then_some(n as u64);
}

/// Resource handles are per process. Keep a bounded record of the mapped
/// RT_ACCELERATOR range, even if the PE later changes its directory.
pub(super) fn load_accelerators_w(pd: u64, base: u64, key: u64) -> Option<u64> {
    let name = if key > 65535 {
        Some(read_user_utf16_z(key, 256)?)
    } else {
        None
    };
    let (ptr, len) = resource(base, 9, key as u32, name.as_deref(), 0)?;
    if len == 0 || len % 8 != 0 || len > 8 * 4096 {
        return None;
    }
    let mut table = WXE_PROCESSES.lock();
    let resources = &mut table.iter_mut().find(|p| p.pd == pd)?.accelerators;
    if !resources.contains(&Some((ptr, len))) {
        *resources.iter_mut().find(|r| r.is_none())? = Some((ptr, len));
    }
    Some(ptr)
}

/// A virtual-key ACCELTABLEENTRY contains flags, VK, command and padding.
/// Each chord must match all three modifier bits. FEND marks the last entry.
pub(super) fn accelerator(pd: u64, handle: u64, key: u32, modifiers: u32) -> Option<u16> {
    let (ptr, len) = {
        let table = WXE_PROCESSES.lock();
        let process = table.iter().find(|p| p.pd == pd)?;
        process
            .accelerators
            .iter()
            .flatten()
            .copied()
            .find(|r| r.0 == handle)?
    };
    let data = crate::syscall::handlers::helpers::copy_user_bytes(ptr, len as usize, 8 * 4096)?;
    for item in data.chunks_exact(8) {
        let flags = item[0] as u32;
        let vk = u16::from_le_bytes([item[2], item[3]]) as u32;
        if flags & 1 != 0 && flags & 0x1c == modifiers && vk == key {
            return Some(u16::from_le_bytes([item[4], item[5]]));
        }
        if flags & 0x80 != 0 {
            break;
        }
    }
    None
}
