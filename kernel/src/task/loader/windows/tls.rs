//! Initial-thread PE32+ TLS and process attach calls. What runs them in user
//! mode is in tls/start_*.rs. Keep the TLS vector
//! separate from CRT argument storage, including when the EXE has no TLS.
use super::*;
use crate::syscall::windows::{register_module, ThreadModule};
use core::sync::atomic::AtomicBool;

#[cfg(target_arch = "x86_64")]
include!("tls/start_x86.rs");
#[cfg(target_arch = "aarch64")]
include!("tls/start_arm64.rs");

const SLOT_ARRAY: u64 = WXE_IMPORT_STUB_ADDR + PAGE_SIZE;
const TEMPLATE: u64 = SLOT_ARRAY + PAGE_SIZE;

pub(super) fn section_contains(data: &[u8], info: &PeImageInfo, rva: u32, len: u32, flags: u32) -> bool {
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

/// The TLS template. What a section has in memory but not in the file is zero;
/// Delphi keeps the whole template in a section without file content.
pub(super) fn initial_data(data: &[u8], info: &PeImageInfo, rva: u32, len: u32) -> Option<Vec<u8>> {
    if let Some(off) = rva_to_file_offset(data, info, rva, len as usize) {
        return Some(data[off..off + len as usize].to_vec());
    }
    if info.flat {
        return None;
    }
    (0..info.section_count as usize).find_map(|i| {
        let s = parse_section(data, info.sections_offset + i * 40).ok()?;
        let skip = rva.checked_sub(s.virtual_address)?;
        skip.checked_add(len).filter(|&end| end <= s.virtual_size)?;
        let stored = s.raw_size.saturating_sub(skip).min(len) as usize;
        let mut out = alloc::vec![0; len as usize];
        if stored != 0 {
            let off = (s.raw_ptr as usize).checked_add(skip as usize)?;
            out[..stored].copy_from_slice(data.get(off..off.checked_add(stored)?)?);
        }
        Some(out)
    })
}

/// Initialize every TLS slot before invoking any callback. Generate the
/// startup code on separate pages and seal them before switching to ring 3.
pub(super) fn install(
    pd: PhysAddr,
    data: &[u8],
    info: &PeImageInfo,
    entry: u64,
    imports: &WxeLoadContext,
    path: &str,
) -> Result<(u64, u32), &'static str> {
    let mut startup = begin_start();
    // Reserve the vector even for an EXE without TLS. LoadLibrary may
    // attach a plugin with static TLS later.
    let mut pages = allocate(pd, SLOT_ARRAY, 1)?;
    copy_to_user_pd(pd, WXE_TEB_BASE + 0x58, &SLOT_ARRAY.to_le_bytes());
    // MSVC may address the executable's TLS through vector[0] directly.
    // Reserve its index independently of the DLL-first callback order.
    let mut slots = u32::from(info.tls_rva != 0 || info.tls_size != 0);
    let mut next = TEMPLATE;
    for (bytes, image, dll) in imports
        .init_order
        .iter()
        .map(|&idx| {
            let module = &imports.modules[idx];
            (&module.data[..], &module.info, true)
        })
        .chain(core::iter::once((data, info, false)))
    {
        let mut module = ThreadModule::new(image.image_base);
        if image.tls_rva != 0 || image.tls_size != 0 {
            let slot = if dll {
                let index = slots;
                slots += 1;
                index
            } else {
                0
            };
            let count = install_slot(pd, bytes, image, slot, next, &mut startup, &mut module)?;
            pages += count;
            next += count as u64 * PAGE_SIZE;
        }
        if dll && image.entry_rva != 0 {
            if !section_contains(bytes, image, image.entry_rva, 1, IMAGE_SCN_MEM_EXECUTE) {
                return Err("wxe: invalid DLL entry point");
            }
            module.calls.push(image.image_base + image.entry_rva as u64);
            attach(
                &mut startup,
                image.image_base,
                image.image_base + image.entry_rva as u64,
            );
            require_success(&mut startup);
        }
        register_module(pd.as_u64(), module);
    }
    // Append process metadata to the non-executable TLS data range,
    // before allocating the independently protected startup code.
    let metadata = ldr::install(pd, next, info, path, imports)?;
    pages += metadata;
    next += metadata as u64 * PAGE_SIZE;
    if start_unneeded(&startup) {
        return Ok((entry, pages));
    }
    finish_start(&mut startup, entry);
    let count = (startup.len() as u64).div_ceil(PAGE_SIZE);
    pages += allocate(pd, next, count)?;
    copy_to_user_pd(pd, next, &startup);
    protect_mapped_page_range(pd, next, count, start_protection())?;
    crate::serial_verbose_println!(
        "wxe loader: static TLS slots={} startup bytes={}",
        slots,
        startup.len()
    );
    Ok((next, pages))
}

