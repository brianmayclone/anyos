// SPDX-License-Identifier: MIT
//! Convert one length-prefixed MP4 access unit to Vulkan Video or DXVA buffers.
//! This checks framing and NAL headers only. Picture boundaries, slice syntax
//! and the matching parameter sets are the responsibility of the caller.
use super::{Profile, Result};
use alloc::vec::Vec;

// Per-picture resource limits, including skipped NALs and final padding.
pub(super) const MAX_BYTES: usize = 16 << 20;
const MAX_NALS: usize = 4096;
// Vulkan Video H.264 and H.265 profile limits. VUIDs 07138/07139
// require multiples of the reported alignments, including non-powers of two.
pub(super) const MAX_ALIGNMENT: u64 = 4096;

enum Framing {
    Vulkan(usize),
    DxvaShort,
}

/// DXVA_Slice_H264_Short (raw mode 2) or DXVA_Slice_HEVC_Short (mode 1).
/// These buffers still require codec-specific picture parameters.
#[derive(Debug)]
pub struct DxvaPacket {
    pub bytes: Vec<u8>,
    /// Packed little-endian records, ten bytes per complete slice.
    pub controls: Vec<u8>,
    pub end_of_sequence: bool,
    pub end_of_stream: bool,
}

impl DxvaPacket {
    pub fn from_mp4(profile: Profile, sample: &[u8], length_size: usize) -> Result<Self> {
        let packet = Packet::build(profile, sample, length_size, Framing::DxvaShort)?;
        let mut controls = Vec::new();
        controls
            .try_reserve_exact(packet.offsets.len() * 10)
            .map_err(|_| "DXVA slice control allocation failed")?;
        // Offsets and the padded length are bounded by MAX_BYTES. Only the
        // final descriptor includes the zeroes at the end of the bitstream.
        let ends = packet
            .offsets
            .iter()
            .copied()
            .skip(1)
            .chain(core::iter::once(packet.bytes.len() as u32));
        for (&start, end) in packet.offsets.iter().zip(ends) {
            controls.extend_from_slice(&start.to_le_bytes());
            controls.extend_from_slice(&(end - start).to_le_bytes());
            controls.extend_from_slice(&0u16.to_le_bytes()); // no slice chopping
        }
        Ok(Self {
            bytes: packet.bytes,
            controls,
            end_of_sequence: packet.end_of_sequence,
            end_of_stream: packet.end_of_stream,
        })
    }
}

#[cfg(test)]
mod dxva_tests;
mod from_dxva;
#[cfg(test)]
mod from_dxva_tests;

#[derive(Debug)]
pub struct Packet {
    /// Annex B slices followed by zeroes up to the device's size alignment.
    pub bytes: Vec<u8>,
    /// Byte offset of each four-byte start code, relative to this packet.
    pub offsets: Vec<u32>,
    /// Number of bytes before adding the final padding.
    pub payload_len: usize,
    /// Explicit AVC 10 or HEVC 36 after the picture.
    pub end_of_sequence: bool,
    /// Explicit AVC 11 or HEVC 37 after the picture.
    pub end_of_stream: bool,
}

impl Packet {
    pub(crate) fn align_for_device(&mut self, alignment: u64) -> Result<()> {
        if !(1..=MAX_ALIGNMENT).contains(&alignment) || self.payload_len > MAX_BYTES {
            return Err("invalid video bitstream size alignment");
        }
        let size = self.payload_len.next_multiple_of(alignment as usize);
        if size > MAX_BYTES {
            return Err("video packet too large");
        }
        self.bytes
            .try_reserve_exact(size.saturating_sub(self.bytes.len()))
            .map_err(|_| "video packet allocation failed")?;
        self.bytes.resize(size, 0);
        Ok(())
    }

    /// `length_size` is the actual width in bytes, not lengthSizeMinusOne.
    /// Inline parameter sets need a session update and must not be discarded.
    pub fn from_mp4(
        profile: Profile,
        sample: &[u8],
        length_size: usize,
        alignment: u64,
    ) -> Result<Self> {
        if !(1..=MAX_ALIGNMENT).contains(&alignment) {
            return Err("invalid video bitstream size alignment");
        }
        Self::build(
            profile,
            sample,
            length_size,
            Framing::Vulkan(alignment as usize),
        )
    }

