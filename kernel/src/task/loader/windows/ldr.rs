//! Win64 startup PEB_LDR_DATA. Build the image snapshot only from validated
//! loader state. The kernel never follows the process-writable user lists.
use super::*;

const HEADER: usize = 0x58;
const ENTRY: usize = 0x120;

fn put64(data: &mut [u8], offset: usize, value: u64) {
    data[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn link(data: &mut [u8], base: u64, index: usize, order: impl Iterator<Item = usize>) {
    let head = 0x10 + index * 16;
    let mut prev = head;
    for i in order {
        let node = HEADER + ENTRY * i + index * 16;
        put64(data, prev, base + node as u64);
        put64(data, node + 8, base + prev as u64);
        prev = node;
    }
    put64(data, prev, base + head as u64);
    put64(data, head + 8, base + prev as u64);
}

fn name(data: &mut [u8], offset: usize, addr: u64, bytes: u16) {
    data[offset..offset + 2].copy_from_slice(&bytes.to_le_bytes());
    data[offset + 2..offset + 4].copy_from_slice(&(bytes + 2).to_le_bytes());
    put64(data, offset + 8, addr);
}

pub(super) fn install(
    pd: PhysAddr,
    base: u64,
    image: &PeImageInfo,
    path: &str,
    imports: &WxeLoadContext,
) -> Result<u32, &'static str> {
    let count = imports.modules.len() + 1;
    let mut data = alloc::vec![0u8; HEADER + ENTRY * count];
    data[..4].copy_from_slice(&(HEADER as u32).to_le_bytes());
    data[4] = 1;
    link(&mut data, base, 0, 0..count);
    link(&mut data, base, 1, 0..count);
    // The EXE is not a DllMain target. Import indexes omit the main image.
    link(&mut data, base, 2, imports.init_order.iter().map(|i| i + 1));
    let images = core::iter::once((path, image))
        .chain(imports.modules.iter().map(|m| (m.path.as_str(), &m.info)));
    for (i, (path, info)) in images.enumerate() {
        let at = HEADER + i * ENTRY;
        put64(&mut data, at + 0x30, info.image_base);
        if info.entry_rva != 0 {
            put64(
                &mut data,
                at + 0x38,
                info.image_base + info.entry_rva as u64,
            );
        }
        data[at + 0x40..at + 0x44].copy_from_slice(&info.size_of_image.to_le_bytes());
        let path = native_to_windows_image_path(path);
        let short = windows_basename(&path);
        let start = data.len();
        for ch in path.encode_utf16() {
            data.extend_from_slice(&ch.to_le_bytes());
        }
        let bytes = data.len() - start;
        if bytes > u16::MAX as usize - 2 {
            return Err("wxe: module path too long for loader data");
        }
        let suffix = short.encode_utf16().count() * 2;
        data.extend_from_slice(&[0, 0]);
        name(&mut data, at + 0x48, base + start as u64, bytes as u16);
        name(
            &mut data,
            at + 0x58,
            base + (start + bytes - suffix) as u64,
            suffix as u16,
        );
    }
    // Place an aligned Win64 RTL_CRITICAL_SECTION after the module names.
    // User-mode loader calls publish ownership and recursion. No kernel
    // synchronization depends on the contents of this user-writable record.
    let lock = data.len().next_multiple_of(8);
    data.resize(lock + 40, 0);
    data[lock + 8..lock + 12].copy_from_slice(&u32::MAX.to_le_bytes());
    let pages = virtual_mem::map_pages_range_in_pd(
        pd,
        VirtAddr::new(base),
        (data.len() as u64).div_ceil(PAGE_SIZE),
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )?;
    copy_to_user_pd(pd, base, &data);
    copy_to_user_pd(pd, WXE_PEB_BASE + 0x18, &base.to_le_bytes());
    copy_to_user_pd(
        pd,
        WXE_PEB_BASE + 0x110,
        &(base + lock as u64).to_le_bytes(),
    );
    Ok(pages)
}
