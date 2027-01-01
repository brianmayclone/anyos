// SPDX-License-Identifier: MIT
//! Presentation order for single-slice, single-temporal-layer HEVC.
//! Tags identify pictures, not reference slots. No GPU memory is owned here.
use super::{hevc_refs::Dpb, Bits, HevcAccessUnit, HevcParameters, HevcReferences, Result};

pub struct HevcOrder<'a> {
    parameters: &'a HevcParameters,
    previous: Option<i32>,
    queue: Queue,
    references: Dpb,
}

struct Queue {
    // max_num_reorder_pics is bounded by 15 in the SPS parser. The extra
    // slot lets the incoming picture precede every buffered picture.
    pictures: [(i32, u64); 16],
    len: usize,
    limit: usize,
    emitted: Option<i32>,
}

impl Queue {
    fn new(limit: usize) -> Self {
        Self {
            pictures: [(0, 0); 16],
            len: 0,
            limit,
            emitted: None,
        }
    }

    fn emit(&mut self, output: &mut impl FnMut(u64)) {
        let (poc, tag) = self.pictures[0];
        self.pictures.copy_within(1..self.len, 0);
        self.len -= 1;
        self.emitted = Some(poc);
        output(tag);
    }

    fn insert(&mut self, poc: i32, tag: u64, output: &mut impl FnMut(u64)) -> Result<()> {
        if self.emitted.is_some_and(|last| poc <= last) {
            return Err("HEVC picture beyond reorder window");
        }
        let at = match self.pictures[..self.len].binary_search_by_key(&poc, |p| p.0) {
            Ok(_) => return Err("duplicate HEVC picture order count"),
            Err(i) => i,
        };
        self.pictures.copy_within(at..self.len, at + 1);
        self.pictures[at] = (poc, tag);
        self.len += 1;
        if self.len > self.limit {
            self.emit(output);
        }
        Ok(())
    }
}

fn picture_order(previous: i32, lsb: i32, range: i32) -> Result<i32> {
    let old = previous.rem_euclid(range);
    let mut delta = lsb - old;
    if delta <= -range / 2 {
        delta += range;
    } else if delta > range / 2 {
        delta -= range;
    }
    previous
        .checked_add(delta)
        .ok_or("HEVC picture order overflow")
}

impl<'a> HevcOrder<'a> {
    pub fn new(parameters: &'a HevcParameters) -> Self {
        Self {
            parameters,
            previous: None,
            references: Dpb::default(),
            queue: Queue::new(parameters.dpb().max_num_reorder_pics[0] as usize),
        }
    }

    /// Discard delayed pictures on seek. Reset the accompanying HevcStream too.
    pub fn reset(&mut self) {
        self.queue.len = 0;
        self.queue.emitted = None;
        self.previous = None;
        self.references = Dpb::default();
    }

    /// Emit the delayed tail at demux EOF, even without an explicit end NAL.
    pub fn finish(&mut self, mut output: impl FnMut(u64)) {
        while self.queue.len != 0 {
            self.queue.emit(&mut output);
        }
        self.reset();
    }

    /// Supply access units in decoding order. Each output is the caller's
    /// original tag. Return the signed POC even for pictures hidden at output.
    pub fn push(
        &mut self,
        unit: &HevcAccessUnit,
        tag: u64,
        output: impl FnMut(u64),
    ) -> Result<i32> {
        self.plan(unit, tag, output).map(|refs| refs.poc)
    }