    fn build(
        profile: Profile,
        sample: &[u8],
        length_size: usize,
        framing: Framing,
    ) -> Result<Self> {
        let start: &[u8] = match framing {
            Framing::Vulkan(_) => &[0, 0, 0, 1],
            Framing::DxvaShort => &[0, 0, 1],
        };
        if !matches!(length_size, 1 | 2 | 4) {
            return Err("unsupported MP4 NAL length width");
        }
        if sample.len() > MAX_BYTES {
            return Err("video sample too large");
        }

        // Validate before allocating. Each run sees the same immutable sample.
        // At most MAX_BYTES + 4 * MAX_NALS fits even on a 32-bit target.
        let mut payload_len = 0usize;
        let mut count = 0usize;
        let ends = slices(profile, sample, length_size, |nal| {
            payload_len += start.len() + nal.len();
            count += 1;
        })?;
        if count == 0 {
            return Err("no video slices");
        }
        let padded = match framing {
            Framing::Vulkan(alignment) => payload_len.next_multiple_of(alignment),
            // Match FFmpeg DXVA2, including a full block when already aligned.
            Framing::DxvaShort => (payload_len + 1).next_multiple_of(128),
        };
        if padded > MAX_BYTES {
            return Err("video packet too large");
        }
        let mut bytes = Vec::new();
        let mut offsets = Vec::new();
        bytes
            .try_reserve_exact(padded)
            .map_err(|_| "video packet allocation failed")?;
        offsets
            .try_reserve_exact(count)
            .map_err(|_| "video offsets allocation failed")?;
        slices(profile, sample, length_size, |nal| {
            offsets.push(bytes.len() as u32);
            bytes.extend_from_slice(start);
            bytes.extend_from_slice(nal);
        })?;
        bytes.resize(padded, 0);
        Ok(Self {
            bytes,
            offsets,
            payload_len,
            end_of_sequence: ends.sequence,
            end_of_stream: ends.stream,
        })
    }
}

#[derive(Default)]
struct Ends {
    sequence: bool,
    stream: bool,
}

enum Unit {
    Slice,
    Skip,
    SequenceEnd,
    StreamEnd,
}

fn slices(
    profile: Profile,
    mut sample: &[u8],
    width: usize,
    mut visit: impl FnMut(&[u8]),
) -> Result<Ends> {
    let mut ends = Ends::default();
    for _ in 0..MAX_NALS {
        if sample.is_empty() {
            break;
        }
        let (size, rest) = sample
            .split_at_checked(width)
            .ok_or("truncated MP4 NAL length")?;
        let len = size.iter().fold(0usize, |n, &b| (n << 8) | b as usize);
        let (nal, tail) = rest.split_at_checked(len).ok_or("truncated MP4 NAL")?;
        sample = tail;
        match classify(profile, nal)? {
            Unit::SequenceEnd => ends.sequence = true,
            Unit::StreamEnd => ends.stream = true,
            Unit::Slice if ends.sequence || ends.stream => {
                return Err("video slice after end marker");
            }
            Unit::Slice => visit(nal),
            Unit::Skip => {}
        }
    }
    if !sample.is_empty() {
        return Err("too many video NAL units");
    }
    Ok(ends)
}

fn classify(profile: Profile, nal: &[u8]) -> Result<Unit> {
    let first = *nal.first().ok_or("empty video NAL")?;
    if first & 0x80 != 0 {
        return Err("forbidden video NAL bit");
    }
    if profile == Profile::AvcHigh {
        let reference = first & 0x60 != 0;
        // End of sequence and end of stream may consist of just the header.
        if matches!(first & 31, 10 | 11) && !reference {
            return Ok(if first & 31 == 10 {
                Unit::SequenceEnd
            } else {
                Unit::StreamEnd
            });
        }
        if nal.len() < 2 {
            return Err("missing AVC NAL payload");
        }
        return match first & 31 {
            1 => Ok(Unit::Slice),
            5 if reference => Ok(Unit::Slice), // IDR
            7 | 8 | 13 | 15 => Err("inline AVC parameter set"),
            6 | 9 | 12 if !reference => Ok(Unit::Skip), // SEI, AUD, filler
            _ => Err("invalid or unsupported AVC NAL"),
        };
    }

    if nal.len() < 2 {
        return Err("truncated HEVC NAL");
    }
    if first & 1 != 0 || nal[1] & 0xf8 != 0 {
        return Err("unsupported HEVC layer");
    }
    let kind = first >> 1;
    let temporal_plus_one = nal[1] & 7;
    if temporal_plus_one == 0
        || (matches!(kind, 16..=21 | 36 | 37) && temporal_plus_one != 1)
        || ((2..=5).contains(&kind) && temporal_plus_one == 1)
    {
        return Err("invalid HEVC temporal ID");
    }
    // EOS and EOB have no slice payload. Validate the entire two-byte
    // header first, including its layer and temporal ID.
    if matches!(kind, 36 | 37) {
        return Ok(if kind == 36 {
            Unit::SequenceEnd
        } else {
            Unit::StreamEnd
        });
    }
    if nal.len() < 3 {
        return Err("missing HEVC NAL payload");
    }
    match kind {
        0..=9 | 16..=21 => Ok(Unit::Slice),
        32..=34 => Err("inline HEVC parameter set"),
        35 | 38..=40 => Ok(Unit::Skip), // AUD, filler, prefix/suffix SEI
        _ => Err("unsupported HEVC NAL"),
    }
}

