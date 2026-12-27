//! Structural preflight for native Windows ARM64 PE32+ files. This is not
//! a loader. In particular it does not apply fixups, walk import names or
//! decode unwind programs. ARM64EC and ARM64X are different machine types.
use super::{
    inspect_reader, read_data_dir, read_u16, read_u32, PeInfo,
    IMAGE_NT_OPTIONAL_HDR64_MAGIC,
};

const IMAGE_FILE_MACHINE_ARM64: u16 = 0xaa64;
const EXECUTABLE_IMAGE: u16 = 0x0002;
const MACHINE_32BIT: u16 = 0x0100;
const MEM_EXECUTE: u32 = 0x2000_0000;
const SECTION_SIZE: u64 = 40;

pub fn inspect_arm64(data: &[u8]) -> Result<PeInfo, &'static str> {
    inspect_arm64_reader(|offset, buf| {
        let start = usize::try_from(offset).ok()?;
        buf.copy_from_slice(data.get(start..start.checked_add(buf.len())?)?);
        Some(())
    })
}

/// Check bounded records and probe the last byte of each raw range. A large
/// installer overlay never needs to be read or allocated.
pub fn inspect_arm64_reader(
    read_at: impl FnMut(u64, &mut [u8]) -> Option<()>,
) -> Result<PeInfo, &'static str> {
    let info = preflight_reader(read_at)?;
    if info.machine != IMAGE_FILE_MACHINE_ARM64 {
        return Err("expected a Windows ARM64 image");
    }
    Ok(info)
}

/// Retain the checked header fields, never reread a potentially changed
/// file header between generic inspection and the ARM64 section checks.
#[derive(Clone, Copy)]
pub(super) struct Layout {
    pe_offset: u64,
    table: u64,
    characteristics: u16,
    headers: u32,
    alignment: u32,
    file_alignment: u32,
    dirs: [(u32, u32); 16],
}

impl Layout {
    pub(super) fn read(
        pe_offset: u64,
        nt: &[u8],
        header: &[u8],
        data_dirs: usize,
        count: u32,
    ) -> Result<Self, &'static str> {
        let mut dirs = [(0, 0); 16];
        for (index, dir) in dirs.iter_mut().enumerate() {
            *dir = read_data_dir(header, data_dirs, count, index)?;
        }
        Ok(Self {
            pe_offset,
            table: pe_offset + 24 + header.len() as u64,
            characteristics: read_u16(nt, 22)?,
            headers: read_u32(header, 60)?,
            alignment: read_u32(header, 32)?,
            file_alignment: read_u32(header, 36)?,
            dirs,
        })
    }
}

/// Intel files retain the existing header-only inspection.
pub fn preflight_reader(
    mut read_at: impl FnMut(u64, &mut [u8]) -> Option<()>,
) -> Result<PeInfo, &'static str> {
    let info = inspect_reader(&mut read_at)?;
    if info.machine != IMAGE_FILE_MACHINE_ARM64 {
        return Ok(info);
    }
    let Layout { pe_offset, table, characteristics, headers, alignment, file_alignment, dirs } = info.layout;
    if info.optional_magic != IMAGE_NT_OPTIONAL_HDR64_MAGIC
        || characteristics & (EXECUTABLE_IMAGE | MACHINE_32BIT) != EXECUTABLE_IMAGE
        || !matches!(info.subsystem, 2 | 3)
    {
        return Err("expected an ARM64 PE32+ Windows GUI or console image");
    }
    if pe_offset < 64 || !(1..=96).contains(&info.sections) {
        return Err("invalid ARM64 PE header or section count");
    }
    if !alignment.is_power_of_two()
        || !file_alignment.is_power_of_two()
        || file_alignment > alignment
        || (alignment < 4096 && file_alignment != alignment)
        || (alignment >= 4096 && !(512..=65536).contains(&file_alignment))
        || headers % file_alignment != 0
        || info.size_of_image % alignment != 0
        || info.image_base % 65536 != 0
        || info.image_base.checked_add(u64::from(info.size_of_image)).is_none()
        || table + SECTION_SIZE * u64::from(info.sections) > u64::from(headers)
        || headers > info.size_of_image
    {
        return Err("invalid ARM64 image size or alignment");
    }
    read_at(u64::from(headers - 1), &mut [0]).ok_or("truncated ARM64 headers")?;
    let mut directories = [false; 16];
    let mut certificates = None;
    for index in 0..directories.len() {
        let (rva, size) = dirs[index];
        // Certificates use a file offset. Global pointer can have zero size.
        if size == 0 {
            continue;
        }
        if index == 4 {
            let end = rva.checked_add(size).ok_or("certificate range overflow")?;
            if rva < headers || rva % 8 != 0 || size < 8 {
                return Err("invalid certificate file range");
            }
            read_at(u64::from(end - 1), &mut [0]).ok_or("truncated certificates")?;
            certificates = Some((rva, end));
            continue;
        }
        if rva == 0 || rva.checked_add(size).is_none_or(|end| end > info.size_of_image) {
            return Err("ARM64 data directory outside image");
        }
        if index == 3 && (size % 8 != 0 || rva % 4 != 0) {
            return Err("invalid ARM64 exception directory");
        }
        directories[index] = rva + size > headers;
    }

    let mut ranges = alloc::vec::Vec::with_capacity(info.sections as usize + 1);
    ranges.extend(certificates);
    let mut previous_end = headers;
    let mut entry_ok = info.is_dll && info.entry_rva == 0;
    for i in 0..u64::from(info.sections) {
        let mut section = [0; 40];
        read_at(table + i * SECTION_SIZE, &mut section).ok_or("truncated ARM64 section table")?;
        let virtual_size = read_u32(&section, 8)?;
        let rva = read_u32(&section, 12)?;
        let raw_size = read_u32(&section, 16)?;
        let raw = read_u32(&section, 20)?;
        let flags = read_u32(&section, 36)?;
        let end = rva.checked_add(virtual_size.max(raw_size)).ok_or("ARM64 section overflow")?;
        if rva < previous_end || rva % alignment != 0 || end > info.size_of_image {
            return Err("invalid ARM64 section range");
        }
        previous_end = end;
        if raw_size == 0 {
            continue;
        }
        if raw < headers || raw % file_alignment != 0 || raw_size % file_alignment != 0 {
            return Err("invalid ARM64 raw section alignment");
        }
        let raw_end = raw.checked_add(raw_size).ok_or("ARM64 raw section overflow")?;
        if ranges.iter().any(|&(start, end)| raw < end && start < raw_end) {
            return Err("overlapping ARM64 file ranges");
        }
        ranges.push((raw, raw_end));
        read_at(u64::from(raw_end - 1), &mut [0]).ok_or("truncated ARM64 section")?;
        let backed = if virtual_size == 0 { raw_size } else { raw_size.min(virtual_size) };
        if flags & MEM_EXECUTE != 0 && info.entry_rva % 4 == 0 && info.entry_rva >= rva
            && info.entry_rva.checked_add(4).is_some_and(|e| e <= rva + backed)
        {
            entry_ok = true;
        }
        for (index, pending) in directories.iter_mut().enumerate() {
            if *pending {
                let (start, size) = dirs[index];
                if start >= rva && start + size <= rva + backed {
                    *pending = false;
                }
            }
        }
    }
    if !entry_ok {
        return Err("ARM64 entry is not a file-backed executable instruction");
    }
    if directories.contains(&true) {
        return Err("ARM64 directory is not backed by a section");
    }
    Ok(info)
}
