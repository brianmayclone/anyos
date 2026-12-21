// SPDX-License-Identifier: MIT
//! LAN95xx single-buffer TX and aligned, aggregated RX with FCS.
pub fn encode(frame: &[u8], out: &mut [u8]) -> Option<usize> {
    if !(14..=1514).contains(&frame.len()) {
        return None;
    }
    let out = out.get_mut(..8 + frame.len())?;
    let size = frame.len() as u32;
    out[..4].copy_from_slice(&(0x3000 | size).to_le_bytes()); // first and last segment
    out[4..8].copy_from_slice(&size.to_le_bytes());
    out[8..].copy_from_slice(frame);
    Some(out.len())
}

pub fn decode(bytes: &[u8], mut deliver: impl FnMut(&[u8])) -> Option<()> {
    // Validate all frame boundaries before enqueueing any frames.
    for publish in [false, true] {
        let mut rest = bytes;
        while !rest.is_empty() {
            let status = u32::from_le_bytes(rest.get(..4)?.try_into().ok()?);
            let len = ((status >> 16) & 0x3fff) as usize;
            let end = 6 + len;
            let packet = rest.get(6..end)?;
            if status & 0x8000 == 0 {
                if !(18..=1518).contains(&len) {
                    return None;
                }
                if publish {
                    deliver(&packet[..len - 4]);
                }
            }
            if rest.len() == end {
                break;
            }
            rest = rest.get((end + 3) & !3..)?;
        }
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn append(data: &mut Vec<u8>, frame: &[u8], error: bool) {
        data.resize((data.len() + 3) & !3, 0xee);
        let status = ((frame.len() as u32 + 4) << 16) | (u32::from(error) << 15);
        data.extend(status.to_le_bytes());
        data.extend([1, 2]);
        data.extend(frame);
        data.extend([0xaa; 4]);
    }

    #[test]
    fn command_headers_and_bounds() {
        let mut out = [0; 1522];
        for n in 0..=1515 {
            let frame = vec![3; n];
            if !(14..=1514).contains(&n) {
                assert_eq!(encode(&frame, &mut out), None);
                continue;
            }
            assert_eq!(encode(&frame, &mut out[..n + 7]), None);
            assert_eq!(encode(&frame, &mut out), Some(n + 8));
            assert_eq!(&out[..4], &(n as u32 + 0x3000).to_le_bytes());
            assert_eq!(&out[4..8], &(n as u32).to_le_bytes());
            assert_eq!(&out[8..8 + n], frame);
        }
    }

    #[test]
    fn strip_alignment_and_fcs_skip_errored_middle_packet() {
        for n in 58..=61 {
            let mut data = Vec::new();
            append(&mut data, &vec![7; n], false);
            append(&mut data, &[6; 63], true);
            append(&mut data, &[9; 1514], false);
            let mut packets = Vec::new();
            decode(&data, |f| packets.push(f.to_vec())).unwrap();
            assert_eq!(packets, [vec![7; n], vec![9; 1514]]);
        }
    }

    #[test]
    fn no_partial_publish_on_invalid_tail() {
        for n in [0, 13, 1515] {
            let mut data = Vec::new();
            append(&mut data, &[0; 60], false);
            append(&mut data, &vec![5; n], false);
            assert_eq!(decode(&data, |_| panic!()), None);
        }
        let mut data = Vec::new();
        append(&mut data, &[0; 62], false);
        let boundary = data.len();
        append(&mut data, &[0; 61], false);
        for n in boundary + 1..data.len() {
            assert_eq!(decode(&data[..n], |_| panic!()), None);
        }
    }
}
