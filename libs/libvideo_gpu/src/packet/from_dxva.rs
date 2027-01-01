// SPDX-License-Identifier: MIT
use super::{classify, Packet, Profile, Result, Unit, MAX_ALIGNMENT, MAX_BYTES, MAX_NALS};
use alloc::vec::Vec;

impl Packet {
    /// Import complete, contiguous DXVA short slices. The last record includes
    /// any DXVA zero fill. Keep it in payload_len, since the descriptor cannot
    /// distinguish it from trailing bytes belonging to the codec.
    pub fn from_dxva(
        profile: Profile,
        bytes: &[u8],
        controls: &[u8],
        alignment: u64,
    ) -> Result<Self> {
        if !(1..=MAX_ALIGNMENT).contains(&alignment) {
            return Err("invalid video bitstream size alignment");
        }
        let count = controls.len() / 10;
        if !(1..=MAX_NALS).contains(&count) || controls.len() % 10 != 0 {
            return Err("invalid DXVA short slice count");
        }
        if bytes.len() > MAX_BYTES {
            return Err("DXVA bitstream too large");
        }
        // Each three-byte prefix gains one leading zero.
        let payload_len = bytes.len() + count;
        let padded = payload_len.next_multiple_of(alignment as usize);
        if padded > MAX_BYTES {
            return Err("video packet too large");
        }
        let mut rest = bytes;
        let mut first_kind = None;
        for record in controls.chunks_exact(10) {
            let start = u32::from_le_bytes(record[..4].try_into().unwrap()) as usize;
            let size = u32::from_le_bytes(record[4..8].try_into().unwrap()) as usize;
            if start != bytes.len() - rest.len() || record[8..] != [0, 0] {
                return Err("noncontiguous or chopped DXVA slice");
            }
            let (slice, tail) = rest.split_at_checked(size).ok_or("truncated DXVA slice")?;
            rest = tail;
            let nal = slice
                .strip_prefix(&[0, 0, 1])
                .ok_or("invalid DXVA prefix")?;
            if !matches!(classify(profile, nal)?, Unit::Slice)
                || nal.windows(3).any(|w| w == [0, 0, 1])
            {
                return Err("expected one DXVA slice");
            }
            let (kind, header) = if profile == Profile::AvcHigh {
                (nal[0] & 31, 1)
            } else {
                (nal[0] >> 1, 2)
            };
            if *first_kind.get_or_insert(kind) != kind || nal[header..].iter().all(|&b| b == 0) {
                return Err("mixed or empty DXVA slices");
            }
        }
        if !rest.is_empty() {
            return Err("unclaimed DXVA bitstream bytes");
        }

        // All descriptor ranges have been validated against this immutable input.
        let mut out = Vec::new();
        let mut offsets = Vec::new();
        out.try_reserve_exact(padded)
            .map_err(|_| "video packet allocation failed")?;
        offsets
            .try_reserve_exact(count)
            .map_err(|_| "video offsets allocation failed")?;
        let mut input = bytes;
        for record in controls.chunks_exact(10) {
            let size = u32::from_le_bytes(record[4..8].try_into().unwrap()) as usize;
            offsets.push(out.len() as u32);
            out.push(0);
            out.extend_from_slice(&input[..size]);
            input = &input[size..];
        }
        out.resize(padded, 0);
        Ok(Self {
            bytes: out,
            offsets,
            payload_len,
            end_of_sequence: false,
            end_of_stream: false,
        })
    }
}
