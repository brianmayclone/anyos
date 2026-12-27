// Common ACPI root and SDT readers. Included in the platform module so
// read_physical and find_root_table use its mapping and boot policy.
pub(super) const SDT_HEADER_SIZE: usize = 36;
const MAX_SDT_SIZE: usize = 4 * 1024 * 1024;
const MAX_ROOT_TABLES: usize = 1024;

fn checksum_valid(bytes: &[u8]) -> bool {
    bytes.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)) == 0
}

pub(super) fn read_sdt_header(phys: u64) -> Option<[u8; SDT_HEADER_SIZE]> {
    let mut header = [0; SDT_HEADER_SIZE];
    read_physical(phys, &mut header)?;
    let length = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
    (SDT_HEADER_SIZE..=MAX_SDT_SIZE).contains(&length).then_some(header)
}

pub(super) fn read_sdt(phys: u64, header: &[u8; SDT_HEADER_SIZE], limit: usize) -> Option<Vec<u8>> {
    let length = u32::from_le_bytes(header[4..8].try_into().ok()?) as usize;
    if length > limit {
        return None;
    }
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(length).ok()?;
    bytes.resize(length, 0);
    read_physical(phys, &mut bytes)?;
    if !bytes.starts_with(header) || !checksum_valid(&bytes) {
        return None;
    }
    Some(bytes)
}

/// Return validated firmware root entries in table order, including duplicate
/// address references for callers that must reject ambiguous platform tables.
pub(super) fn root_entries(hint: u32) -> Option<(u64, Vec<u64>)> {
    let (rsdp, root_phys, entry_size) = find_root_table(hint)?;
    let header = read_sdt_header(root_phys)?;
    let signature = if entry_size == 8 { b"XSDT" } else { b"RSDT" };
    if &header[..4] != signature {
        return None;
    }
    let root = read_sdt(root_phys, &header, SDT_HEADER_SIZE + MAX_ROOT_TABLES * entry_size)?;
    let entries = &root[SDT_HEADER_SIZE..];
    if entries.len() % entry_size != 0 {
        return None;
    }
    crate::serial_verbose_println!(
        "  ACPI: RSDP found, {} at {:#x}",
        if entry_size == 8 { "XSDT" } else { "RSDT" },
        root_phys
    );

    let mut addresses = Vec::new();
    addresses.try_reserve_exact(entries.len() / entry_size).ok()?;
    for entry in entries.chunks_exact(entry_size) {
        let phys = if entry_size == 8 {
            u64::from_le_bytes(entry.try_into().ok()?)
        } else {
            u32::from_le_bytes(entry.try_into().ok()?) as u64
        };
        addresses.push(phys);
    }
    Some((rsdp, addresses))
}

/// Prefer the extended ACPI root when the RSDP advertises one.
fn root_at(phys: u64) -> Option<(u64, u64, usize)> {
    let mut legacy = [0; 20];
    read_physical(phys, &mut legacy)?;
    if &legacy[..8] != b"RSD PTR " || !checksum_valid(&legacy) {
        return None;
    }
    let rsdt = u32::from_le_bytes(legacy[16..20].try_into().ok()?) as u64;
    if legacy[15] >= 2 {
        let mut extended = [0; 36];
        read_physical(phys, &mut extended)?;
        if !extended.starts_with(&legacy) {
            return None;
        }
        let length = u32::from_le_bytes(extended[20..24].try_into().ok()?) as usize;
        if !(36..=4096).contains(&length) {
            return None;
        }
        let mut bytes = Vec::new();
        bytes.try_reserve_exact(length).ok()?;
        bytes.resize(length, 0);
        read_physical(phys, &mut bytes)?;
        if !bytes.starts_with(&extended) || !checksum_valid(&bytes) {
            return None;
        }
        let xsdt = u64::from_le_bytes(extended[24..32].try_into().ok()?);
        if xsdt != 0 {
            return Some((phys, xsdt, 8));
        }
    }
    (rsdt != 0).then_some((phys, rsdt, 4))
}
