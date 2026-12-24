//! Map IL-only PE32 assemblies for a Win64 runtime. The runtime reads the
//! original PE headers and CLI metadata at their RVAs. No native i386 code,
//! entry point, relocation, TLS callback or import is run by this path.
use super::*;

const BAD: &str = "wxe: invalid or incompatible managed image";

/// The startup library of .NET Framework and the function that runs the main
/// image of the process.
pub(super) const SHIM: &str = "mscoree.dll";
pub(super) const ENTRY: &str = "_CorExeMain";

/// The shim is always there. It needs an installed runtime behind it.
pub(super) fn installed() -> bool {
    let runtime = alloc::format!(
        "{}/Windows/Microsoft.NET/Framework64/v4.0.30319/mscoreei.dll",
        super::WXE_DRIVE_C_ROOT
    );
    [super::wxe_system32_path(SHIM), runtime].iter().all(|path| crate::fs::vfs::get_permissions(path).is_ok())
}

/// True for a program that cannot start by itself in a 64-bit process: AnyCPU
/// images in PE32 format, and 64-bit ones without a native entry point.
pub(super) fn needs_shim(data: &[u8], info: &PeImageInfo) -> bool {
    if info.i386 {
        return validate(data, info).is_ok();
    }
    let cli = || -> Option<u32> {
        let optional = read_u32(data, 0x3c).ok()? as usize + 24;
        let count = read_u32(data, optional + 108).ok()?;
        let (rva, bytes) = read_data_dir(data, optional + 112, count, 14).ok()?;
        if rva == 0 || bytes < 72 {
            return None;
        }
        read_u32(data, rva_to_file_offset(data, info, rva, 72)? + 16).ok()
    };
    info.entry_rva == 0 && cli().is_some_and(|flags| flags & 1 != 0)
}

/// Place the image like a 64-bit program. The runtime reads the unchanged
/// headers and metadata. Nothing in it is imported, relocated or executed.
pub(super) fn as_main_image(info: &mut PeImageInfo) {
    if info.i386 {
        info.i386 = false;
        info.image_base = 0x1_4000_0000;
    }
    (info.import_rva, info.import_size) = (0, 0);
    (info.reloc_rva, info.reloc_size) = (0, 0);
}

pub(super) fn validate(data: &[u8], info: &PeImageInfo) -> Result<(), &'static str> {
    let optional = read_u32(data, 0x3c)? as usize + 24;
    let count = read_u32(data, optional + 92)?;
    let (rva, bytes) = read_data_dir(data, optional + 96, count, 14)?;
    if !info.i386 || rva == 0 || bytes < 72 || info.export_rva != 0 || info.tls_rva != 0 {
        return Err(BAD);
    }
    let headers = info.size_of_headers as usize;
    if headers < info.sections_offset + info.section_count as usize * 40 || headers > data.len() {
        return Err(BAD);
    }
    // Require one unambiguous virtual layout before reading the CLR header.
    let mut end = headers as u64;
    for i in 0..info.section_count as usize {
        let s = parse_section(data, info.sections_offset + i * 40)?;
        if (s.virtual_address as u64) < end || (s.raw_size != 0 && (s.raw_ptr as usize) < headers) {
            return Err(BAD);
        }
        end = s.virtual_address as u64 + s.virtual_size.max(s.raw_size) as u64;
    }
    let cli = rva_to_file_offset(data, info, rva, bytes as usize).ok_or(BAD)?;
    let flags = read_u32(data, cli + 16)?;
    // ILONLY, optionally STRONGNAMESIGNED and TRACKDEBUGDATA. Reject
    // 32BITREQUIRED, native entry points and managed native images.
    if !(72..=bytes).contains(&read_u32(data, cli)?)
        || flags & !0x10008 != 1
        || read_u64(data, cli + 64)? != 0
    {
        return Err(BAD);
    }
    let meta = read_u32(data, cli + 8)?;
    let size = read_u32(data, cli + 12)?;
    let root = rva_to_file_offset(data, info, meta, size as usize).ok_or(BAD)?;
    if size < 20 || read_u32(data, root)? != u32::from_le_bytes(*b"BSJB") {
        return Err(BAD);
    }
    Ok(())
}

pub(super) fn load(
    pd: PhysAddr,
    path: &str,
    data: &[u8],
    info: PeImageInfo,
) -> Result<(crate::syscall::windows::WxeProcessModuleInit, u64), &'static str> {
    validate(data, &info)?;
    place(pd, path, data, info)
}

/// Map metadata at any free address. Nothing in the image can be executed.
pub(super) fn place(
    pd: PhysAddr,
    path: &str,
    data: &[u8],
    mut info: PeImageInfo,
) -> Result<(crate::syscall::windows::WxeProcessModuleInit, u64), &'static str> {
    use crate::memory::vma;
    if virtual_mem::page_nx_flag() == 0 {
        return Err("wxe: managed metadata requires NX");
    }
    let size = align_up(info.size_of_image as u64, PAGE_SIZE);
    let span = size + 65536 - PAGE_SIZE;
    let region = vma::alloc_region64(pd, span).ok_or("wxe: no space for managed image")?;
    let base = align_up(region, 65536);
    if (0..size / PAGE_SIZE)
        .any(|i| virtual_mem::is_mapped_in_pd(pd, VirtAddr::new(base + i * PAGE_SIZE)))
    {
        vma::free_region64(pd, region, span);
        return Err("wxe: managed image overlaps committed memory");
    }
    vma::free_region64(pd, region, base - region);
    vma::free_region64(pd, base + size, region + span - base - size);
    info.image_base = base;
    let pages = map_reserved_pe(data, pd, &info, base, size)?;
    if let Err(error) = protect_mapped_page_range(
        pd,
        base,
        size / PAGE_SIZE,
        PAGE_USER | virtual_mem::page_nx_flag(),
    ) {
        crate::syscall::handlers::discard_process_pages(base, base + size);
        vma::free_region64(pd, base, size);
        return Err(error);
    }
    crate::task::scheduler::adjust_current_user_pages(pages as i32);
    Ok((
        crate::syscall::windows::WxeProcessModuleInit {
            name: native_to_windows_image_path(path),
            base,
            size: info.size_of_image,
        },
        0,
    ))
}
