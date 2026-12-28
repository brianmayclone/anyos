//! Start of an x64 program on ARM64, see docs/arm64/translated-loader.md. The
//! program and its libraries are mapped as on x86-64. In place of its entry
//! point an ARM64 program starts that runs it. That one belongs to no module
//! list, has a stack of its own and shares nothing but the TEB.
use super::*;
use crate::memory::vma;

/// Only from the system folder, where programs cannot write.
const HOST: &str = "/System/Library/WXE/translator/x64start.exe";

/// The stack of the ARM64 program. A page below it stays empty.
const STACK_PAGES: u64 = 256;

/// Whether this image can run. Without the translator an x64 program is
/// refused like before, and so far also with it if the program needs DLLs. A
/// program of .NET alone has no entry point, and its runtime would be a DLL.
pub(super) fn can_run(info: &PeImageInfo) -> bool {
    info.import_size == 0 && info.entry_rva != 0 && crate::fs::vfs::stat(HOST).is_ok()
}

/// First instruction and stack pointer of the thread, and the pages it took.
/// `list` is what tls::install made: the libraries, then the program.
pub(super) fn first_thread(pd: PhysAddr, list: u64) -> Result<(u64, u64, u32), &'static str> {
    let mut data = image::program(HOST)?;
    let mut info = inspect_pe(&data, false)?;
    if info.is_dll || info.import_size != 0 || info.tls_size != 0 || info.entry_rva == 0 {
        return Err("wxe: the translator is damaged");
    }
    let image = map_pe_module_into_pd(&mut data, pd, &mut info)?;
    protect_pe_image(pd, &data, &info)?;

    let size = (STACK_PAGES + 1) * PAGE_SIZE;
    let bottom = vma::alloc_region64(pd, size).ok_or("wxe: no space for a stack")?;
    let stack = virtual_mem::map_pages_range_in_pd(
        pd,
        VirtAddr::new(bottom + PAGE_SIZE),
        STACK_PAGES,
        PAGE_WRITABLE | PAGE_USER | virtual_mem::page_nx_flag(),
        true,
    )?;
    crate::syscall::windows::host::install(
        pd.as_u64(),
        (info.image_base, info.image_base + u64::from(info.size_of_image)),
        (bottom + PAGE_SIZE, bottom + size),
    );
    // start_registers takes the first argument and the link from here.
    let top = bottom + size - 16;
    copy_to_user_pd(pd, top, &list.to_le_bytes());
    Ok((info.image_base + u64::from(info.entry_rva), top, image + stack))
}
