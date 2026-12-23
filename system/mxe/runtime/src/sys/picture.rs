//! Decoders of anyOS for the pictures of programs. ImageIO calls them.
use libimage::types::ImageInfo;
use libimage::{bmp, gif, ico, jpeg, png, webp};
use std::ffi::c_int;

/// Larger pictures are refused, a file can claim any size.
const MAX_PIXELS: usize = 1 << 28;

fn probe(data: &[u8]) -> Option<ImageInfo> {
    if data.len() < 8 {
        return None;
    }
    let found = png::probe(data).or_else(|| jpeg::probe(data)).or_else(|| gif::probe(data)).or_else(|| webp::probe(data))
        .or_else(|| bmp::probe(data)).or_else(|| ico::probe(data))?;
    let pixels = found.width as usize * found.height as usize;
    (pixels > 0 && pixels <= MAX_PIXELS).then_some(found)
}

/// Writes width, height and format (1 BMP, 2 PNG, 3 JPEG, 4 GIF, 5 ICO, 6 WebP).
pub unsafe extern "C" fn mxe_picture_size(data: *const u8, len: usize, out: *mut u32) -> c_int {
    if data.is_null() {
        return 0;
    }
    let Some(i) = probe(std::slice::from_raw_parts(data, len)) else { return 0 };
    [i.width, i.height, i.format].iter().enumerate().for_each(|(n, v)| *out.add(n) = *v);
    1
}

/// Writes `count` pixels, alpha in the highest byte and not multiplied.
pub unsafe extern "C" fn mxe_picture_decode(data: *const u8, len: usize, out: *mut u32, count: usize) -> c_int {
    use libimage::types::*;
    if data.is_null() || out.is_null() {
        return 0;
    }
    let data = std::slice::from_raw_parts(data, len);
    let Some(info) = probe(data) else { return 0 };
    if count != info.width as usize * info.height as usize {
        return 0;
    }
    let out = std::slice::from_raw_parts_mut(out, count);
    let mut scratch = vec![0; info.scratch_needed as usize];
    let result = match info.format {
        FMT_PNG => png::decode(data, out, &mut scratch),
        FMT_JPEG => jpeg::decode(data, out, &mut scratch),
        FMT_GIF => gif::decode(data, out, &mut scratch),
        FMT_WEBP => webp::decode(data, out, &mut scratch),
        FMT_BMP => bmp::decode(data, out),
        FMT_ICO => ico::decode(data, out, &mut scratch),
        _ => ERR_UNSUPPORTED,
    };
    (result == ERR_OK) as c_int
}
