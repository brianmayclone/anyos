//! Validate the on-disk layout without creating references to untrusted
//! structs. KDRV v2 accepts either call ABI. Its export pointer fields
//! are offsets from the header page, with position-independent module code.
use super::abi::{DriverExports, KDRV_ABI_VERSION};

pub const PAGE: usize = 4096;

pub struct Layout {
    pub abi: u32,
    pub pages: usize,
    pub code_pages: usize,
    pub exports: usize,
    pub name: Option<core::ops::Range<usize>>,
}

pub fn prepare(data: &mut [u8], base: u64, limit: u64) -> Result<Layout, &'static str> {
    if data.len() < PAGE || &data[..4] != b"KDRV" {
        return Err("invalid KDRV header");
    }
    let field = |i| u32::from_le_bytes(data[i..i + 4].try_into().unwrap()) as usize;
    let version = field(4);
    let abi = field(8) as u32;
    if !matches!(
        (version, abi),
        (1 | 2, KDRV_ABI_VERSION) | (2, super::abi::ABI_V2)
    ) || field(12) != 0
    {
        return Err("unsupported KDRV version, ABI or flags");
    }
    let exports = u64::from_le_bytes(data[16..24].try_into().unwrap()) as usize;
    let code_pages = field(24);
    let stored_pages = 1 + code_pages + field(28);
    let pages = stored_pages + field(32);
    // All page counts on disk are u32, the loader is x86-64 only.
    if code_pages == 0 || data.len() != stored_pages * PAGE {
        return Err("inconsistent KDRV file size");
    }
    if (pages * PAGE) as u64 > limit.saturating_sub(base) {
        return Err("KDRV address space exhausted");
    }
    if exports < PAGE
        || exports % core::mem::align_of::<DriverExports>() != 0
        || exports > data.len() - core::mem::size_of::<DriverExports>()
    {
        return Err("invalid KDRV export table");
    }
    let mut name = None;
    for offset in [0, 16, 24, 32, 40, 48] {
        let start = exports + offset;
        let raw = u64::from_le_bytes(data[start..start + 8].try_into().unwrap());
        if offset == 0 && raw == 0 {
            continue;
        }
        let rel = if version == 2 {
            raw
        } else {
            raw.checked_sub(base)
                .ok_or("absolute KDRV address below base")?
        } as usize;
        if !(PAGE..data.len()).contains(&rel) {
            return Err("KDRV address outside stored pages");
        }
        if offset == 0 {
            let bytes = &data[rel..data.len().min(rel + 65)];
            let len = bytes
                .iter()
                .position(|&b| b == 0)
                .ok_or("unterminated KDRV name")?;
            if len == 0 || core::str::from_utf8(&bytes[..len]).is_err() {
                return Err("invalid KDRV name");
            }
            name = Some(rel..rel + len);
        } else if rel >= (1 + code_pages) * PAGE {
            return Err("KDRV callback outside code");
        }
        if version == 2 {
            data[start..start + 8].copy_from_slice(&(base + rel as u64).to_le_bytes());
        }
    }
    Ok(Layout {
        abi,
        pages,
        code_pages,
        exports,
        name,
    })
}
