// SPDX-License-Identifier: MIT
//! Contiguous fragmented ISO BMFF with a global segment index or explicit runs.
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

// A transmuxer can append complete fragments without a global sidx.
// Do not merge unrelated tracks, accept a missing sample or treat a
// discontinuous timestamp as contiguous buffered media.
fn unique<'a>(mut data: &'a [u8], kind: &[u8; 4]) -> Option<&'a [u8]> {
    let mut found = None;
    for _ in 0..128 {
        if data.is_empty() {
            return found;
        }
        let (tag, body, rest) = atom(data)?;
        if tag == kind && found.replace(body).is_some() {
            return None;
        }
        data = rest;
    }
    None
}

fn after_times(body: &[u8]) -> Option<u32> {
    let pos = match body.first()? {
        0 => 12,
        1 => 20,
        _ => return None,
    };
    word(body.get(pos..)?)
}

pub(super) fn sequential(mut bytes: &[u8]) -> Option<u64> {
    let mut movie = None;
    for _ in 0..16 {
        let (tag, body, rest) = atom(bytes)?;
        bytes = rest;
        match tag {
            b"ftyp" | b"free" => continue,
            b"moov" => {
                movie = Some(body);
                break;
            }
            _ => return None,
        }
    }
    let movie = movie?;
    let track = unique(movie, b"trak")?;
    let id = after_times(unique(track, b"tkhd")?)?;
    let scale = u64::from(after_times(unique(unique(track, b"mdia")?, b"mdhd")?)?);
    let defaults = unique(unique(movie, b"mvex")?, b"trex")?;
    if id == 0 || scale == 0 || word(defaults.get(4..)?)? != id {
        return None;
    }
    let mut expected = None;
    let mut ticks = 0u64;
    for _ in 0..4096 {
        let (b"moof", moof, rest) = atom(bytes)? else { return None };
        let (b"mdat", samples, tail) = atom(rest)? else { return None };
        let traf = unique(moof, b"traf")?;
        let tfhd = unique(traf, b"tfhd")?;
        if tfhd.len() != 8 || !matches!(word(tfhd)?, 0 | 0x020000) || word(&tfhd[4..])? != id {
            return None;
        }
        let tfdt = unique(traf, b"tfdt")?;
        let time = match (word(tfdt)?, tfdt.len()) {
            (0, 8) => u64::from(word(&tfdt[4..])?),
            (0x01000000, 12) => u64::from_be_bytes(tfdt[4..].try_into().ok()?),
            _ => return None,
        };
        if expected.is_some_and(|next| time != next) {
            return None;
        }

        // All sample fields explicit, offsets relative to this moof.
        let run = unique(traf, b"trun")?;
        let entries = run.get(12..)?;
        if !matches!(word(run)?, 0xf01 | 0x01000f01)
            || entries.is_empty() || entries.len() % 16 != 0
            || word(&run[4..])? as usize != entries.len() / 16
            || word(&run[8..])? as usize != bytes.len() - tail.len() - samples.len()
        {
            return None;
        }
        let mut size = 0usize;
        let mut duration = 0u64;
        for entry in entries.chunks_exact(16) {
            let delta = word(entry)?;
            let len = word(&entry[4..])?;
            if delta == 0 || len == 0 {
                return None;
            }
            duration = duration.checked_add(u64::from(delta))?;
            size = size.checked_add(len as usize)?;
        }
        if size != samples.len() {
            return None;
        }
        expected = Some(time.checked_add(duration)?);
        ticks = ticks.checked_add(duration)?;
        if tail.is_empty() {
            let ms = ticks.checked_mul(1000)? / scale;
            return (ms > 0).then_some(ms);
        }
        bytes = tail;
    }
    None
}

/// Width and height in a single AVC or AV1 visual sample entry. Track display
/// dimensions can include a transform and are not the coded frame size.
pub(super) fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    let moov = child(bytes, b"moov")?;
    let track = unique(moov, b"trak")?;
    let media = unique(track, b"mdia")?;
    let table = unique(unique(media, b"minf")?, b"stbl")?;
    let descriptions = unique(table, b"stsd")?;
    if word(descriptions)? != 0 || word(descriptions.get(4..)?)? != 1 {
        return None;
    }
    let (codec, entry, []) = atom(descriptions.get(8..)?)? else { return None };
    let extensions = entry.get(78..)?;
    match codec {
        b"avc1" | b"avc3" => {
            let config = unique(extensions, b"avcC")?;
            if config.len() < 7 || config[0] != 1 {
                return None;
            }
        }
        b"av01" => {
            // AV1CodecConfigurationRecord v1, Main 8-bit 4:2:0. No early
            // metadata for incomplete initialization segments or empty av1C.
            let config = unique(extensions, b"av1C")?;
            if config.len() < 4 || config[0] != 0x81 || config[1] > 15
                || !matches!(config[2], 12..=14)
                || !matches!(config[3], 0 | 16..=31)
            {
                return None;
            }
        }
        _ => return None,
    }
    let size = word(&entry[24..])?;
    let (w, h) = (size >> 16, size & 65535);
    if codec == b"av01" && (w > 4096 || h > 2304) {
        return None;
    }
    (w > 0 && h > 0 && w * h <= 4096 * 2304).then_some((w, h))
}
