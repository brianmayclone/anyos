//! AMD64 PE base relocations. The loader owns a fresh file buffer per
//! process. Update that copy before mapping so TLS and callback parsing
//! see the same addresses as the image in user space.
const INVALID: &str = "wxe: invalid PE base relocation";
const ABSOLUTE: u16 = 0;
const DIR64: u16 = 10;

pub(super) fn apply(
    data: &mut [u8],
    directory: core::ops::Range<usize>,
    delta: u64,
    image_size: u32,
    mut file_offset: impl FnMut(&[u8], u32, usize) -> Option<usize>,
) -> Result<(), &'static str> {
    if directory.len() < 8 || directory.end > data.len() {
        return Err(INVALID);
    }
    let mut pos = directory.start;
    while pos < directory.end {
        if directory.end - pos < 8 {
            return Err(INVALID);
        }
        let page = u32::from_le_bytes(data[pos..pos + 4].try_into().unwrap());
        let size = u32::from_le_bytes(data[pos + 4..pos + 8].try_into().unwrap()) as usize;
        if page & 0xfff != 0
            || page >= image_size
            || size < 8
            || size % 4 != 0
            || size > directory.end - pos
        {
            return Err(INVALID);
        }
        for entry in (pos + 8..pos + size).step_by(2) {
            let item = u16::from_le_bytes([data[entry], data[entry + 1]]);
            match item >> 12 {
                ABSOLUTE => continue, // alignment padding
                DIR64 => {}
                _ => return Err("wxe: unsupported PE base relocation type"),
            }
            let rva = page + u32::from(item & 0xfff);
            if rva.checked_add(8).is_none_or(|end| end > image_size) {
                return Err(INVALID);
            }
            let start = file_offset(data, rva, 8).ok_or(INVALID)?;
            let end = start.checked_add(8).ok_or(INVALID)?;
            if start < directory.end && end > directory.start {
                return Err(INVALID);
            }
            let target = data.get_mut(start..end).ok_or(INVALID)?;
            let value = u64::from_le_bytes(target[..].try_into().unwrap());
            target.copy_from_slice(&value.wrapping_add(delta).to_le_bytes());
        }
        pos += size;
    }
    Ok(())
}
