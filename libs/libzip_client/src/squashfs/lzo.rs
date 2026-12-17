//! LZO1X (version 0) compressed blocks used by SquashFS.
//! Instruction format: https://docs.kernel.org/staging/lzo.html

use alloc::vec::Vec;

fn byte(input: &mut &[u8]) -> Option<usize> {
    let (&value, rest) = input.split_first()?;
    *input = rest;
    Some(value as usize)
}

fn length(input: &mut &[u8], tag: usize, mask: usize) -> Option<usize> {
    if tag & mask != 0 {
        return Some(tag & mask);
    }
    let mut total = mask;
    loop {
        let n = byte(input)?;
        if n != 0 {
            return total.checked_add(n);
        }
        total = total.checked_add(255)?;
    }
}

fn literals(input: &mut &[u8], out: &mut Vec<u8>, count: usize, limit: usize) -> Option<()> {
    if out.len().checked_add(count)? > limit {
        return None;
    }
    out.extend_from_slice(input.get(..count)?);
    *input = &input[count..];
    Some(())
}

pub(super) fn decode(mut input: &[u8], limit: usize) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut state = 0;
    if *input.first()? > 17 {
        let n = byte(&mut input)? - 17;
        literals(&mut input, &mut out, n, limit)?;
        state = n.min(4);
    }
    loop {
        let tag = byte(&mut input)?;
        let (distance, count, trailing) = match tag {
            0..=15 if state == 0 => {
                let n = length(&mut input, tag, 15)?.checked_add(3)?;
                literals(&mut input, &mut out, n, limit)?;
                state = 4;
                continue;
            }
            0..=15 => {
                let delta = (byte(&mut input)? << 2) + (tag >> 2);
                if state == 4 {
                    (2049 + delta, 3, tag & 3)
                } else {
                    (1 + delta, 2, tag & 3)
                }
            }
            16..=63 => {
                let far = tag < 32;
                let n = length(&mut input, tag, if far { 7 } else { 31 })?.checked_add(2)?;
                let low = byte(&mut input)?;
                let offset = (low >> 2) | (byte(&mut input)? << 6);
                if far && tag & 8 == 0 && offset == 0 {
                    return (n == 3 && low == 0 && input.is_empty()).then_some(out);
                }
                let base = if far { 16384 + ((tag & 8) << 11) } else { 1 };
                (base + offset, n, low & 3)
            }
            _ => {
                let delta = (byte(&mut input)? << 3) | ((tag >> 2) & 7);
                (1 + delta, 1 + (tag >> 5), tag & 3)
            }
        };
        let start = out.len().checked_sub(distance)?;
        if out.len().checked_add(count)? > limit {
            return None;
        }
        // Overlapping runs read bytes produced earlier in the same match.
        for index in start..start + count {
            out.push(out[index]);
        }
        literals(&mut input, &mut out, trailing, limit)?;
        state = trailing;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlapping_copy_and_end_marker() {
        let stream = [18, b'x', 0x40, 0, 17, 0, 0];
        assert_eq!(decode(&stream, 4).unwrap(), b"xxxx");
        assert!(decode(&stream, 3).is_none());
        for len in 0..stream.len() {
            assert!(decode(&stream[..len], 4).is_none());
        }
        assert!(decode(&[18, b'x', 0x40, 3, 17, 0, 0], 4).is_none());
        assert!(decode(&[17, 0, 0, 0], 4).is_none());
    }
}
