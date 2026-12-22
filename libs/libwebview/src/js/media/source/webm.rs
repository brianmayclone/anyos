// SPDX-License-Identifier: MIT
//! Conservative buffer watermark for timestamped WebM segments.
//! Parse only element boundaries. A byte sequence inside a packet can never
//! introduce a cluster. Only the outer Segment may have unknown size.

fn number(bytes: &[u8]) -> Option<u64> {
    (1..=8)
        .contains(&bytes.len())
        .then(|| bytes.iter().fold(0, |v, &b| (v << 8) | u64::from(b)))
}

// Return element ID, payload offset and declared end, including when a
// payload is still in flight. Unknown-size VINTs are not finite boundaries.
fn element(data: &[u8]) -> Option<(u64, usize, Option<usize>)> {
    let n = data.first()?.leading_zeros() as usize + 1;
    if n > 4 {
        return None;
    }
    let id = number(data.get(..n)?)?;
    let width = data.get(n)?.leading_zeros() as usize + 1;
    if width > 8 {
        return None;
    }
    let start = n + width;
    let size = number(data.get(n..start)?)?;
    let mask = (1u64 << (7 * width)) - 1;
    let size = size & mask;
    let end = if size == mask {
        None
    } else {
        Some(start.checked_add(usize::try_from(size).ok()?)?)
    };
    Some((id, start, end))
}

fn header(data: &[u8]) -> Option<(u64, usize, usize)> {
    let (id, start, end) = element(data)?;
    Some((id, start, end?))
}

// Zero total length denotes a sequential stream, as for fragmented MP4.
// Every child must still declare a finite boundary before we consume it.
fn segment(bytes: &[u8]) -> Option<(usize, usize)> {
    let (0x1a45dfa3, _, next) = header(bytes)? else {
        return None;
    };
    let (0x18538067, start, end) = element(bytes.get(next..)?)? else {
        return None;
    };
    Some((
        next + start,
        match end {
            Some(n) => next.checked_add(n)?,
            None => 0,
        },
    ))
}

/// Only inspect a complete Tracks element. The first cluster may arrive later.
fn track_entry(bytes: &[u8]) -> Option<&[u8]> {
    let (start, end) = segment(bytes)?;
    let end = if end == 0 {
        bytes.len()
    } else {
        end.min(bytes.len())
    };
    payload(payload(bytes.get(start..end)?, 0x1654ae6b)?, 0xae)
}

pub(super) fn initialized(bytes: &[u8], audio: bool) -> bool {
    track_entry(bytes).and_then(|entry| field(entry, 0x83)) == Some(if audio { 2 } else { 1 })
}

pub(super) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let entry = track_entry(bytes)?;
    if field(entry, 0x83)? != 1 || !matches!(payload(entry, 0x86)?, b"V_VP8" | b"V_VP9") {
        return None;
    }
    let video = payload(entry, 0xe0)?;
    let w = u32::try_from(field(video, 0xb0)?).ok()?;
    let h = u32::try_from(field(video, 0xba)?).ok()?;
    (w > 0 && h > 0 && w.checked_mul(h)? <= 4096 * 2304).then_some((w, h))
}

pub(super) fn complete(bytes: &[u8]) -> bool {
    segment(bytes).is_some_and(|(_, len)| len == bytes.len())
}

fn field(data: &[u8], key: u64) -> Option<u64> {
    number(payload(data, key)?)
}

fn payload(mut data: &[u8], key: u64) -> Option<&[u8]> {
    for _ in 0..128 {
        let (id, start, end) = header(data)?;
        if id == key {
            return data.get(start..end);
        }
        data = data.get(end..)?;
    }
    None
}

