//! Decoders of anyOS for the pictures of programs. ImageIO calls them.
use libimage::types::ImageInfo;
use libimage::{bmp, gif, ico, jpeg, png, tiff, webp};
use std::ffi::c_int;

/// Larger pictures are refused, a file can claim any size.
const MAX_PIXELS: usize = 1 << 28;

fn probe(data: &[u8]) -> Option<ImageInfo> {
    if data.len() < 8 {
        return None;
    }
    let found = png::probe(data).or_else(|| jpeg::probe(data)).or_else(|| gif::probe(data)).or_else(|| webp::probe(data))
        .or_else(|| bmp::probe(data)).or_else(|| ico::probe(data)).or_else(|| tiff::probe(data))?;
    fits(found)
}

fn fits(found: ImageInfo) -> Option<ImageInfo> {
    let pixels = found.width as usize * found.height as usize;
    (pixels > 0 && pixels <= MAX_PIXELS).then_some(found)
}

/// The number of pictures in a TIFF file.
pub unsafe extern "C" fn mxe_tiff_pages(data: *const u8, len: usize) -> usize {
    if data.is_null() { 0 } else { tiff::pages(std::slice::from_raw_parts(data, len)) }
}

/// Writes width, height and the pixels per inch (0 if unknown) of one of them.
pub unsafe extern "C" fn mxe_tiff_size(data: *const u8, len: usize, page: usize, out: *mut u32) -> c_int {
    if data.is_null() {
        return 0;
    }
    let data = std::slice::from_raw_parts(data, len);
    let Some(i) = tiff::probe_page(data, page).and_then(fits) else { return 0 };
    let dots = tiff::resolution(data, page).unwrap_or(0);
    [i.width, i.height, dots].iter().enumerate().for_each(|(n, v)| *out.add(n) = *v);
    1
}

/// Like `mxe_picture_decode`, for one of them.
pub unsafe extern "C" fn mxe_tiff_decode(data: *const u8, len: usize, page: usize, out: *mut u32, count: usize) -> c_int {
    if data.is_null() || out.is_null() {
        return 0;
    }
    let out = std::slice::from_raw_parts_mut(out, count);
    (tiff::decode_page(std::slice::from_raw_parts(data, len), page, out) == libimage::types::ERR_OK) as c_int
}

/// Writes width, height and format (1 BMP, 2 PNG, 3 JPEG, 4 GIF, 5 ICO, 6 WebP, 7 TIFF).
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
        FMT_TIFF => tiff::decode(data, out, &mut scratch),
        FMT_BMP => bmp::decode(data, out),
        FMT_ICO => ico::decode(data, out, &mut scratch),
        _ => ERR_UNSUPPORTED,
    };
    (result == ERR_OK) as c_int
}
