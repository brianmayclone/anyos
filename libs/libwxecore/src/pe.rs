use alloc::string::String;

const IMAGE_DOS_SIGNATURE: u16 = 0x5A4D;
const IMAGE_NT_SIGNATURE: u32 = 0x0000_4550;
const IMAGE_FILE_MACHINE_AMD64: u16 = 0x8664;
const IMAGE_FILE_DLL: u16 = 0x2000;
const IMAGE_NT_OPTIONAL_HDR32_MAGIC: u16 = 0x10B;
const IMAGE_NT_OPTIONAL_HDR64_MAGIC: u16 = 0x20B;

#[derive(Clone, Copy)]
pub struct PeInfo {
    pub machine: u16,
    pub sections: u16,
    pub optional_magic: u16,
    pub is_dll: bool,
    pub subsystem: u16,
    pub entry_rva: u32,
    pub image_base: u64,
    pub size_of_image: u32,
    pub import_rva: u32,
    pub import_size: u32,
    pub reloc_rva: u32,
    pub reloc_size: u32,
    pub tls_rva: u32,
    pub tls_size: u32,
    #[cfg(any(target_arch = "aarch64", test))]
    layout: arm64::Layout,
}

impl PeInfo {
    pub fn format_name(&self) -> &'static str {
        match self.optional_magic {
            IMAGE_NT_OPTIONAL_HDR32_MAGIC => "PE32",
            IMAGE_NT_OPTIONAL_HDR64_MAGIC => "PE32+",
            _ => "unknown",
        }
    }

    pub fn machine_name(&self) -> &'static str {
        match self.machine {
            IMAGE_FILE_MACHINE_AMD64 => "amd64",
            0x014c => "i386",
            0xaa64 => "arm64",
            _ => "unknown",
        }
    }

    pub fn subsystem_name(&self) -> &'static str {
        match self.subsystem {
            2 => "windows-gui",
            3 => "console",
            7 => "posix-cui",
            9 => "windows-ce-gui",
            10 => "efi-application",
            _ => "unknown",
        }
    }
    #[cfg(not(all(target_arch = "aarch64", target_os = "none")))]
    pub fn launchable_tier0(&self) -> bool {
        matches!(
            (self.machine, self.optional_magic),
            (IMAGE_FILE_MACHINE_AMD64, IMAGE_NT_OPTIONAL_HDR64_MAGIC)
                | (0x14c, IMAGE_NT_OPTIONAL_HDR32_MAGIC)
        )
            && !self.is_dll
            && matches!(self.subsystem, 2 | 3)
    }
}

pub fn inspect(data: &[u8]) -> Result<PeInfo, &'static str> {
    inspect_reader(|offset, buf| {
        let start = usize::try_from(offset).ok()?;
        buf.copy_from_slice(data.get(start..start.checked_add(buf.len())?)?);
        Some(())
    })
}

/// Read only the DOS, NT and optional headers. Neither e_lfanew nor an
/// installer payload determines how much memory the launcher allocates.
pub fn inspect_reader(
    mut read_at: impl FnMut(u64, &mut [u8]) -> Option<()>,
) -> Result<PeInfo, &'static str> {
    let mut dos = [0; 64];
    read_at(0, &mut dos).ok_or("file too small for DOS header")?;
    if read_u16(&dos, 0)? != IMAGE_DOS_SIGNATURE {
        return Err("missing MZ DOS signature");
    }
    let pe_offset = u64::from(read_u32(&dos, 0x3c)?);
    let mut nt = [0; 24];
    read_at(pe_offset, &mut nt).ok_or("PE header offset out of bounds")?;
    if read_u32(&nt, 0)? != IMAGE_NT_SIGNATURE {
        return Err("missing PE signature");
    }
    let machine = read_u16(&nt, 4)?;
    let sections = read_u16(&nt, 6)?;
    let optional_size = read_u16(&nt, 20)? as usize;
    let mut optional = alloc::vec![0; optional_size];
    read_at(pe_offset + 24, &mut optional).ok_or("optional header out of bounds")?;
    let header = optional.as_slice();
    let optional_magic = read_u16(header, 0)?;
    // NumberOfRvaAndSizes immediately precedes the data directories.
    // PE32 includes BaseOfData and has narrower image and stack fields.
    let data_dirs = match optional_magic {
        IMAGE_NT_OPTIONAL_HDR32_MAGIC => 96,
        IMAGE_NT_OPTIONAL_HDR64_MAGIC => 112,
        _ => return Err("unsupported PE optional header magic"),
    };
    if optional_size < data_dirs {
        return Err("optional header too small");
    }
    let count = read_u32(header, data_dirs - 4)?;
    if count as usize > (optional_size - data_dirs) / 8 {
        return Err("data directories exceed optional header");
    }
    let (import_rva, import_size) = read_data_dir(header, data_dirs, count, 1)?;
    let (reloc_rva, reloc_size) = read_data_dir(header, data_dirs, count, 5)?;
    let (tls_rva, tls_size) = read_data_dir(header, data_dirs, count, 9)?;

    Ok(PeInfo {
        machine,
        sections,
        optional_magic,
        is_dll: read_u16(&nt, 22)? & IMAGE_FILE_DLL != 0,
        subsystem: read_u16(header, 68)?,
        entry_rva: read_u32(header, 16)?,
        image_base: if optional_magic == IMAGE_NT_OPTIONAL_HDR32_MAGIC {
            read_u32(header, 28)? as u64
        } else {
            read_u64(header, 24)?
        },
        size_of_image: read_u32(header, 56)?,
        import_rva,
        import_size,
        reloc_rva,
        reloc_size,
        tls_rva,
        tls_size,
        #[cfg(any(target_arch = "aarch64", test))]
        layout: arm64::Layout::read(pe_offset, &nt, header, data_dirs, count)?,
    })
}