// Only interpret Duration after all declared bytes have been committed.
// An init segment by itself or a fragment starting mid-stream is not a range.
pub(super) fn complete_duration(bytes: &[u8]) -> Option<f64> {
    let (start, end) = segment(bytes)?;
    let data = bytes.get(start..end)?;
    let info = payload(data, 0x1549a966)?;
    let scale = field(info, 0x2ad7b1).unwrap_or(1_000_000);
    let cluster = payload(data, 0x1f43b675)?;
    if field(cluster, 0xe7)?.checked_mul(scale)? > 100_000_000
        || payload(cluster, 0xa3)
            .or_else(|| payload(cluster, 0xa0))
            .is_none()
    {
        return None;
    }
    let duration = payload(info, 0x4489)?;
    let ticks = match duration.len() {
        4 => f32::from_be_bytes(duration.try_into().ok()?) as f64,
        8 => f64::from_be_bytes(duration.try_into().ok()?),
        _ => return None,
    };
    let seconds = ticks * scale as f64 / 1e9;
    (seconds.is_finite() && seconds > 0.).then_some(seconds)
}

/// Keep the EBML header and segment metadata on a full range removal.
/// Cluster durations in the partial reader are conservative watermarks,
/// so no arbitrary middle cut is safe here.
pub(super) fn first_cluster(bytes: &[u8]) -> Option<usize> {
    let (mut offset, length) = segment(bytes)?;
    if (length != 0 && length < bytes.len()) || length > super::LIMIT {
        return None;
    }
    for _ in 0..4096 {
        let (id, _, end) = header(bytes.get(offset..)?)?;
        if id == 0x1f43b675 {
            return Some(offset);
        }
        offset = offset.checked_add(end)?;
    }
    None
}

/// Time in nanoseconds from the cluster start to its last packet and to the
/// end of that packet. A packet without any duration ends where it starts.
fn packets(cluster: &[u8], scale: u64, default: Option<u64>) -> Option<(u64, u64)> {
    let mut data = cluster;
    let (mut last, mut before, mut length) = (None::<u64>, None::<u64>, None::<u64>);
    while !data.is_empty() {
        let (id, start, end) = header(data)?;
        let body = data.get(start..end)?;
        let (block, own) = match id {
            0xa3 => (Some(body), None),
            0xa0 => (payload(body, 0xa1), field(body, 0x9b)),
            _ => (None, None),
        };
        if let Some(block) = block {
            let width = block.first()?.leading_zeros() as usize + 1;
            let time = block.get(width..width + 2)?;
            let ticks = i16::from_be_bytes([time[0], time[1]]).max(0) as u64;
            let time = ticks.checked_mul(scale)?;
            if last.is_none_or(|last| time >= last) {
                before = last.filter(|&last| last < time).or(before);
                last = Some(time);
                length = match own {
                    Some(ticks) => Some(ticks.checked_mul(scale)?),
                    None => None,
                };
            }
        }
        data = &data[end..];
    }
    let last = last?;
    // Byte stream format: estimate a missing duration from the neighbours.
    let length = length
        .or(default)
        .or(before.map(|before| last - before))
        .unwrap_or(0);
    Some((last, last.checked_add(length)?))
}

