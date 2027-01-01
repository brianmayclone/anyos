// SPDX-License-Identifier: MIT
//! HEVC random access in decoding order, one MP4 sample per picture.
//! This determines only the RASL output restriction. It neither schedules
//! reference pictures nor overrides the picture's own output flag.
use super::{Bits, Config, Profile, Result};
use crate::packet::Packet;

#[derive(Clone, Copy)]
enum State {
    Start,
    Leading { irap: u8, no_rasl: bool },
    Trailing,
    Ended,
}

pub struct HevcStream {
    profile: Profile,
    length_size: usize,
    state: State,
}

pub struct HevcAccessUnit {
    pub packet: Packet,
    pub nal_type: u8,
    pub pps_id: u32,
    /// Suppress this picture at output even if its own output flag is set.
    pub suppress_rasl: bool,
    pub(super) starts_sequence: bool,
    pub(super) profile: Profile,
}

impl HevcStream {
    pub fn new(config: &Config<'_>) -> Result<Self> {
        if config.profile == Profile::AvcHigh {
            return Err("expected HEVC configuration");
        }
        Ok(Self {
            profile: config.profile,
            length_size: config.length_size,
            state: State::Start,
        })
    }

    /// Start a fresh decoding sequence, for example after seeking to a CRA.
    pub fn reset(&mut self) {
        self.state = State::Start;
    }

    /// Advance only after checking every slice. On failure the caller may
    /// retry the same sample or reset at the next random access point.
    pub fn push(&mut self, sample: &[u8], alignment: u64) -> Result<HevcAccessUnit> {
        if matches!(self.state, State::Ended) {
            return Err("HEVC stream already ended");
        }
        let packet = Packet::from_mp4(self.profile, sample, self.length_size, alignment)?;
        let mut identity = None;
        for (i, &offset) in packet.offsets.iter().enumerate() {
            let end = packet
                .offsets
                .get(i + 1)
                .map_or(packet.payload_len, |&n| n as usize);
            // Packet just validated all NAL headers and built these offsets.
            let nal = &packet.bytes[offset as usize + 4..end];
            let kind = nal[0] >> 1;
            let mut bits = Bits::prefix(&nal[2..], 4)?;
            if (bits.take(1)? != 0) != (i == 0) {
                return Err("invalid HEVC first segment flag");
            }
            let discard_prior = kind >= 16 && bits.take(1)? != 0;
            let key = (kind, nal[1], bits.ue(63)?, discard_prior);
            if identity.replace(key).is_some_and(|old| old != key) {
                return Err("inconsistent HEVC slice headers");
            }
        }
        let (kind, _, pps_id, _) = identity.ok_or("missing HEVC picture")?;
        let (next, suppress_rasl) = match (self.state, kind) {
            (_, 16..=21) => {
                // A CRA inside a continuous sequence still has its references.
                let no_rasl = kind != 21 || matches!(self.state, State::Start);
                (
                    State::Leading {
                        irap: kind,
                        no_rasl,
                    },
                    false,
                )
            }
            (State::Start, _) => return Err("HEVC random access picture required"),
            (
                State::Leading {
                    irap: 16..=17 | 19 | 21,
                    ..
                },
                6 | 7,
            ) => (self.state, false),
            (
                State::Leading {
                    irap: 16 | 21,
                    no_rasl,
                },
                8 | 9,
            ) => (self.state, no_rasl),
            (_, 6..=9) => return Err("unexpected HEVC leading picture"),
            _ => (State::Trailing, false),
        };
        // Markers belong to this picture, but affect the following one.
        self.state = if packet.end_of_stream {
            State::Ended
        } else if packet.end_of_sequence {
            State::Start
        } else {
            next
        };
        Ok(HevcAccessUnit {
            packet,
            nal_type: kind,
            pps_id,
            suppress_rasl,
            starts_sequence: kind >= 16 && matches!(next, State::Leading { no_rasl: true, .. }),
            profile: self.profile,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn stream() -> HevcStream {
        HevcStream::new(&Config {
            profile: Profile::HevcMain,
            length_size: 1,
            vps: vec![],
            sps: vec![],
            pps: vec![],
        })
        .unwrap()
    }

    fn unit(kind: u8) -> [u8; 4] {
        // first slice, no prior discard on IRAP, PPS 0
        [3, kind << 1, 1, if kind >= 16 { 0xa0 } else { 0xc0 }]
    }

    #[test]
    fn continuous_cra_and_seek_or_sequence_end_differ() {
        let mut s = stream();
        assert!(s.push(&unit(1), 1).is_err());
        s.push(&unit(19), 1).unwrap();
        s.push(&unit(21), 1).unwrap();
        assert!(!s.push(&unit(8), 1).unwrap().suppress_rasl);
        let eos = [&unit(1)[..], &[2, 72, 1]].concat();
        s.push(&eos, 1).unwrap();
        assert!(s.push(&unit(0), 1).is_err());
        for _ in 0..2 {
            s.push(&unit(21), 1).unwrap();
            assert!(s.push(&unit(9), 1).unwrap().suppress_rasl);
            assert!(s.push(&unit(8), 1).unwrap().suppress_rasl);
            assert!(!s.push(&unit(7), 1).unwrap().suppress_rasl);
            s.push(&unit(1), 1).unwrap();
            assert!(s.push(&unit(8), 1).is_err());
            s.reset();
        }
    }

    #[test]
    fn broken_links_and_end_of_stream() {
        let mut s = stream();
        for kind in 16..=20 {
            s.push(&unit(kind), 1).unwrap();
            let rasl = s.push(&unit(8), 1);
            if kind == 16 {
                assert!(rasl.unwrap().suppress_rasl);
            } else {
                assert!(rasl.is_err());
            }
            assert_eq!(s.push(&unit(6), 1).is_ok(), matches!(kind, 16 | 17 | 19));
        }
        let end = [&unit(1)[..], &[2, 72, 1, 2, 74, 1]].concat();
        s.push(&end, 1).unwrap();
        assert!(s.push(&unit(20), 1).is_err());
        s.reset();
        assert!(s.push(&unit(20), 1).is_ok());
    }

    #[test]
    fn invalid_second_slice_does_not_consume_a_boundary() {
        let mut s = stream();
        for bad in [[42, 1, 0xa0], [38, 1, 0x20], [42, 1, 0x60], [42, 1, 0x10]] {
            let mut sample = unit(21).to_vec();
            sample.push(3);
            sample.extend_from_slice(&bad);
            assert!(s.push(&sample, 1).is_err());
        }
        let pair = [&unit(21)[..], &[3, 42, 1, 0x20]].concat();
        let picture = s.push(&pair, 96).unwrap();
        assert_eq!((picture.pps_id, picture.packet.offsets.len()), (0, 2));
        assert!(s.push(&unit(8), 1).unwrap().suppress_rasl);
    }
}
