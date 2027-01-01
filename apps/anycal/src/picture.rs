//! A picture as text, for the clipboard.
use alloc::{string::String, vec::Vec};

/// `data:image/png;base64,…` of pixels as 0xAARRGGBB, without their alpha.
pub fn data_uri(width: u32, height: u32, pixels: &[u32]) -> String {
    let mut out = String::from("data:image/png;base64,");
    base64(&png(width, height, pixels), &mut out);
    out
}

/// The same of a file as it is.
pub fn file_uri(kind: &str, data: &[u8]) -> String {
    let mut out = alloc::format!("data:{kind};base64,");
    base64(data, &mut out);
    out
}

pub fn png(width: u32, height: u32, pixels: &[u32]) -> Vec<u8> {
    let mut rows = Vec::with_capacity(pixels.len() * 3 + height as usize);
    for row in pixels.chunks_exact(width.max(1) as usize) {
        // No filter
        rows.push(0);
        rows.extend(row.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8]));
    }
    let data = libzip::zlib::zlib_compress(&rows);

    let mut head = Vec::new();
    head.extend(width.to_be_bytes());
    head.extend(height.to_be_bytes());
    // 8 bits each for red, green and blue
    head.extend([8, 2, 0, 0, 0]);
    let mut out = Vec::from(*b"\x89PNG\r\n\x1a\n");
    for (name, content) in [(b"IHDR", &head), (b"IDAT", &data), (b"IEND", &Vec::new())] {
        out.extend((content.len() as u32).to_be_bytes());
        let start = out.len();
        out.extend(name);
        out.extend(content);
        let sum = libzip::crc32::crc32(&out[start..]);
        out.extend(sum.to_be_bytes());
    }
    out
}

fn base64(data: &[u8], out: &mut String) {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    out.reserve(data.len().div_ceil(3) * 4);
    for part in data.chunks(3) {
        let bits = (part[0] as u32) << 16 | (*part.get(1).unwrap_or(&0) as u32) << 8 | *part.get(2).unwrap_or(&0) as u32;
        for n in 0..4 {
            out.push(if n <= part.len() { LETTERS[(bits >> (18 - 6 * n) & 63) as usize] as char } else { '=' });
        }
    }
}