pub(super) fn buffered(bytes: &[u8]) -> Option<(usize, u64)> {
    let (start, mut length) = segment(bytes)?;
    if (length != 0 && length < bytes.len()) || bytes.len() > super::LIMIT {
        return None;
    }
    if length > super::LIMIT {
        // Long clips never fit completely. Read them sequentially.
        length = 0;
    }
    if length == bytes.len() {
        return Some((length, u64::MAX));
    }
    let mut data = bytes.get(start..)?;
    let mut scale = None;
    let mut tracks = false;
    let mut default = None;
    let mut until = 0;
    let mut newest = 0;
    let mut clusters = 0;
    for _ in 0..4096 {
        let Some((id, start, end)) = header(data) else {
            break;
        };
        let Some(body) = data.get(start..end) else {
            break;
        };
        match id {
            0x1549a966 => scale = Some(field(body, 0x2ad7b1)?),
            0x1654ae6b => {
                tracks = true;
                default = payload(body, 0xae).and_then(|entry| field(entry, 0x23e383));
            }
            0x1f43b675 if tracks => {
                if length == 0 {
                    // Unknown-size documents have no index or total length.
                    // A timestamp without packet data cannot prove progress.
                    payload(body, 0xa3)
                        .or_else(|| payload(body, 0xa0))
                        .filter(|b| b.len() >= 4)?;
                }
                let base = field(body, 0xe7)?.checked_mul(scale?)?;
                let timestamp = base / 1_000_000;
                if (clusters == 0 && timestamp > 100) || timestamp < newest {
                    return None;
                }
                clusters += 1;
                // The next segment is chosen from this end, so it includes
                // every packet of the newest cluster.
                let (last, end) = packets(body, scale?, default).unwrap_or((0, 0));
                newest = base.checked_add(last)? / 1_000_000;
                until = until.max(base.checked_add(end)? / 1_000_000);
            }
            _ => {}
        }
        data = &data[end..];
    }
    // Decoder preroll is a separate constraint from what JavaScript sees.
    (until > 0).then_some((length, until))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn sequential_webm_requires_finite_packet_clusters_and_never_looks_complete() {
        let data = b"\x1a\x45\xdf\xa3\x80\x18\x53\x80\x67\x01\xff\xff\xff\xff\xff\xff\xff\x15\x49\xa9\x66\x87\x2a\xd7\xb1\x83\x0f\x42\x40\x16\x54\xae\x6b\x80\x1f\x43\xb6\x75\x8a\xe7\x81\0\xa3\x85\x81\0\0\x80\0\x1f\x43\xb6\x75\x8b\xe7\x82\x0b\xb8\xa3\x85\x81\0\0\x80\0";
        for cut in 0..data.len() {
            assert!(buffered(&data[..cut]).is_none());
        }
        assert!(!complete(data));
        assert_eq!(buffered(data), Some((0, 3000)));
        assert_eq!(first_cluster(data), Some(34));
        for (index, value) in [(9, 0), (38, 0xff), (42, 0x81), (53, 0xff)] {
            let mut bad = *data;
            bad[index] = value;
            assert!(buffered(&bad).is_none());
        }
    }

    #[test]
    fn newest_cluster_counts_up_to_the_end_of_its_last_packet() {
        // Unknown-size segment, 1 ms ticks, one cluster at 0 with packets at
        // 0, 20 and 40 ms. The spacing supplies the missing duration.
        let mut data = b"\x1a\x45\xdf\xa3\x80\x18\x53\x80\x67\x01\xff\xff\xff\xff\xff\xff\xff\x15\x49\xa9\x66\x87\x2a\xd7\xb1\x83\x0f\x42\x40\x16\x54\xae\x6b\x80".to_vec();
        let cluster = b"\x1f\x43\xb6\x75\x98\xe7\x81\0\xa3\x85\x81\0\0\x80\0\xa3\x85\x81\0\x14\x80\0\xa3\x85\x81\0\x28\x80\0";
        data.extend_from_slice(cluster);
        assert_eq!(buffered(&data), Some((0, 60)));
        // The following cluster starts exactly there and extends the range.
        data.extend_from_slice(&cluster[..7]);
        data.push(60);
        data.extend_from_slice(&cluster[8..]);
        assert_eq!(buffered(&data), Some((0, 120)));
        // An explicit BlockDuration wins over the estimate.
        data.extend_from_slice(b"\x1f\x43\xb6\x75\x8f\xe7\x81\x78\xa0\x8a\xa1\x85\x81\0\0\x80\0\x9b\x81\x07");
        assert_eq!(buffered(&data), Some((0, 127)));
        // A segment that is appended twice is not a contiguous prefix.
        data.extend_from_slice(cluster);
        assert_eq!(buffered(&data), None);
    }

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
