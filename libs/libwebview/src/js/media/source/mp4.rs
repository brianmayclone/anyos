// SPDX-License-Identifier: MIT
//! Contiguous fragmented ISO BMFF with a single global segment index.
//! No guessing a stream length from the currently available prefix.

fn word(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_be_bytes(bytes.get(..4)?.try_into().ok()?))
}

fn atom(data: &[u8]) -> Option<(&[u8], &[u8], &[u8])> {
    let (start, end) = match word(data)? {
        0 => return None,
        1 => (
            16,
            usize::try_from(u64::from_be_bytes(data.get(8..16)?.try_into().ok()?)).ok()?,
        ),
        len => (8, len as usize),
    };
    Some((data.get(4..8)?, data.get(start..end)?, data.get(end..)?))
}

fn child<'a>(mut data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    for _ in 0..128 {
        let (tag, body, rest) = atom(data)?;
        if tag == kind {
            return Some(body);
        }
        data = rest;
    }
    None
}

pub(super) fn initialized(bytes: &[u8], audio: bool) -> bool {
    let mut payload = bytes;
    for kind in [b"moov", b"trak", b"mdia", b"hdlr"] {
        let Some(next) = child(payload, kind) else {
            return false;
        };
        payload = next;
    }
    payload.get(8..12) == Some(if audio { b"soun" } else { b"vide" })
}

// Each direct reference must contain a complete movie fragment and its
// matching sample data. The decoder remains responsible for codec validation.
fn fragment(data: &[u8]) -> Option<()> {
    let (b"moof", moof, rest) = atom(data)? else {
        return None;
    };
    let run = child(child(moof, b"traf")?, b"trun")?;
    let (b"mdat", samples, []) = atom(rest)? else {
        return None;
    };
    (word(run.get(4..)?)? > 0 && !samples.is_empty()).then_some(())
}

/// Declared size and committed duration, in milliseconds. Accept an index
/// rooted at time zero with adjacent direct references, never hierarchies or
/// a per-segment local index. No in-flight fragment advances the watermark.
pub(super) fn buffered(bytes: &[u8]) -> Option<(usize, u64)> {
    index(bytes, None).map(|(size, ms, _)| (size, ms))
}

/// Locate a complete fragment boundary without cutting sample data or
/// modifying the global index. The original suffix may then be reappended.
pub(super) fn suffix(bytes: &[u8], start: f64) -> Option<usize> {
    index(bytes, Some(start))?.2
}

fn index(bytes: &[u8], cut: Option<f64>) -> Option<(usize, u64, Option<usize>)> {
    let mut boundary = None;
    let mut data = bytes;
    for _ in 0..128 {
        let (tag, payload, rest) = atom(data)?;
        data = rest;
        match tag {
            b"ftyp" | b"moov" | b"free" => continue,
            b"sidx" => {}
            _ => return None,
        }
        let count_pos = match word(payload)? {
            0 => 20,
            0x01000000 => 28,
            _ => return None,
        };
        let scale = u64::from(word(payload.get(8..)?)?);
        if scale == 0 || !payload.get(12..count_pos)?.iter().all(|&b| b == 0) {
            return None;
        }
        let count = word(payload.get(count_pos..)?)? as usize;
        let entries = payload.get(count_pos + 4..)?;
        if !(2..=4096).contains(&count) || entries.len() != 12 * count {
            return None;
        }
        let mut length = bytes.len() - rest.len();
        let mut ticks = 0u64;
        for entry in entries.chunks_exact(12) {
            let size = word(entry)? as usize;
            let duration = word(&entry[4..])?;
            // A high reference_type bit also exceeds the per-document cap.
            if size < 16 || duration == 0 || size > super::LIMIT {
                return None;
            }
            let start = length;
            length = start.checked_add(size)?;
            if length > super::LIMIT {
                return None;
            }
            if let Some(segment) = bytes.get(start..length) {
                fragment(segment)?;
                if cut == Some(ticks as f64 / scale as f64) {
                    boundary = Some(start);
                }
                ticks += u64::from(duration);
            }
        }
        if length < bytes.len() || ticks == 0 {
            return None;
        }
        let ms = ticks.checked_mul(1000)? / scale;
        return (ms > 0).then_some((length, ms, boundary));
    }
    None
}
