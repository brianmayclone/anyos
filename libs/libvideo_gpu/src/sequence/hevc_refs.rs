// SPDX-License-Identifier: MIT
//! Logical short-term DPB slots for a serial decoder with separate output.
//! Slots are not GPU resources. The caller must wait for completion and
//! preserve delayed display images separately before reusing a slot.
use super::{Bits, Result};
mod bindings;
mod command;
#[cfg(test)]
mod dxva_tests;
pub(crate) use bindings::reference;
pub(super) use command::Command;

#[derive(Clone, Copy, Default)]
pub(super) struct Dpb([Option<i32>; 16]);

#[derive(Debug)]
pub struct HevcReferences {
    pub(super) command: Option<Command>,
    active: [Option<i32>; 16],
    pub(crate) retained: [Option<i32>; 16],
    pub(super) reconstruction: Option<u8>,
    pub poc: i32,
    /// Retained reference slot. Temporary reconstructions do not occupy it.
    pub setup: Option<u8>,
    /// Active slot indices in negative and positive delta order, padded with 0xff.
    pub before: [u8; 8],
    pub after: [u8; 8],
    /// Number of RBSP bits in the explicit short_term_ref_pic_set().
    pub set_bits: u16,
}

impl HevcReferences {
    /// Includes temporary surfaces for non-reference pictures.
    pub fn reconstruction_slot(&self) -> Option<u8> {
        self.reconstruction
    }
}

impl Dpb {
    // Work on a copy: only a complete, validated picture advances the DPB.
    pub(super) fn plan(
        self,
        b: &mut Bits,
        poc: i32,
        kind: u8,
        limit: u8,
        skip: bool,
    ) -> Result<(Self, HevcReferences)> {
        let mut refs = HevcReferences {
            command: None,
            active: [None; 16],
            retained: [None; 16],
            reconstruction: None,
            poc,
            setup: None,
            before: [0xff; 8],
            after: [0xff; 8],
            set_bits: 0,
        };
        if skip {
            return Ok((self, refs));
        }
        let mut next = Self::default();
        if !matches!(kind, 19 | 20) {
            // The parameter parser accepts no SPS sets or long-term pictures.
            if b.take(1)? != 0 {
                return Err("HEVC slice selects absent SPS reference set");
            }
            let start = b.at;
            let negative = b.ue(u32::from(limit))?;
            let positive = b.ue(u32::from(limit) - negative)?;
            for (count, sign, slots) in [
                (negative, -1, &mut refs.before),
                (positive, 1, &mut refs.after),
            ] {
                let mut target = poc;
                let mut active = 0;
                for _ in 0..count {
                    let distance = b.ue(32767)? as i32 + 1;
                    target = target
                        .checked_add(sign * distance)
                        .ok_or("HEVC reference POC overflow")?;
                    let used = b.take(1)? != 0;
                    if used && kind >= 16 {
                        return Err("HEVC random access picture uses prior reference");
                    }
                    // Following references can be absent after a CRA seek.
                    // An active one must always name an existing picture.
                    let Some(slot) = self.0.iter().position(|&old| old == Some(target)) else {
                        if used {
                            return Err("missing HEVC reference picture");
                        }
                        continue;
                    };
                    next.0[slot] = Some(target);
                    if used {
                        refs.active[slot] = Some(target);
                        *slots
                            .get_mut(active)
                            .ok_or("too many HEVC references in one direction")? = slot as u8;
                        active += 1;
                    }
                }
            }
            refs.set_bits = (b.at - start) as u16;
        }
        // Non-reference pictures also need a reconstruction resource in a
        // session with DPB slots, but do not retain it in the next state.
        let slot = next.0[..=usize::from(limit)]
            .iter()
            .position(Option::is_none)
            .ok_or("no HEVC reconstruction slot")?;
        refs.reconstruction = Some(slot as u8);
        if kind >= 16 || kind & 1 != 0 {
            next.0[slot] = Some(poc);
            refs.setup = Some(slot as u8);
        }
        refs.retained = next.0;
        Ok((next, refs))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec;

    fn bits(data: &str) -> Bits {
        let mut bytes = vec![0; data.len().div_ceil(8)];
        for (i, bit) in data.bytes().enumerate() {
            bytes[i / 8] |= (bit - b'0') << (7 - i % 8);
        }
        Bits { bytes, at: 0 }
    }

    #[test]
    fn keeps_unused_pictures_and_reuses_released_slots() {
        let (dpb, idr) = Dpb::default().plan(&mut bits(""), 0, 20, 2, false).unwrap();
        assert_eq!(idr.setup, Some(0));
        // One negative delta of -2. CRA retains 0 for leading pictures.
        let (dpb, cra) = dpb.plan(&mut bits("001010100"), 2, 21, 2, false).unwrap();
        assert_eq!(cra.setup, Some(1));
        assert_eq!(cra.before, [0xff; 8]);
        let (dpb, rasl) = dpb.plan(&mut bits("00100101111"), 1, 8, 2, false).unwrap();
        assert_eq!((rasl.before[0], rasl.after[0], rasl.setup), (0, 1, None));
        assert_eq!(rasl.set_bits, 10);
        let (_, next) = dpb.plan(&mut bits("0010111"), 3, 1, 2, false).unwrap();
        assert_eq!((next.before[0], next.setup), (1, Some(0)));
    }

    #[test]
    fn rejects_missing_overflow_and_excess_without_consuming_previous_state() {
        let (dpb, _) = Dpb::default().plan(&mut bits(""), 0, 19, 1, false).unwrap();
        for (poc, data) in [
            (2, "0010111"),
            (1, "00100101111"),
            (1, "1"),
            (i32::MIN, "0010111"),
        ] {
            assert!(dpb.plan(&mut bits(data), poc, 1, 1, false).is_err());
        }
        assert!(dpb.plan(&mut bits("0010111"), 1, 21, 1, false).is_err());
        let (dpb, hidden) = dpb.plan(&mut bits(""), -1, 9, 1, true).unwrap();
        assert_eq!(hidden.setup, None);
        let (_, good) = dpb.plan(&mut bits("0010111"), 1, 1, 1, false).unwrap();
        assert_eq!((good.before[0], good.setup), (0, Some(1)));
    }
}
