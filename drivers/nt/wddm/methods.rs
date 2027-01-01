// SPDX-License-Identifier: MIT
//! How a display driver asks for methods of the firmware: the structures of
//! `acpiioct.h`. Everything in them comes from the driver and is checked.
use alloc::vec::Vec;

const HEAD: usize = 12;
/// 'BoeA'
const RESULT: u32 = 0x426f_6541;
/// 'CieA'
pub const COMPLEX: u32 = 0x4369_6541;

pub struct Asked {
    /// With a zero at its end
    pub method: Vec<u8>,
    /// Arguments one behind the other
    pub input: Vec<u8>,
    pub count: u32,
}
fn word(data: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(data.get(at..at + 4)?.try_into().ok()?))
}
fn argument(kind: u16, data: &[u8]) -> Option<Vec<u8>> {
    let mut all = Vec::from(kind.to_le_bytes());
    all.extend(u16::try_from(data.len()).ok()?.to_le_bytes());
    all.extend(data);
    all.resize(all.len().max(8), 0);
    Some(all)
}
/// `ACPI_EVAL_INPUT_BUFFER` in all its forms. `complex`: with arguments, whatever
/// the first word says. A display driver has a word of its own for that.
pub fn asked(data: &[u8], complex: bool) -> Option<Asked> {
    let sign = word(data, 0)?;
    let kind = match sign.to_be_bytes() {
        _ if complex => b'C',
        [kind, b'i', b'e', b'A'] => kind,
        _ => return None,
    };
    let long = matches!(kind, b'A' | b'D' | b'E' | b'F');
    let end = if long { 4 + 256 } else { 8 };
    let name = data.get(4..end)?;
    let name = name.split(|b| *b == 0).next().filter(|n| if long { n.len() < 256 } else { n.len() == 4 })?;
    let letter = |b: &u8| b.is_ascii_uppercase() || b.is_ascii_digit() || *b == b'_' || long && matches!(b, b'.' | b'\\');
    if name.is_empty() || !name.iter().all(letter) {
        return None;
    }
    let (input, count) = match kind {
        b'B' | b'A' => (Vec::new(), 0),
        b'I' => (argument(0, data.get(8..12)?)?, 1),
        // 64 bits, and such a number begins at a multiple of eight.
        b'D' => (argument(0, data.get(264..272)?)?, 1),
        b'S' | b'E' => {
            let text = data.get(end + 4..)?.get(..word(data, end)? as usize)?;
            (argument(1, text)?, 1)
        }
        b'C' | b'F' => {
            let count = word(data, end + 4)?;
            if count > 7 {
                return None;
            }
            (Vec::from(data.get(end + 8..)?), count)
        }
        _ => return None,
    };
    let mut method = Vec::from(name);
    method.push(0);
    Some(Asked { method, input, count })
}

/// What the driver gets for a result of `bytes` bytes, of which `data` are here. False
/// if its buffer with `room` bytes is too small: then it learns the size.
pub fn result(data: &[u8], bytes: usize, count: u32, room: usize) -> (Vec<u8>, bool) {
    let fits = HEAD + bytes <= room && data.len() == bytes;
    let mut all = Vec::from(RESULT.to_le_bytes());
    all.extend(((HEAD + bytes) as u32).to_le_bytes());
    all.extend((if fits { count } else { 0 }).to_le_bytes());
    if fits {
        all.extend(data);
    }
    (all, fits)
}
/// Bytes for arguments in a buffer, `None` if it does not even hold the head
pub fn room(bytes: usize) -> Option<usize> {
    bytes.checked_sub(HEAD)
}