#[cfg(test)]
mod tests {
    use super::{Packet, Profile::*, MAX_ALIGNMENT, MAX_BYTES, MAX_NALS};
    use alloc::vec;

    #[test]
    fn avc_keeps_slice_bytes_and_pads_once() {
        // AUD, IDR, SEI, non-IDR and filler. Preserve emulation prevention.
        let sample = [
            2, 9, 0x10, 5, 0x65, 0, 0, 3, 1, 2, 6, 0x80, 2, 0x41, 0x80, 2, 12, 0x80,
        ];
        let packet = Packet::from_mp4(AvcHigh, &sample, 1, 128).unwrap();
        assert_eq!(packet.offsets, [0, 9]);
        assert_eq!(packet.payload_len, 15);
        assert_eq!(
            &packet.bytes[..15],
            &[0, 0, 0, 1, 0x65, 0, 0, 3, 1, 0, 0, 0, 1, 0x41, 0x80]
        );
        assert_eq!(packet.bytes.len(), 128);
        assert!(packet.bytes[15..].iter().all(|&b| b == 0));
    }

    #[test]
    fn hevc_both_profiles_and_widths() {
        for profile in [HevcMain, HevcMain10] {
            for width in [2, 4] {
                let mut sample = vec![];
                for kind in [35, 39, 19, 19, 40, 38] {
                    sample.extend_from_slice(&4u32.to_be_bytes()[4 - width..]);
                    sample.extend_from_slice(&[kind << 1, 1, 0x80, 0x55]);
                }
                let packet = Packet::from_mp4(profile, &sample, width, 16).unwrap();
                assert_eq!(packet.offsets, [0, 8]);
                assert_eq!(packet.bytes.len(), 16);
                assert_eq!(packet.payload_len, 16);
                assert_eq!(&packet.bytes[..8], &[0, 0, 0, 1, 38, 1, 0x80, 0x55]);
            }
        }
    }

    #[test]
    fn length_fields_are_big_endian_and_bounded() {
        let mut sample = vec![1, 0, 0x61];
        sample.resize(258, 0x80);
        assert_eq!(
            Packet::from_mp4(AvcHigh, &sample, 2, 1)
                .unwrap()
                .payload_len,
            260
        );
        for (sample, width) in [
            (&[][..], 1),
            (&[0], 1),
            (&[0], 2),
            (&[0, 0, 0], 4),
            (&[0xff; 4], 4),
            (&[2, 0x61], 1),
            (&[2, 0x61, 0x80, 1], 1),
            (&[2, 9, 0x80], 1),
        ] {
            assert!(Packet::from_mp4(AvcHigh, sample, width, 1).is_err());
        }
    }

    #[test]
    fn bad_headers_and_inline_parameter_sets_fail_the_whole_sample() {
        for header in [0x81, 0x05, 0x67, 0x68, 0x6d, 0x6f, 0x46, 0x62, 0x74] {
            let sample = [2, 0x65, 0x80, 2, header, 0x80];
            assert!(Packet::from_mp4(AvcHigh, &sample, 1, 1).is_err());
        }
        assert!(Packet::from_mp4(AvcHigh, &[1, 0x61], 1, 1).is_err());
        assert!(Packet::from_mp4(HevcMain, &[2, 38, 1], 1, 1).is_err());
        for (a, b) in [
            (0x80, 1),
            (39, 1),
            (38, 9),
            (38, 0),
            (38, 2),
            (4, 1),
            (64, 1),
            (66, 1),
            (68, 1),
            (44, 1),
        ] {
            let sample = [3, 38, 1, 0x80, 3, a, b, 0x80];
            assert!(Packet::from_mp4(HevcMain10, &sample, 1, 1).is_err());
        }
    }

