//! Inline image support for the `RichTextEditor`: image storage, Base64 and
//! decoding/scaling helpers.

use alloc::format;
use alloc::string::String;
use alloc::vec;
use alloc::vec::Vec;
use core::cell::RefCell;

/// Largest decoded image accepted (pixels).
const MAX_PIXELS: u64 = 16_000_000;
/// Decoded pixel data is downscaled to fit this box (memory).
const MAX_DECODED_SIDE: u32 = 1600;
/// Default display width limit (logical px) for newly inserted images.
const MAX_DISPLAY_W: u32 = 600;

/// One inline image: the original encoded file (sent as-is) plus decoded
/// pixels for display.
pub struct ImageData {
    pub mime: String,
    pub cid: String,
    /// Original encoded bytes (PNG/JPEG/GIF).
    pub data: Vec<u8>,
    /// Display size in logical pixels (also exported as width/height).
    pub dw: u32,
    pub dh: u32,
    /// The exact size in a document in twips, 0 = `dw` and `dh` count.
    pub twips: (u32, u32),
    /// Decoded pixel buffer size.
    pub pw: u32,
    pub ph: u32,
    pub pixels: Vec<u32>,
    /// Last scaled copy `(w, h, pixels)`.
    pub cache: RefCell<Option<(u32, u32, Vec<u32>)>>,
}

impl ImageData {
    /// Run `f` with the pixels scaled to `w`×`h`.
    pub fn with_scaled<R>(&self, w: u32, h: u32, f: impl FnOnce(&[u32]) -> R) -> R {
        if w == self.pw && h == self.ph {
            return f(&self.pixels);
        }
        // A tiny picture can be shown very large. Many of those must not stay
        // in memory, so what is kept is in proportion to the picture itself.
        if w as u64 * h as u64 > 4 * self.pw as u64 * self.ph as u64 {
            return f(&resize(&self.pixels, self.pw, self.ph, w, h));
        }
        let mut cache = self.cache.borrow_mut();
        let fresh = match &*cache {
            Some((cw, ch, _)) => *cw == w && *ch == h,
            None => false,
        };
        if !fresh {
            *cache = Some((w, h, resize(&self.pixels, self.pw, self.ph, w, h)));
        }
        match &*cache {
            Some((_, _, px)) => f(px),
            None => f(&[]),
        }
    }
}

/// Scale ARGB pixels (box filter when shrinking, nearest when enlarging).
pub fn resize(src: &[u32], sw: u32, sh: u32, dw: u32, dh: u32) -> Vec<u32> {
    if dw == 0 || dh == 0 || sw == 0 || sh == 0 || src.len() < (sw as usize) * (sh as usize) {
        return vec![0; (dw as usize) * (dh as usize)];
    }
    let mut out = vec![0u32; (dw as usize) * (dh as usize)];
    for y in 0..dh as u64 {
        let sy0 = (y * sh as u64 / dh as u64) as u32;
        let sy1 = (((y + 1) * sh as u64 / dh as u64) as u32).max(sy0 + 1).min(sh);
        for x in 0..dw as u64 {
            let sx0 = (x * sw as u64 / dw as u64) as u32;
            let sx1 = (((x + 1) * sw as u64 / dw as u64) as u32).max(sx0 + 1).min(sw);
            let (mut a, mut r, mut g, mut b, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
            for yy in sy0..sy1 {
                let row = (yy * sw) as usize;
                for xx in sx0..sx1 {
                    let p = src[row + xx as usize];
                    a += p >> 24;
                    r += (p >> 16) & 0xFF;
                    g += (p >> 8) & 0xFF;
                    b += p & 0xFF;
                    n += 1;
                }
            }
            if n > 0 {
                out[(y as usize) * (dw as usize) + x as usize] =
                    ((a / n) << 24) | ((r / n) << 16) | ((g / n) << 8) | (b / n);
            }
        }
    }
    out
}

/// MIME type from the file signature (formats every mail client displays).
pub fn sniff_mime(data: &[u8]) -> Option<&'static str> {
    if data.len() > 8 && data[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        Some("image/png")
    } else if data.len() > 3 && data[0] == 0xFF && data[1] == 0xD8 && data[2] == 0xFF {
        Some("image/jpeg")
    } else if data.len() > 6 && &data[..4] == b"GIF8" {
        Some("image/gif")
    } else {
        None
    }
}

