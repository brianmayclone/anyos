//! AMD64 and i386 PE base relocations. The loader owns a fresh file buffer per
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
    file_offset: impl FnMut(&[u8], u32, usize) -> Option<usize>,
) -> Result<(), &'static str> {
    apply_image(data, directory, delta, image_size, false, file_offset)
}

pub(super) fn apply_image(
    data: &mut [u8],
    directory: core::ops::Range<usize>,
    delta: u64,
    image_size: u32,
    i386: bool,
    mut file_offset: impl FnMut(&[u8], u32, usize) -> Option<usize>,
) -> Result<(), &'static str> {
    apply_loaded(data, directory, delta, image_size, i386, |data, rva, len| file_offset(data, rva, len).map(Some))
}

/// The same for an image of which only a part is loaded. `place` returns
/// `Some(None)` for an address in the rest and remembers it.
pub(super) fn apply_loaded(
    data: &mut [u8],
    directory: core::ops::Range<usize>,
    delta: u64,
    image_size: u32,
    i386: bool,
    mut place: impl FnMut(&[u8], u32, usize) -> Option<Option<usize>>,
) -> Result<(), &'static str> {
    let width = if i386 { 4 } else { 8 };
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
                DIR64 if !i386 => {}
                3 if i386 => {} // IMAGE_REL_BASED_HIGHLOW
                _ => return Err("wxe: unsupported PE base relocation type"),
            }
            let rva = page + u32::from(item & 0xfff);
            if rva.checked_add(width).is_none_or(|end| end > image_size) {
                return Err(INVALID);
            }
            let Some(start) = place(data, rva, width as usize).ok_or(INVALID)? else { continue };
            let end = start.checked_add(width as usize).ok_or(INVALID)?;
            if start < directory.end && end > directory.start {
                return Err(INVALID);
            }
            let target = data.get_mut(start..end).ok_or(INVALID)?;
            if i386 {
                let value = u32::from_le_bytes(target[..].try_into().unwrap());
                target.copy_from_slice(&value.wrapping_add(delta as u32).to_le_bytes());
            } else {
                let value = u64::from_le_bytes(target[..].try_into().unwrap());
                target.copy_from_slice(&value.wrapping_add(delta).to_le_bytes());
            }
        }
        pos += size;
    }
    Ok(())
}
