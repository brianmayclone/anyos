// SPDX-License-Identifier: MIT
//! Conservative buffer watermark for finite, timestamped WebM segments.
//! Parse only element boundaries. A byte sequence inside a packet can never
//! introduce a cluster. Unknown sizes and unusual layouts wait for EOS.

fn number(bytes: &[u8]) -> Option<u64> {
    (1..=8)
        .contains(&bytes.len())
        .then(|| bytes.iter().fold(0, |v, &b| (v << 8) | u64::from(b)))
}

// Return element ID, payload offset and declared end, including when a
// payload is still in flight. Unknown-size VINTs are not finite boundaries.
fn header(data: &[u8]) -> Option<(u64, usize, usize)> {
    let n = data.first()?.leading_zeros() as usize + 1;
    if n > 4 {
        return None;
    }
    let id = number(data.get(..n)?)?;
    let width = data.get(n)?.leading_zeros() as usize + 1;
    let start = n + width;
    let size = number(data.get(n..start)?)?;
    let mask = (1u64 << (7 * width)) - 1;
    let size = size & mask;
    if size == mask {
        return None;
    }
    Some((id, start, start.checked_add(usize::try_from(size).ok()?)?))
}

fn segment(bytes: &[u8]) -> Option<(usize, usize)> {
    let (0x1a45dfa3, _, next) = header(bytes)? else {
        return None;
    };
    let (0x18538067, start, end) = header(bytes.get(next..)?)? else {
        return None;
    };
    Some((next + start, next.checked_add(end)?))
}

pub(super) fn complete(bytes: &[u8]) -> bool {
    segment(bytes).is_some_and(|(_, len)| len == bytes.len())
}

fn field(mut data: &[u8], key: u64) -> Option<u64> {
    for _ in 0..128 {
        let (id, start, end) = header(data)?;
        if id == key {
            return number(data.get(start..end)?);
        }
        data = data.get(end..)?;
    }
    None
}

pub(super) fn buffered(bytes: &[u8]) -> Option<(usize, u64)> {
    let (start, length) = segment(bytes)?;
    if length > super::LIMIT || length < bytes.len() {
        return None;
    }
    if length == bytes.len() {
        return Some((length, u64::MAX));
    }
    let mut data = bytes.get(start..)?;
    let mut scale = None;
    let mut tracks = false;
    let mut until = 0;
    let mut seen_cluster = false;
    for _ in 0..4096 {
        let Some((id, start, end)) = header(data) else {
            break;
        };
        let Some(body) = data.get(start..end) else {
            break;
        };
        match id {
            0x1549a966 => scale = Some(field(body, 0x2ad7b1)?),
            0x1654ae6b => tracks = true,
            0x1f43b675 if tracks => {
                let timestamp = field(body, 0xe7)?.checked_mul(scale?)? / 1_000_000;
                if (!seen_cluster && timestamp > 100) || timestamp < until {
                    return None;
                }
                seen_cluster = true;
                until = timestamp;
            }
            _ => {}
        }
        data = &data[end..];
    }
    // FFmpeg probes the first two seconds. Keep one extra half second
    // available, and never rely on the duration of a partial cluster.
    (until >= 2500).then_some((length, until))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_complete_clusters_contribute_to_the_watermark() {
        let data = b"\x1a\x45\xdf\xa3\x80\x18\x53\x80\x67\xfa\x15\x49\xa9\x66\x87\x2a\xd7\xb1\x83\x0f\x42\x40\x16\x54\xae\x6b\x80\x1f\x43\xb6\x75\x83\xe7\x81\0\x1f\x43\xb6\x75\x84\xe7\x82\x0b\xb8";
        for cut in 0..data.len() {
            assert!(buffered(&data[..cut]).is_none());
        }
        assert_eq!(buffered(data), Some((132, 3000)));
        let mut bad = *data;
        bad[9] = 0xff;
        assert!(buffered(&bad).is_none());
        bad[9] = 0xfa;
        bad[27] = 0x1e;
        bad[35] = 0x1e;
        assert!(buffered(&bad).is_none());
    }
}