pub fn diagnose(data: &[u8]) -> String {
    describe(inspect(data))
}

pub fn describe(result: Result<PeInfo, &'static str>) -> String {
    match result {
        Ok(info) => {
            let mut out = String::new();
            out.push_str(info.format_name());
            out.push_str(if info.is_dll { " DLL\n" } else { " image\n" });
            out.push_str(&alloc::format!(
                "  machine: {} ({:#06x})\n",
                info.machine_name(),
                info.machine
            ));
            out.push_str(&alloc::format!("  sections: {}\n", info.sections));
            out.push_str(&alloc::format!(
                "  subsystem: {} ({})\n",
                info.subsystem_name(),
                info.subsystem
            ));
            out.push_str(&alloc::format!("  image-base: {:#x}\n", info.image_base));
            out.push_str(&alloc::format!("  entry-rva: {:#x}\n", info.entry_rva));
            out.push_str(&alloc::format!(
                "  size-of-image: {:#x}\n",
                info.size_of_image
            ));
            out.push_str(&alloc::format!(
                "  imports: rva={:#x} size={:#x}\n",
                info.import_rva,
                info.import_size
            ));
            out.push_str(&alloc::format!(
                "  relocations: rva={:#x} size={:#x}\n",
                info.reloc_rva,
                info.reloc_size
            ));
            out.push_str(&alloc::format!(
                "  tls: rva={:#x} size={:#x}\n",
                info.tls_rva,
                info.tls_size
            ));
            if info.launchable_tier0() {
                out.push_str("  wxe-tier0: candidate\n");
            } else {
                out.push_str("  wxe-tier0: unsupported\n");
            }
            out
        }
        Err(err) => alloc::format!("PE inspect failed: {}\n", err),
    }
}

fn read_data_dir(
    data: &[u8],
    data_dirs: usize,
    count: u32,
    index: usize,
) -> Result<(u32, u32), &'static str> {
    if count as usize <= index {
        return Ok((0, 0));
    }
    let off = data_dirs
        .checked_add(index * 8)
        .ok_or("data directory offset overflow")?;
    Ok((read_u32(data, off)?, read_u32(data, off + 4)?))
}

fn read_u16(data: &[u8], off: usize) -> Result<u16, &'static str> {
    let bytes = data.get(off..off + 2).ok_or("truncated u16")?;
    Ok(u16::from_le_bytes([bytes[0], bytes[1]]))
}

fn read_u32(data: &[u8], off: usize) -> Result<u32, &'static str> {
    let bytes = data.get(off..off + 4).ok_or("truncated u32")?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

fn read_u64(data: &[u8], off: usize) -> Result<u64, &'static str> {
    let bytes = data.get(off..off + 8).ok_or("truncated u64")?;
    Ok(u64::from_le_bytes([
        bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
    ]))
}

#[cfg(any(target_arch = "aarch64", test))]
#[path = "pe_arm64.rs"]
mod arm64;

#[cfg(any(target_arch = "aarch64", test))]
pub use arm64::{inspect_arm64, inspect_arm64_reader};

#[cfg(target_arch = "aarch64")]
pub use arm64::preflight_reader;
#[cfg(not(target_arch = "aarch64"))]
pub use inspect_reader as preflight_reader;

#[cfg(all(target_arch = "aarch64", target_os = "none"))]
impl PeInfo {
    pub fn launchable_tier0(&self) -> bool {
        self.machine == 0xaa64 && self.optional_magic == IMAGE_NT_OPTIONAL_HDR64_MAGIC
            && !self.is_dll && matches!(self.subsystem, 2 | 3)
    }
}