fn allocate(pd: PhysAddr, base: u64, pages: u64) -> Result<u32, &'static str> {
    virtual_mem::map_pages_range_in_pd(
        pd,
        VirtAddr::new(base),
        pages,
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )
}

fn install_slot(
    pd: PhysAddr,
    data: &[u8],
    info: &PeImageInfo,
    slot: u32,
    template: u64,
    startup: &mut Vec<u8>,
    module: &mut ThreadModule,
) -> Result<u32, &'static str> {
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
    if slot as u64 >= PAGE_SIZE / 8 {
        return Err("wxe: too many static TLS slots");
    }
    let pages = allocate(pd, template, size.max(1).div_ceil(PAGE_SIZE))?;
    module.slot = slot;
    module.size = size.max(1);
    if length != 0 {
        module.initial = initial_data(data, info, rva(start, length)?, length as u32).ok_or(invalid)?;
        copy_to_user_pd(pd, template, &module.initial);
    }
    copy_to_user_pd(pd, index, &slot.to_le_bytes());
    copy_to_user_pd(pd, SLOT_ARRAY + slot as u64 * 8, &template.to_le_bytes());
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
        module.calls.push(callback);
        attach(startup, info.image_base, callback);
        list += 8;
        count += 1;
    }
    Ok(pages)
}

// Leave room for a 1 MiB TLS template and a code page per dynamic module.
const PLUGIN_TEMPLATE: u64 = WXE_PROCESS_BLOCK_BASE + 0x1000_0000;
const PLUGIN_STRIDE: u64 = 0x20_0000;

pub(super) fn plugin(
    pd: PhysAddr,
    data: &[u8],
    info: &PeImageInfo,
    index: usize,
) -> Result<(u64, u32), &'static str> {
    // The executable and its startup DLLs consume at most one TLS slot
    // each. The module table includes all of them and never recycles
    // indices, even after a failed DllMain. Its next index is therefore
    // also a free TLS slot, including for threads created before this load.
    let slot = index;
    if slot >= crate::syscall::windows::MAX_WXE_DYNAMIC_MODULES64 {
        return Err("wxe: plugin TLS vector full");
    }
    let template = PLUGIN_TEMPLATE + index as u64 * PLUGIN_STRIDE;
    let end = template + 0x10_0000 + PAGE_SIZE;
    if !crate::syscall::handlers::helpers::is_user_range_writable(
            SLOT_ARRAY + slot as u64 * 8,
            8,
        )
        || virtual_mem::any_mapped_in_pd(pd, template, (end - template) / PAGE_SIZE)
    {
        return Err("wxe: plugin TLS area unavailable");
    }
    let mut module = ThreadModule::new(info.image_base);
    let result = (|| {
        let mut code = begin_start();
        let mut pages = 0;
        if info.tls_rva != 0 || info.tls_size != 0 {
            pages += install_slot(
                pd,
                data,
                info,
                slot as u32,
                template,
                &mut code,
                &mut module,
            )?;
        }
        let base = info.image_base;
        if info.entry_rva != 0 {
            if !section_contains(data, info, info.entry_rva, 1, IMAGE_SCN_MEM_EXECUTE) {
                return Err("wxe: invalid plugin entry");
            }
            module.calls.push(base + info.entry_rva as u64);
            attach(&mut code, base, base + info.entry_rva as u64);
            require_plugin_success(&mut code, base);
        }
        if start_is_empty(&code) {
            return Ok((0, pages));
        }
        module.starting = AtomicBool::new(true);
        finish_plugin(&mut code, base);
        let (code, protection) = plugin_start(code);
        if code.len() > PAGE_SIZE as usize {
            return Err("wxe: plugin initialization too large");
        }
        let entry = template + 0x10_0000;
        pages += allocate(pd, entry, 1)?;
        copy_to_user_pd(pd, entry, &code);
        protect_mapped_page_range(pd, entry, 1, protection)?;
        Ok((entry, pages))
    })().and_then(|mapped| {
        crate::syscall::windows::register_plugin(pd.as_u64(), module)?;
        Ok(mapped)
    });
    if result.is_err() {
        crate::syscall::handlers::discard_process_pages(template, end);
        copy_to_user_pd(pd, SLOT_ARRAY + slot as u64 * 8, &[0; 8]);
    }
    result
}
