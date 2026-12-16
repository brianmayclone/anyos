//! VP8 and VP8L decoding adapted from image-rs/image-webp 0.2.4, commit
//! 08b57d473c90148dd4b37a075df365afc3dfcc2b, under its MIT license.
//! The eight sibling modules retain upstream decoding algorithms. For the
//! no_std DLL, use alloc, a bounded slice reader, and local error types.
//! RIFF parsing, alpha filtering and ARGB conversion are handled by anyOS.

mod huffman;
mod lossless;
mod lossless_transform;
use crate::types::{ERR_INVALID_DATA, ERR_OK};
mod loop_filter;
mod transform;
mod vp8;
mod vp8_arithmetic_decoder;
mod yuv;

#[derive(Debug)]
enum DecodingError {
    BitStreamError,
    NotEnoughInitData,
    HuffmanError,
    TransformError,
    UnsupportedFeature,
}

enum UpsamplingMethod {
    Bilinear,
    Simple,
}

trait BufRead {
    fn fill_buf(&self) -> Result<&[u8], DecodingError>;
    fn consume(&mut self, n: usize);
}

impl BufRead for &[u8] {
    fn fill_buf(&self) -> Result<&[u8], DecodingError> {
        Ok(self)
    }
    fn consume(&mut self, n: usize) {
        *self = &self[n..];
    }
}

trait SliceRead {
    fn read_exact(&mut self, out: &mut [u8]) -> Result<(), DecodingError>;

    fn read_u16(&mut self) -> Result<u16, DecodingError> {
        let mut bytes = [0; 2];
        self.read_exact(&mut bytes)?;
        Ok(u16::from_le_bytes(bytes))
    }

    fn read_u24(&mut self) -> Result<u32, DecodingError> {
        let mut bytes = [0; 4];
        self.read_exact(&mut bytes[..3])?;
        Ok(u32::from_le_bytes(bytes))
    }
}

impl SliceRead for &[u8] {
    fn read_exact(&mut self, out: &mut [u8]) -> Result<(), DecodingError> {
        let (bytes, rest) = self
            .split_at_checked(out.len())
            .ok_or(DecodingError::BitStreamError)?;
        out.copy_from_slice(bytes);
        *self = rest;
        Ok(())
    }
}

pub(super) fn decode(data: &[u8], width: u32, height: u32, out: &mut [u32]) -> i32 {
    if data.len() < 10
        || data[0] & 1 != 0
        || data[3..6] != [0x9d, 0x01, 0x2a]
        || u16::from_le_bytes([data[6], data[7]]) as u32 & 0x3fff != width
        || u16::from_le_bytes([data[8], data[9]]) as u32 & 0x3fff != height
    {
        return ERR_INVALID_DATA;
    }
    let Ok(frame) = vp8::Vp8Decoder::decode_frame(data) else {
        return ERR_INVALID_DATA;
    };
    // The container has validated the exact output length and frame dimensions.
    // Use this same buffer for RGBA to avoid another full image allocation.
    let bytes = rgba_view(out);
    frame.fill_rgba(bytes, UpsamplingMethod::Bilinear);
    for p in out {
        let [r, g, b, _] = p.to_ne_bytes();
        *p = u32::from_be_bytes([255, r, g, b]);
    }
    ERR_OK
}

fn rgba_view(pixels: &mut [u32]) -> &mut [u8] {
    // All byte patterns are valid u32 values. Retain the same exclusive
    // borrow and never expose the wider view while the bytes are in use.
    unsafe {
        core::slice::from_raw_parts_mut(pixels.as_mut_ptr().cast(), core::mem::size_of_val(pixels))
    }
}

pub(super) fn decode_lossless(data: &[u8], w: u32, h: u32, implicit: bool, out: &mut [u32]) -> i32 {
    let mut decoder = lossless::LosslessDecoder::new(data);
    if decoder
        .decode_frame(w, h, implicit, rgba_view(out))
        .is_err()
    {
        return ERR_INVALID_DATA;
    }
    for p in out {
        let [r, g, b, a] = p.to_ne_bytes();
        *p = u32::from_be_bytes([a, r, g, b]);
    }
    ERR_OK
}
