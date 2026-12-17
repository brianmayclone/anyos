//! AMD UEFI_ACPI_VFCT and VFCT_IMAGE_HEADER, as defined in AMD's atombios.h.
//! Only the VBIOS list participates. The optional library section is opaque.
use core::ops::Range;

const HEADER: usize = 76;
const IMAGE: usize = 28;
const MAX_ROM: usize = 128 * 1024;

fn word(b: &[u8], i: usize) -> u32 {
    u32::from_le_bytes(b[i..i + 4].try_into().unwrap())
}

/// Find a unique image. PCI IDs and subsystem IDs use config-space DWORD
/// order. Firmware on some boards omits both subsystem fields.
pub fn vbios(
    table: &[u8],
    bdf: [u8; 3],
    pci: u32,
    subsystem: u32,
) -> Result<Option<Range<usize>>, &'static str> {
    if !(HEADER..=256 * 1024).contains(&table.len())
        || &table[..4] != b"VFCT"
        || word(table, 4) as usize != table.len()
        || table.iter().fold(0u8, |a, b| a.wrapping_add(*b)) != 0
    {
        return Err("invalid table header or checksum");
    }
    let mut at = word(table, 52) as usize;
    let end = match word(table, 56) {
        0 => table.len(),
        n => n as usize,
    };
    if at < HEADER || end > table.len() || at >= end {
        return Err("invalid VBIOS list bounds");
    }
    let mut found = None;
    while at < end {
        let remain = &table[at..end];
        // Some implementations include a final empty image header.
        if remain.len() <= IMAGE && remain.iter().all(|v| *v == 0) {
            break;
        }
        let h = remain.get(..IMAGE).ok_or("short image header")?;
        let location = [word(h, 0), word(h, 4), word(h, 8)];
        let length = word(h, 24) as usize;
        if location[0] > 255
            || location[1] > 31
            || location[2] > 7
            || length == 0
            || length > remain.len() - IMAGE
        {
            return Err("invalid PCI coordinates or image size");
        }
        at += IMAGE;
        if location == bdf.map(u32::from) {
            if word(h, 12) != pci || (word(h, 16) != 0 && word(h, 16) != subsystem) {
                return Err("PCI identity mismatch");
            }
            if found.is_some() || !(512..=MAX_ROM).contains(&length) {
                return Err("ambiguous or unsupported ROM");
            }
            found = Some(at..at + length);
        }
        at += length;
    }
    Ok(found)
}
