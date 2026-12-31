//! Pictures inside a text, decoded by the library of the system.
use anyos_std::{vec, Vec};

pub fn decode(content: &[u8], most: usize) -> Option<(Vec<u32>, u32, u32)> {
    let info = libimage_client::probe(content)?;
    let count = (info.width as usize).checked_mul(info.height as usize).filter(|count| (1..=most).contains(count))?;
    let mut pixels = vec![0; count];
    let mut scratch = vec![0; info.scratch_needed as usize];
    libimage_client::decode(content, &mut pixels, &mut scratch).ok()?;
    Some((pixels, info.width, info.height))
}