    /// Advance the logical reference slots and display order together.
    /// On a failed hardware submission discard this speculative state.
    pub fn plan(
        &mut self,
        unit: &HevcAccessUnit,
        tag: u64,
        mut output: impl FnMut(u64),
    ) -> Result<HevcReferences> {
        let packet = &unit.packet;
        if packet.offsets.as_slice() != [0] || unit.profile != self.parameters.sequence().profile {
            return Err("expected one HEVC slice in the configured profile");
        }
        let data = packet
            .bytes
            .get(..packet.payload_len)
            .and_then(|bytes| bytes.strip_prefix(&[0, 0, 0, 1]))
            .ok_or("invalid HEVC picture range")?;
        let [header, 1, payload @ ..] = data else {
            return Err("expected HEVC temporal layer zero");
        };
        let kind = unit.nal_type;
        // Single layer, at most 15 explicit deltas of up to 31 bits each.
        let mut b = Bits::prefix(payload, 80)?;
        if *header != kind << 1 || b.take(1)? != 1 {
            return Err("unexpected HEVC slice header");
        }
        let discard = kind >= 16 && b.take(1)? != 0;
        let (lsb, range, display, ids) = self.parameters.with_records(|vps, sps, pps| {
            if b.ue(63)? != unit.pps_id || unit.pps_id != u32::from(pps.pps_pic_parameter_set_id) {
                return Err("changed HEVC picture parameters");
            }
            if b.take(pps.num_extra_slice_header_bits as usize)? != 0 {
                return Err("unsupported HEVC slice header flags");
            }
            if b.ue(2)? != 2 && kind >= 16 {
                return Err("expected HEVC intra random access picture");
            }
            let display = pps.flags.output_flag_present_flag() == 0 || b.take(1)? != 0;
            let bits = usize::from(sps.log2_max_pic_order_cnt_lsb_minus4) + 4;
            let lsb = if matches!(kind, 19 | 20) {
                0
            } else {
                b.take(bits)? as i32
            };
            Ok((
                lsb,
                1i32 << bits,
                display,
                [
                    vps.vps_video_parameter_set_id,
                    sps.sps_seq_parameter_set_id,
                    pps.pps_pic_parameter_set_id,
                ],
            ))
        })?;
        let poc = if unit.starts_sequence {
            lsb
        } else {
            picture_order(
                self.previous.ok_or("missing HEVC order anchor")?,
                lsb,
                range,
            )?
        };
        let dpb = if unit.starts_sequence {
            Dpb::default()
        } else {
            self.references
        };
        let (next, mut refs) = dpb.plan(
            &mut b,
            poc,
            kind,
            self.parameters.dpb().max_dec_pic_buffering_minus1[0],
            unit.suppress_rasl,
        )?;
        if !unit.suppress_rasl {
            let seq = self.parameters.sequence();
            refs.command = Some(super::hevc_refs::Command {
                kind,
                ids,
                profile: seq.profile,
                extent: ash::vk::Extent2D {
                    width: seq.coded_width,
                    height: seq.coded_height,
                },
                range: packet.bytes.len() as u64,
            });
        }
        if unit.starts_sequence {
            if discard || kind == 21 {
                self.reset();
            } else {
                self.finish(&mut output);
            }
        }
        if display && !unit.suppress_rasl {
            self.queue.insert(poc, tag, &mut output)?;
        }
        self.references = next;
        // Exclude leading pictures and sub-layer non-reference pictures
        // from the previous temporal-layer-zero reference used for wrap.
        if !matches!(kind, 0 | 2 | 4 | 6..=9) {
            self.previous = Some(poc);
        }
        if packet.end_of_sequence || packet.end_of_stream {
            self.finish(output);
        }
        Ok(refs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use alloc::vec::Vec;

    #[test]
    fn signed_wrap_and_half_range_ties() {
        for (prev, low, expected) in [(15, 0, 16), (0, 15, -1), (-1, 0, 0), (8, 0, 16), (0, 8, 8)] {
            assert_eq!(picture_order(prev, low, 16), Ok(expected));
        }
        assert!(picture_order(i32::MAX, 0, 16).is_err());
        assert!(picture_order(i32::MIN, 15, 16).is_err());
    }

    #[test]
    fn window_rejects_late_or_duplicate_pictures_without_mutating_queue() {
        let mut q = Queue::new(2);
        let mut tags = Vec::new();
        let mut emit = |t| tags.push(t);
        q.insert(3, 10, &mut emit).unwrap();
        q.insert(1, 11, &mut emit).unwrap();
        assert!(q.insert(1, 12, &mut emit).is_err());
        q.insert(2, 13, &mut emit).unwrap();
        assert!(q.insert(0, 14, &mut emit).is_err());
        q.emit(&mut emit);
        q.emit(&mut emit);
        assert_eq!(tags, [11, 13, 10]);
    }

    #[test]
    fn both_reorder_limits_allow_a_full_window() {
        for limit in [0, 15] {
            let mut q = Queue::new(limit);
            let mut tags = Vec::new();
            for n in (0..=limit).rev() {
                q.insert(n as i32, n as u64, &mut |t| tags.push(t)).unwrap();
            }
            assert_eq!(q.len, limit);
            assert_eq!(tags, [0]);
        }
    }
}
