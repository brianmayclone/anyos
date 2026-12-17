//! H.264 constrained baseline, CAVLC, one slice and one reference.
//! Firmware fills first_mb_in_slice and slice_qp_delta in the template.
use super::{Error, Layout};

#[derive(Default)]
struct Bits {
    bytes: [u8; 32],
    n: usize,
}
impl Bits {
    fn put(&mut self, value: u32, width: u32) {
        for shift in (0..width).rev() {
            self.bytes[self.n / 8] |= (((value >> shift) & 1) as u8) << (7 - self.n % 8);
            self.n += 1;
        }
    }
    fn ue(&mut self, v: u32) {
        self.put(v + 1, 63 - 2 * (v + 1).leading_zeros());
    }
    fn finish(mut self, id: u8, dst: &mut [u8]) -> Result<usize, Error> {
        self.put(1, 1);
        dst.get_mut(..5)
            .ok_or(Error::Buffer)?
            .copy_from_slice(&[0, 0, 0, 1, id]);
        let mut n = 5;
        let mut zeroes = 0;
        for &b in &self.bytes[..self.n.div_ceil(8)] {
            if b <= 3 && zeroes == 2 {
                *dst.get_mut(n).ok_or(Error::Buffer)? = 3;
                n += 1;
                zeroes = 0;
            }
            *dst.get_mut(n).ok_or(Error::Buffer)? = b;
            n += 1;
            zeroes = if b == 0 { zeroes + 1 } else { 0 };
        }
        Ok(n)
    }
}

pub(super) fn headers(l: Layout, out: &mut [u8]) -> Result<usize, Error> {
    let mut b = Bits::default();
    b.put(66, 8);
    b.put(0xc0, 8);
    b.put(l.level(), 8);
    b.ue(0);
    b.ue(4); // 8 bits for frame_num
    b.ue(2); // POC from frame number
    b.ue(1); // one short-term reference
    b.put(0, 1);
    b.ue(l.width / 16 - 1);
    b.ue(l.height / 16 - 1);
    b.put(0b1101, 4); // progressive, direct_8x8, no crop, VUI
    b.put(0b001, 3); // video signal type present
    b.put(0b10111, 5); // unspecified format, full range, colour description
    b.put(0x010101, 24); // BT.709
    b.put(0, 6); // no chroma location, timing, HRD, pic_struct, restrictions
    let n = b.finish(0x67, out)?;
    let mut b = Bits::default();
    b.ue(0);
    b.ue(0);
    b.put(0, 2);
    b.ue(0);
    b.ue(0);
    b.ue(0);
    b.put(0, 3);
    b.ue(0);
    b.ue(0);
    b.ue(0);
    b.put(0b100, 3);
    Ok(n + b.finish(0x68, &mut out[n..])?)
}

pub(super) fn template(frame: u8, idr_id: u8) -> [u32; 48] {
    let mut t = [0; 48];
    let idr = frame == 0;
    t[0] = if idr { 0x65000000 } else { 0x41000000 };
    let mut b = Bits::default();
    b.ue(if idr { 7 } else { 5 });
    b.ue(0);
    b.put(frame as u32, 8);
    if idr {
        b.ue(idr_id as u32);
        b.put(0, 2);
    } else {
        b.put(0, 3); // defaults, no list reorder, sliding window marking
    }
    t[1] = u32::from_be_bytes(b.bytes[..4].try_into().unwrap());
    t[2] = 0xe0000000; // deblocking enabled, both offsets zero
    t[16..26].copy_from_slice(&[1, 8, 0x20000, 0, 1, b.n as u32, 0x20001, 0, 1, 3]);
    t
}
