// SPDX-License-Identifier: MIT
//! AX88179 legacy USB packet layout. RX uses the IP-alignment prefix and
//! trailing aggregate descriptor array. No checksum or segment offloading.

pub fn encode(frame: &[u8], packet: usize, out: &mut [u8]) -> Option<usize> {
    if !(14..=1514).contains(&frame.len()) || !matches!(packet, 64 | 512 | 1024) {
        return None;
    }
    let n = frame.len() + 8;
    let out = out.get_mut(..n)?;
    let padding: u32 = if n % packet == 0 { 0x80008000 } else { 0 };
    out[..4].copy_from_slice(&(frame.len() as u32).to_le_bytes());
    out[4..8].copy_from_slice(&padding.to_le_bytes());
    out[8..].copy_from_slice(frame);
    Some(n)
}

pub fn decode(bytes: &[u8], mut deliver: impl FnMut(&[u8])) -> Option<()> {
    let (body, footer) = bytes.split_last_chunk::<4>()?;
    let count = u16::from_le_bytes([footer[0], footer[1]]) as usize;
    let offset = u16::from_le_bytes([footer[2], footer[3]]) as usize;
    if count == 0 || offset & 7 != 0 || offset == 0 {
        return None;
    }
    let entries = body.get(offset..offset + count * 4)?;
    // Validate the entire aggregate before handing anything to the network.
    for publish in [false, true] {
        let mut cursor = 0;
        for entry in entries.chunks_exact(4) {
            let h = u32::from_le_bytes(entry.try_into().ok()?);
            let len = ((h >> 16) & 0x1fff) as usize;
            if len == 0 {
                continue;
            } // optional dummy descriptor
            let padded = (len + 7) & !7;
            if cursor + padded > offset {
                return None;
            }
            // Drop CRC errors and runts without losing a later good frame.
            if publish && h & 0xa0000000 == 0 && (16..=1516).contains(&len) {
                deliver(&body[cursor + 2..cursor + len]);
            }
            cursor += padded;
        }
        if cursor != offset {
            return None;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_bulk_multiple_sets_padding_flags() {
        let mut out = [0u8; 1522];
        for packet in [64, 512, 1024] {
            for n in 14..=1514 {
                let frame = vec![42; n];
                let end = encode(&frame, packet, &mut out).unwrap();
                assert_eq!(end, n + 8);
                assert_eq!(&out[..4], &(n as u32).to_le_bytes());
                assert_eq!(
                    &out[4..8],
                    if end % packet == 0 {
                        &[0, 128, 0, 128]
                    } else {
                        &[0; 4]
                    }
                );
                assert_eq!(&out[8..end], frame);
            }
        }
        assert!(encode(&[0; 42], 512, &mut out[..42]).is_none());
    }
    #[test]
    fn multiple_packets_with_dummy_and_crc_error() {
        let mut block = vec![42; 24];
        block.extend([84; 16]);
        block.extend([126; 32]);
        for word in [
            19u32 << 16,
            0x80000000,
            16 << 16 | 1 << 29,
            30 << 16,
            0,
            72 << 16 | 4,
        ] {
            block.extend(word.to_le_bytes());
        }
        let mut packets = Vec::new();
        decode(&block, |f| packets.push(f.to_vec())).unwrap();
        assert_eq!(packets, vec![vec![42; 17], vec![126; 28]]);
        // The last packet may never extend into the descriptor array.
        block[72 + 14] = 33;
        assert!(decode(&block, |_| panic!()).is_none());
        block[72 + 14] = 30;
        let n = block.len();
        block[n - 4] = 55;
        assert!(decode(&block, |_| panic!()).is_none());
    }
}
