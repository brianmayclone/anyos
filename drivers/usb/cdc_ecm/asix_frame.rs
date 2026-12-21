// SPDX-License-Identifier: MIT
//! AX88772 standard bulk transfers, without checksum or VLAN offload.
pub fn encode(frame: &[u8], packet: usize, out: &mut [u8]) -> Option<usize> {
    if !(14..=1514).contains(&frame.len()) || !matches!(packet, 64 | 512) {
        return None;
    }
    let n = frame.len() + 4;
    let end = if n % packet == 0 { n + 4 } else { n };
    let out = out.get_mut(..end)?;
    let len = frame.len() as u16;
    out[..2].copy_from_slice(&len.to_le_bytes());
    out[2..4].copy_from_slice(&(!len).to_le_bytes());
    out[4..n].copy_from_slice(frame);
    if end != n {
        out[n..].copy_from_slice(&[0, 0, 255, 255]);
    }
    Some(end)
}

pub fn decode(bytes: &[u8], mut deliver: impl FnMut(&[u8])) -> Option<()> {
    // Reject malformed aggregates before publishing even the first packet.
    for publish in [false, true] {
        let mut rest = bytes;
        while !rest.is_empty() {
            let hdr = rest.get(..4)?;
            let len = u16::from_le_bytes([hdr[0], hdr[1]]) & 0x7ff;
            if len != (!u16::from_le_bytes([hdr[2], hdr[3]]) & 0x7ff) {
                return None;
            }
            let n = len as usize;
            if n == 0 && rest.len() == 4 {
                break;
            }
            if !(14..=1514).contains(&n) {
                return None;
            }
            let frame = rest.get(4..4 + n)?;
            rest = rest.get(4 + n + (n & 1)..)?;
            if publish {
                deliver(frame);
            }
        }
    }
    Some(())
}

#[test]
fn frame_bounds() {
    let mut out = [0u8; 2048];
    for packet in [64, 512] {
        for len in 14..=1514 {
            let frame = vec![42; len];
            let n = encode(&frame, packet, &mut out).unwrap();
            assert_ne!(n % packet, 0);
            let mut seen = 0;
            decode(&out[..n + (len & 1)], |f| {
                assert_eq!(f, frame);
                seen += 1
            })
            .unwrap();
            assert_eq!(seen, 1);
        }
    }
    let n = encode(&[0; 60], 64, &mut out).unwrap();
    out[n - 1] = 0;
    assert_eq!(decode(&out[..n], |_| panic!()), None);
    assert_eq!(decode(&out[..n - 1], |_| panic!()), None);
}
