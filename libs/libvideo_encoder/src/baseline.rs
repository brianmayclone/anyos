//! ITU-T H.264 sections 7.3, 7.4 and 8.5. A single progressive slice,
//! 8-bit 4:2:0 and one short-term reference. Changed macroblocks use I_PCM.
//! P_Skip predicts motion (0,0) because no other motion vectors are coded.
//! With the deblocking filter disabled, skipped samples remain bit-exact.
use super::{Error, Result, Size};
use alloc::vec::Vec;

type Block = [u8; 384];
pub(super) struct Baseline {
    reference: Vec<Block>,
    frame_num: u32,
    idr_id: u32,
}

impl Baseline {
    pub fn new(s: Size) -> Result<Self> {
        let mut reference = Vec::new();
        reference
            .try_reserve_exact(s.blocks())
            .map_err(|_| Error::NoMemory)?;
        reference.resize(s.blocks(), [0; 384]);
        Ok(Self {
            reference,
            frame_num: 0,
            idr_id: 0,
        })
    }

    pub fn encode(
        &mut self,
        s: Size,
        rgb: &[u32],
        previous: &[u32],
        stride: usize,
        key: bool,
        out: &mut Vec<u8>,
    ) {
        if key {
            parameters(s, out);
            self.frame_num = 0;
        }
        let mut b = Bits::start(out, if key { 0x65 } else { 0x41 });
        b.ue(0); // first_mb_in_slice
        b.ue(if key { 2 } else { 0 }); // I or P
        b.ue(0); // pic_parameter_set_id
        b.put(self.frame_num, 4);
        if key {
            b.ue(self.idr_id);
            self.idr_id ^= 1;
            b.put(0, 2); // no_output_of_prior_pics_flag, long_term_reference_flag
        } else {
            // Default reference count and order. Sliding window marking.
            b.put(0, 3);
        }
        b.ue(0); // slice_qp_delta = se(0)
        b.ue(1); // disable_deblocking_filter_idc
        let mut skip = 0;
        for (index, reference) in self.reference.iter_mut().enumerate() {
            let x = (index % (s.coded_w / 16)) * 16;
            let y = (index / (s.coded_w / 16)) * 16;
            if !key && !previous.is_empty() {
                let width = (s.w - x).min(16);
                if (y..(y + 16).min(s.h)).all(|row| {
                    let start = row * stride + x;
                    rgb[start..start + width] == previous[start..start + width]
                }) {
                    skip += 1;
                    continue;
                }
            }
            let mut block = [0; 384];
            convert(&mut block, s, rgb, stride, x, y);
            if !key {
                if block == *reference {
                    skip += 1;
                    continue;
                }
                b.ue(skip);
                skip = 0;
            }
            b.ue(if key { 25 } else { 30 }); // I_PCM in an I or P slice
            b.align();
            // Escape start codes in full-range I_PCM data, including
            // any pair of zero bytes spanning a block and its header.
            if !block.contains(&0) && b.zeroes == 0 {
                b.out.extend_from_slice(&block);
            } else {
                for &byte in &block {
                    if b.zeroes == 2 && byte < 4 {
                        b.out.push(3);
                        b.zeroes = 0;
                    }
                    b.out.push(byte);
                    b.zeroes = if byte == 0 { b.zeroes + 1 } else { 0 };
                }
            }
            *reference = block;
        }
        if skip > 0 {
            b.ue(skip);
        }
        b.finish();
        self.frame_num = (self.frame_num + 1) & 15;
    }
}

