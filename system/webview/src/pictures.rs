//! Pictures inside a text, decoded by the library of the system.
use anyos_std::{vec, Vec};
use libwebpage::Decoder;

pub const DECODER: Decoder = Decoder { size, pixels };

fn size(content: &[u8]) -> Option<(u32, u32)> {
    libimage_client::probe(content).map(|info| (info.width, info.height))
}

fn pixels(content: &[u8]) -> Option<Vec<u32>> {
    let info = libimage_client::probe(content)?;
    let mut pixels = vec![0; (info.width as usize).checked_mul(info.height as usize)?];
    let mut scratch = vec![0; info.scratch_needed as usize];
    libimage_client::decode(content, &mut pixels, &mut scratch).ok()?;
    Some(pixels)
}
