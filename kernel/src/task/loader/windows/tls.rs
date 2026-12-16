//! Static thread-local storage for the initial thread of a PE32+ executable.
//! DLLs with TLS require their own index and thread notifications, so the
//! DLL loader still rejects those images explicitly.
use super::*;

const SLOT_ARRAY: u64 = WXE_CRT_SCRATCH_BASE + 0x800;
const TEMPLATE: u64 = WXE_IMPORT_STUB_ADDR + PAGE_SIZE;
const STARTUP: u64 = WXE_IMPORT_STUB_ADDR + 64;

fn section_contains(data: &[u8], info: &PeImageInfo, rva: u32, len: u32, flags: u32) -> bool {
    (0..info.section_count as usize).any(|i| {
        let Ok(s) = parse_section(data, info.sections_offset + i * 40) else {
            return false;
        };
        s.characteristics & flags == flags
            && rva
                .checked_sub(s.virtual_address)
                .and_then(|off| off.checked_add(len))
                .is_some_and(|end| end <= s.virtual_size.max(s.raw_size))
    })
}

/// The import page and image are still writable here. Both are protected
/// before publishing the entry point to the scheduler.
pub(super) fn install(
    pd: PhysAddr,
    data: &[u8],
    info: &PeImageInfo,
    entry: u64,
) -> Result<(u64, u32), &'static str> {
    if info.tls_rva == 0 && info.tls_size == 0 {
        return Ok((entry, 0));
    }
    let invalid = "wxe: invalid PE64 TLS directory";
    if info.tls_rva == 0 || info.tls_size < 40 {
        return Err(invalid);
    }
    let dir = rva_to_file_offset(data, info, info.tls_rva, 40).ok_or(invalid)?;
    let start = read_u64(data, dir)?;
    let length = read_u64(data, dir + 8)?.checked_sub(start).ok_or(invalid)?;
    let index = read_u64(data, dir + 16)?;
    let mut list = read_u64(data, dir + 24)?;
    let size = length
        .checked_add(read_u32(data, dir + 32)? as u64)
        .ok_or(invalid)?;
    if size > 1024 * 1024 {
        return Err("wxe: static TLS template exceeds 1 MiB");
    }
    let rva = |va: u64, bytes: u64| -> Result<u32, &'static str> {
        let offset = va.checked_sub(info.image_base).ok_or(invalid)?;
        if offset.checked_add(bytes).ok_or(invalid)? > info.size_of_image as u64 {
            return Err(invalid);
        }
        Ok(offset as u32)
    };
    if !section_contains(data, info, rva(index, 4)?, 4, IMAGE_SCN_MEM_WRITE) {
        return Err("wxe: TLS index outside writable section");
    }
    let pages = virtual_mem::map_pages_range_in_pd(
        pd,
        VirtAddr::new(TEMPLATE),
        size.max(1).div_ceil(PAGE_SIZE),
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )?;
    if length != 0 {
        let off =
            rva_to_file_offset(data, info, rva(start, length)?, length as usize).ok_or(invalid)?;
        copy_to_user_pd(pd, TEMPLATE, &data[off..off + length as usize]);
    }
    copy_to_user_pd(pd, index, &0u32.to_le_bytes());
    copy_to_user_pd(pd, SLOT_ARRAY, &TEMPLATE.to_le_bytes());
    copy_to_user_pd(pd, WXE_TEB_BASE + 0x58, &SLOT_ARRAY.to_le_bytes());

    let mut startup = alloc::vec![0x48, 0x83, 0xec, 0x28]; // Win64 shadow space and alignment
    let mut count = 0;
    while list != 0 {
        let offset = rva_to_file_offset(data, info, rva(list, 8)?, 8).ok_or(invalid)?;
        let callback = read_u64(data, offset)?;
        if callback == 0 {
            break;
        }
        if count == 64 || !section_contains(data, info, rva(callback, 1)?, 1, IMAGE_SCN_MEM_EXECUTE)
        {
            return Err("wxe: invalid TLS callback list");
        }
        // Run each callback in ring 3 with (module, DLL_PROCESS_ATTACH, NULL).
        startup.extend_from_slice(&[0x48, 0xb9]);
        startup.extend_from_slice(&info.image_base.to_le_bytes());
        startup.extend_from_slice(&[0xba, 1, 0, 0, 0, 0x45, 0x31, 0xc0, 0x48, 0xb8]);
        startup.extend_from_slice(&callback.to_le_bytes());
        startup.extend_from_slice(&[0xff, 0xd0]);
        list += 8;
        count += 1;
    }
    if count == 0 {
        return Ok((entry, pages));
    }
    startup.extend_from_slice(&[0x48, 0x83, 0xc4, 0x28, 0x48, 0xb8]);
    startup.extend_from_slice(&entry.to_le_bytes());
    startup.extend_from_slice(&[0xff, 0xe0]);
    copy_to_user_pd(pd, STARTUP, &startup);
    crate::serial_verbose_println!("wxe loader: static TLS bytes={} callbacks={}", size, count);
    Ok((STARTUP, pages))
}