fn parameters(s: Size, out: &mut Vec<u8>) {
    let mut b = Bits::start(out, 0x67);
    b.put(66, 8); // Baseline
    b.put(0xc0, 8); // constraint_set0, constraint_set1
    let level = match s.blocks() {
        // Level 3.2 restricts either dimension to sqrt(8*MaxFS) MBs.
        0..=3600 if s.coded_w.max(s.coded_h) <= 169 * 16 => 32,
        0..=8704 => 42,
        _ => 52,
    };
    b.put(level, 8);
    b.ue(0); // seq_parameter_set_id
    b.ue(0); // log2_max_frame_num_minus4
    b.ue(2); // pic_order_cnt_type
    b.ue(1); // max_num_ref_frames
    b.put(0, 1); // gaps_in_frame_num_value_allowed_flag
    b.ue((s.coded_w / 16 - 1) as u32);
    b.ue((s.coded_h / 16 - 1) as u32);
    b.put(0b1101, 4); // frame-only, direct_8x8, no cropping, VUI
    b.put(0b00110111, 8); // video signal present, full range and colour description
    b.put(0x010101, 24); // BT.709 primaries, transfer and matrix
    b.put(0, 6); // no chroma location, timing, HRD, pic_struct or restrictions
    b.finish();

    let mut b = Bits::start(out, 0x68);
    b.ue(0);
    b.ue(0); // PPS, SPS IDs
    b.put(0, 2); // CAVLC, no field POC
    b.ue(0); // one slice group
    b.ue(0);
    b.ue(0); // one reference per list
    b.put(0, 3); // unweighted prediction
    b.ue(0);
    b.ue(0);
    b.ue(0); // QP=26, QS=26, chroma offset=0
    b.put(0b100, 3); // deblocking control present
    b.finish();
}

/// MS-RDPEGFX 3.3.8.3.1 full-range BT.709 with box-filtered 2x2 chroma. Replicate edge
/// samples, including odd widths and heights, without reading row padding.
fn convert(dst: &mut Block, s: Size, rgb: &[u32], stride: usize, x: usize, y: usize) {
    for v in (0..16).step_by(2) {
        for u in (0..16).step_by(2) {
            let (mut cb, mut cr) = (0, 0);
            for j in v..v + 2 {
                let row = (y + j).min(s.h - 1) * stride;
                for i in u..u + 2 {
                    let p = rgb[row + (x + i).min(s.w - 1)];
                    let (r, g, b) = (
                        ((p >> 16) & 255) as i32,
                        ((p >> 8) & 255) as i32,
                        (p & 255) as i32,
                    );
                    dst[j * 16 + i] = ((3483 * r + 11718 * g + 1183 * b + 8192) >> 14) as u8;
                    cb += -1877 * r - 6315 * g + 8192 * b;
                    cr += 8192 * r - 7441 * g - 751 * b;
                }
            }
            let at = v / 2 * 8 + u / 2;
            dst[256 + at] = (128 + ((cb + 32768) >> 16)).clamp(0, 255) as u8;
            dst[320 + at] = (128 + ((cr + 32768) >> 16)).clamp(0, 255) as u8;
        }
    }
}

struct Bits<'a> {
    out: &'a mut Vec<u8>,
    byte: u8,
    used: u32,
    zeroes: u8,
}
impl<'a> Bits<'a> {
    fn start(out: &'a mut Vec<u8>, header: u8) -> Self {
        out.extend_from_slice(&[0, 0, 0, 1, header]);
        Self {
            out,
            byte: 0,
            used: 0,
            zeroes: 0,
        }
    }
    fn put(&mut self, value: u32, n: u32) {
        for i in (0..n).rev() {
            self.byte = (self.byte << 1) | ((value >> i) & 1) as u8;
            self.used += 1;
            if self.used == 8 {
                if self.zeroes == 2 && self.byte < 4 {
                    self.out.push(3);
                    self.zeroes = 0;
                }
                self.out.push(self.byte);
                self.zeroes = if self.byte == 0 { self.zeroes + 1 } else { 0 };
                self.byte = 0;
                self.used = 0;
            }
        }
    }
    fn ue(&mut self, value: u32) {
        let n = (value + 1).ilog2();
        self.put(0, n);
        self.put(value + 1, n + 1);
    }
    fn align(&mut self) {
        if self.used != 0 {
            self.put(0, 8 - self.used);
        }
    }
    fn finish(mut self) {
        self.put(1, 1);
        self.align();
    }
}