    #[test]
    fn end_markers_keep_last_picture_and_do_not_create_empty_frames() {
        for (profile, slice, markers) in [
            (AvcHigh, &[2, 0x65, 0x80][..], &[1, 10, 1, 11][..]),
            (HevcMain, &[3, 38, 1, 0x80], &[2, 72, 1, 2, 74, 1]),
            (HevcMain10, &[3, 38, 1, 0x80], &[2, 72, 1, 2, 74, 1]),
        ] {
            let plain = Packet::from_mp4(profile, slice, 1, 96).unwrap();
            let with_end = Packet::from_mp4(profile, &[slice, markers].concat(), 1, 96).unwrap();
            assert!(!plain.end_of_sequence && !plain.end_of_stream);
            assert!(with_end.end_of_sequence && with_end.end_of_stream);
            let (sequence, stream) = markers.split_at(markers.len() / 2);
            for (marker, eos) in [(sequence, true), (stream, false)] {
                let one = Packet::from_mp4(profile, &[slice, marker].concat(), 1, 96).unwrap();
                assert_eq!((one.end_of_sequence, one.end_of_stream), (eos, !eos));
                assert_eq!(one.bytes, plain.bytes);
                let mixed = [slice, marker, slice].concat();
                assert_eq!(
                    Packet::from_mp4(profile, &mixed, 1, 96).unwrap_err(),
                    "video slice after end marker"
                );
            }
            assert_eq!(plain.bytes, with_end.bytes);
            assert_eq!(plain.offsets, with_end.offsets);
            assert_eq!(plain.payload_len, with_end.payload_len);
            assert_eq!(
                Packet::from_mp4(profile, markers, 1, 96).unwrap_err(),
                "no video slices"
            );
        }
    }

    #[test]
    fn invalid_end_headers_do_not_bypass_nal_checks() {
        for marker in [0x2a, 0x2b, 0x8a, 0x8b] {
            assert!(Packet::from_mp4(AvcHigh, &[2, 0x65, 0x80, 1, marker], 1, 1).is_err());
        }
        for marker in [
            &[1, 72][..],
            &[2, 72, 0],
            &[2, 74, 2],
            &[2, 72, 9],
            &[2, 75, 1],
            &[2, 0xca, 1],
            &[2, 38, 1],
        ] {
            let sample = [&[3, 38, 1, 0x80][..], marker].concat();
            assert!(Packet::from_mp4(HevcMain, &sample, 1, 1).is_err());
        }
    }

    #[test]
    fn ranges_follow_device_multiples() {
        let sample = [3, 0x26, 1, 0x80];
        for (alignment, expected) in [(1, 7), (3, 9), (96, 96), (4096, 4096)] {
            let packet = Packet::from_mp4(HevcMain, &sample, 1, alignment).unwrap();
            assert_eq!(packet.payload_len, 7);
            assert_eq!(packet.bytes.len(), expected);
            assert!(packet.bytes[7..].iter().all(|&b| b == 0));
        }
    }

    #[test]
    fn reject_excessive_sizes_and_work() {
        let sample = [2, 0x61, 0x80];
        for width in [0, 3, 5, usize::MAX] {
            assert!(Packet::from_mp4(AvcHigh, &sample, width, 1).is_err());
        }
        for alignment in [0, MAX_ALIGNMENT + 1, u64::MAX] {
            assert!(Packet::from_mp4(AvcHigh, &sample, 1, alignment).is_err());
        }
        let mut many = [2, 9, 0x80].repeat(MAX_NALS);
        many.extend_from_slice(&sample);
        assert!(Packet::from_mp4(AvcHigh, &many, 1, 1).is_err());
        let big = vec![0u8; MAX_BYTES + 1];
        assert_eq!(
            Packet::from_mp4(AvcHigh, &big, 4, 1).unwrap_err(),
            "video sample too large"
        );
    }
}