fn content_id(data: &[u8]) -> String {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for &b in data {
        h ^= b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    format!("img{:016x}@anymail", h)
}

/// Decode a PNG/JPEG/GIF file. `cid` overrides the generated content id.
#[cfg(not(any(test, host_test)))]
pub fn decode_image(data: Vec<u8>, cid: Option<&str>) -> Option<ImageData> {
    let mime = sniff_mime(&data)?;
    let info = libimage_client::probe(&data)?;
    let (w, h) = (info.width, info.height);
    if w == 0 || h == 0 || (w as u64) * (h as u64) > MAX_PIXELS {
        return None;
    }
    let mut px = vec![0u32; (w as usize) * (h as usize)];
    let mut scratch = vec![0u8; info.scratch_needed as usize];
    libimage_client::decode(&data, &mut px, &mut scratch).ok()?;
    drop(scratch);
    let (mut pw, mut ph) = (w, h);
    if w > MAX_DECODED_SIDE || h > MAX_DECODED_SIDE {
        let f = (MAX_DECODED_SIDE as u64 * 1000) / w.max(h) as u64;
        pw = ((w as u64 * f / 1000) as u32).max(1);
        ph = ((h as u64 * f / 1000) as u32).max(1);
        px = resize(&px, w, h, pw, ph);
    }
    let (mut dw, mut dh) = (w, h);
    if dw > MAX_DISPLAY_W {
        dh = ((dh as u64 * MAX_DISPLAY_W as u64) / dw as u64).max(1) as u32;
        dw = MAX_DISPLAY_W;
    }
    Some(ImageData {
        mime: String::from(mime),
        cid: match cid {
            Some(c) if !c.is_empty() => String::from(c),
            _ => content_id(&data),
        },
        data,
        dw,
        dh,
        twips: (0, 0),
        pw,
        ph,
        pixels: px,
        cache: RefCell::new(None),
    })
}

#[cfg(any(test, host_test))]
pub fn decode_image(_data: Vec<u8>, _cid: Option<&str>) -> Option<ImageData> {
    None
}

/// A PNG file of ARGB pixels, without compression.
pub fn png(pixels: &[u32], width: u32, height: u32) -> Vec<u8> {
    let mut rows = Vec::with_capacity(pixels.len() * 4 + height as usize);
    for row in pixels.chunks(width.max(1) as usize) {
        rows.push(0);
        rows.extend(row.iter().flat_map(|p| [(p >> 16) as u8, (p >> 8) as u8, *p as u8, (p >> 24) as u8]));
    }
    let mut stream = vec![0x78, 0x01];
    let mut blocks = rows.chunks(65535).peekable();
    while let Some(block) = blocks.next() {
        stream.push(blocks.peek().is_none() as u8);
        let length = block.len() as u16;
        stream.extend_from_slice(&length.to_le_bytes());
        stream.extend_from_slice(&(!length).to_le_bytes());
        stream.extend_from_slice(block);
    }
    let (mut a, mut b) = (1u32, 0u32);
    for byte in &rows {
        a = (a + *byte as u32) % 65521;
        b = (b + a) % 65521;
    }
    stream.extend_from_slice(&(b << 16 | a).to_be_bytes());

    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut part = |name: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        let mut sum = !0u32;
        for byte in name.iter().chain(data) {
            sum ^= *byte as u32;
            for _ in 0..8 {
                sum = sum >> 1 ^ if sum & 1 != 0 { 0xEDB8_8320 } else { 0 };
            }
        }
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        out.extend_from_slice(&(!sum).to_be_bytes());
    };
    let mut head = Vec::new();
    head.extend_from_slice(&width.to_be_bytes());
    head.extend_from_slice(&height.to_be_bytes());
    head.extend_from_slice(&[8, 6, 0, 0, 0]);
    part(b"IHDR", &head);
    part(b"IDAT", &stream);
    part(b"IEND", &[]);
    out
}

// ── Base64 ───────────────────────────────────────────────────────────

const B64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

pub fn b64_encode(data: &[u8]) -> String {
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let n = (chunk[0] as u32) << 16
            | (*chunk.get(1).unwrap_or(&0) as u32) << 8
            | *chunk.get(2).unwrap_or(&0) as u32;
        out.push(B64[(n >> 18) as usize & 63] as char);
        out.push(B64[(n >> 12) as usize & 63] as char);
        out.push(if chunk.len() > 1 { B64[(n >> 6) as usize & 63] as char } else { '=' });
        out.push(if chunk.len() > 2 { B64[n as usize & 63] as char } else { '=' });
    }
    out
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(s.len() / 4 * 3);
    let mut acc = 0u32;
    let mut bits = 0u32;
    for c in s.bytes() {
        let v = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' | b'-' => 62,
            b'/' | b'_' => 63,
            b'=' => break,
            b' ' | b'\n' | b'\r' | b'\t' => continue,
            _ => return None,
        };
        acc = (acc << 6) | v as u32;
        bits += 6;
        if bits >= 8 {
            bits -= 8;
            out.push((acc >> bits) as u8);
            acc &= (1 << bits) - 1;
        }
    }
    Some(out)
}
