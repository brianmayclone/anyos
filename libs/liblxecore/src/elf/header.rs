pub(super) const EI_CLASS: usize = 4;
pub(super) const ELFCLASS32: u8 = 1;
pub(super) const ELFCLASS64: u8 = 2;
pub(super) const EI_DATA: usize = 5;
pub(super) const ELFDATA2LSB: u8 = 1;
pub(super) const ET_DYN: u16 = 3;
pub(super) const PT_INTERP: u32 = 3;
pub(super) const ELF64_E_TYPE: usize = 16;
pub(super) const ELF64_E_ENTRY: usize = 24;
pub(super) const ELF64_E_PHOFF: usize = 32;
pub(super) const ELF64_E_PHENTSIZE: usize = 54;
pub(super) const ELF64_E_PHNUM: usize = 56;
pub(super) const ELF64_PH_TYPE: usize = 0;
pub(super) const ELF64_PH_OFFSET: usize = 8;
pub(super) const ELF64_PH_FILESZ: usize = 32;
pub(super) const ELF64_PH_SIZE: usize = 56;

pub(super) fn read_u16(data: &[u8], off: usize) -> Option<u16> {
    if off + 2 > data.len() {
        return None;
    }
    Some(u16::from_le_bytes([data[off], data[off + 1]]))
}

pub(super) fn read_u32(data: &[u8], off: usize) -> Option<u32> {
    if off + 4 > data.len() {
        return None;
    }
    Some(u32::from_le_bytes([
        data[off],
        data[off + 1],
        data[off + 2],
        data[off + 3],
    ]))
}

pub(super) fn read_u64(data: &[u8], off: usize) -> Option<u64> {
    if off + 8 > data.len() {
        return None;
    }
    Some(u64::from_le_bytes([
        data[off],
        data[off + 1],
        data[off + 2],
        data[off + 3],
        data[off + 4],
        data[off + 5],
        data[off + 6],
        data[off + 7],
    ]))
}

/// Offsets shared by file diagnostics and in-memory imports.
pub(super) fn width(i386: bool, data: &[u8], off: usize) -> Option<u64> {
    if i386 {
        read_u32(data, off).map(u64::from)
    } else {
        read_u64(data, off)
    }
}

pub(super) struct Layout {
    pub i386: bool,
    pub phoff: u64,
    pub phentsize: usize,
    pub table_len: usize,
}

pub(super) fn layout(data: &[u8]) -> Option<Layout> {
    if data.len() < 52 || &data[..4] != b"\x7FELF" || data[EI_DATA] != ELFDATA2LSB {
        return None;
    }
    let i386 = match (data[EI_CLASS], read_u16(data, 18)?) {
        (ELFCLASS32, 3) => true,
        (ELFCLASS64, 62) if data.len() >= 64 => false,
        _ => return None,
    };
    let phoff = width(i386, data, if i386 { 28 } else { ELF64_E_PHOFF })?;
    let phentsize = read_u16(data, if i386 { 42 } else { ELF64_E_PHENTSIZE })? as usize;
    let phnum = read_u16(data, if i386 { 44 } else { ELF64_E_PHNUM })? as usize;
    let min_size = if i386 { 32 } else { ELF64_PH_SIZE };
    let table_len = phentsize.checked_mul(phnum)?;
    if phentsize < min_size || phnum == 0 || table_len > 65536 {
        return None;
    }

    Some(Layout {
        i386,
        phoff,
        phentsize,
        table_len,
    })
}

/// Check a local import before setup. This covers the loadable bytes and
/// entry point, not dependencies or whether the application can run.
pub fn is_x86_64_executable(data: &[u8]) -> bool {
    executable_entry(data).is_some()
}

fn executable_entry(data: &[u8]) -> Option<u64> {
    const ET_EXEC: u16 = 2;
    const PT_LOAD: u32 = 1;
    const PF_X: u32 = 1;
    let h = layout(data)?;
    let entry = read_u64(data, ELF64_E_ENTRY)?;
    if h.i386
        || !matches!(read_u16(data, ELF64_E_TYPE)?, ET_EXEC | ET_DYN)
        || data[6] != 1
        || read_u32(data, 20)? != 1
        || read_u16(data, 52)? != 64
        || h.phoff < 64
        || h.phentsize != ELF64_PH_SIZE
        || entry == 0
    {
        return None;
    }
    let start = usize::try_from(h.phoff).ok()?;
    let table = data.get(start..start.checked_add(h.table_len)?)?;
    let mut found = false;
    for ph in table.chunks_exact(h.phentsize) {
        let kind = read_u32(ph, ELF64_PH_TYPE)?;
        if !matches!(kind, PT_LOAD | PT_INTERP) {
            continue;
        }
        let offset = read_u64(ph, ELF64_PH_OFFSET)?;
        let size = read_u64(ph, ELF64_PH_FILESZ)?;
        if offset.checked_add(size)? > data.len() as u64 {
            return None;
        }
        if kind == PT_LOAD {
            let address = read_u64(ph, 16)?;
            let memory = read_u64(ph, 40)?;
            address.checked_add(memory)?;
            if size > memory {
                return None;
            }
            let end = address.checked_add(size)?;
            found |= read_u32(ph, 4)? & PF_X != 0 && (address..end).contains(&entry);
        }
    }
    found.then_some(entry)
}
