//! Ada C9B7 (NVENC 8.2). See NVIDIA open-gpu-doc classes/video/
//! clc9b7.h and nvenc_drv.h, sections 2 and 3. All GPU addresses are
//! derived from one driver-owned mapping. No address comes from pixels.
use super::{classes, put, read, rm, Error};

pub(super) const CLASS: u32 = 0xc9b7;
const SETUP: usize = rm::RING_BYTES;
const STATUS: usize = SETUP + 4096;
const HISTORY: usize = STATUS + 4096;
const SLICE: usize = 512;
const ME: usize = SLICE + 128;
const MD: usize = ME + 192;
const QUANT: usize = MD + 128;

fn page(n: usize) -> usize {
    (n + 4095) & !4095
}

pub(super) struct Layout {
    pub width: u16,
    pub height: u16,
    pub bytes: usize,
    pub max_packet: usize,
    pitch: usize,
    coloc: usize,
    input: usize,
    luma: usize,
    surface: usize,
    output: usize,
    level: u8,
}

#[derive(Clone, Copy)]
pub(super) struct Picture {
    pub seq: u32,
    pub key: bool,
    pub num: u8,
    pub idr_id: u8,
}

impl Layout {
    pub fn new(device: u16, width: u16, height: u16) -> Result<Self, Error> {
        if classes(device).map(|c| c.nvenc) != Some(CLASS) {
            // CFB7 on Blackwell has its own class and firmware contract.
            return Err(Error::Unsupported);
        }
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || w > 4096 || h > 4096 || w * h > 4096 * 2160 || (w | h) & 15 != 0 {
            return Err(Error::Invalid);
        }
        let blocks = w * h / 256;
        let level = match blocks {
            0..=3600 if w.max(h) <= 169 * 16 => 32,
            0..=8704 => 42,
            _ => 52,
        };
        // One history row plus margin, 16 motion vectors per macroblock.
        let coloc = HISTORY + page((w / 16 + 16) * 192);
        let input = coloc + page(blocks * 64);
        let pitch = (w + 255) & !255;
        let luma = pitch * h;
        let surface = page(luma + pitch * ((h / 2 + 15) & !15));
        let output = input + 3 * surface; // source and two alternating reconstructions
        let max_packet = blocks * 416 + 4096;
        let bytes = output + page(max_packet);
        Ok(Self {
            width,
            height,
            bytes,
            max_packet,
            pitch,
            coloc,
            input,
            luma,
            surface,
            output,
            level,
        })
    }

    fn setup(&self, buf: &mut [u8], pic: Picture) {
        buf.fill(0);
        put(buf, 0, 0xc9b70006);
        for off in [4, 36, 68] {
            put(
                buf,
                off,
                (self.width - 1) as u32 | (((self.height - 1) as u32) << 16),
            );
            put(buf, off + 4, (self.pitch as u32) * 0x10001);
            put(buf, off + 28, 1 << 7); // NV12, tiled 16x16, separate Y/UV methods
        }
        // Progressive Baseline, 4:2:0, 4-bit frame_num, POC type 2.
        put(buf, 100, 0x10090042 | (self.level as u32) << 8);
        put(buf, 108, 1 << 6); // deblocking_filter_control_present_flag
        buf[113..122].fill(26); // QP / minQP / maxQP
        put(buf, 372, (self.max_packet - 4096) as u32);
        buf[380] = pic.num;
        if pic.key {
            buf[384] = pic.idr_id;
        } else {
            buf[216] = 2;
        } // temporal distance L0[0]
        for (i, offset) in [SLICE, ME, MD, QUANT].iter().enumerate() {
            put(buf, 396 + i * 4, *offset as u32);
        }
        put(buf, 412, (self.coloc - HISTORY) as u32);
        put(buf, 416, (self.max_packet - 64) as u32); // leave room for Annex-B parameter sets
        buf[424] = 0x30 | if pic.key { 3 << 2 } else { 0 }; // frame, reference, static slices
        buf[430] = 3 | 1 << 3; // H.264, 4-byte start code
        buf[451] = 1;
        buf[454..456].copy_from_slice(&(self.height / 16).to_le_bytes());
        let blocks = u32::from(self.width) * u32::from(self.height) / 256;
        put(buf, SLICE, blocks | (26 << 19));
        put(buf, SLICE + 8, (26 << 8) | (26 << 16) | (1 << 25)); // no deblocking
                                                                 // One table each. Neutral biases, zero dead zones and no QPP.
                                                                 // Evaluate all Baseline intra modes. P pictures additionally test
                                                                 // zero-motion L0 prediction and P-skip for unchanged desktop areas.
        put(buf, MD + 4, 0x1ff | (15 << 18) | (15 << 22));
        if !pic.key {
            buf[ME + 23] = 0x90; // predsrc.const_mv_explicit + const_mv_enable
            put(buf, MD + 8, 1 | (1 << 27)); // L0 16x16 and pskip_enable
        }
    }

    pub fn prepare(
        &self,
        mem: &mut [u8],
        va: u64,
        pixels: &[u32],
        stride: usize,
        pic: Picture,
    ) -> u32 {
        self.setup(&mut mem[SETUP..STATUS], pic);
        mem[STATUS..HISTORY].fill(0);
        put(mem, rm::FENCE, 0);
        self.upload(
            &mut mem[self.input..self.input + self.surface],
            pixels,
            stride,
        );
        // Increasing-method packets, subchannel 0, byte offsets in the class
        // headers. All video surface offsets are in units of 256 bytes.
        let address = |off: usize| ((va + off as u64) >> 8) as u32;
        let mut cursor = rm::PUSH;
        let mut method = |offset: u32, values: &[u32]| {
            put(
                mem,
                cursor,
                1 << 29 | (values.len() as u32) << 16 | offset >> 2,
            );
            cursor += 4;
            for &v in values {
                put(mem, cursor, v);
                cursor += 4;
            }
        };
        let idx = ((pic.seq - 1) & 1) as usize;
        let recon = self.input + self.surface * (1 + idx);
        let reference = self.input + self.surface * (2 - idx);
        method(0, &[CLASS]);
        method(0x200, &[1]); // application H.264
        method(0x700, &[3, pic.seq]); // codec type H.264, constant QP
        method(0x710, &[address(SETUP)]);
        method(
            0x718,
            &[address(STATUS), address(self.output), address(HISTORY)],
        );
        method(
            0x72c,
            &[address(self.coloc), address(recon), address(self.input)],
        );
        method(0x740, &[address(self.input + self.luma)]);
        method(0x74c, &[address(recon + self.luma)]);
        if !pic.key {
            method(0x400, &[address(reference)]);
            method(0x440, &[address(reference + self.luma)]);
        }
        let fence = va + rm::FENCE as u64;
        method(0x240, &[(fence >> 32) as u32, fence as u32, pic.seq]);
        method(0x300, &[0, 0]); // EXECUTE then SEMAPHORE_D release, one word and flush
        let words = (cursor - rm::PUSH) / 4;
        let entry = (va + rm::PUSH as u64) | ((words as u64) << 42);
        let slot = (pic.seq - 1) % super::ENTRIES;
        mem[slot as usize * 8..slot as usize * 8 + 8].copy_from_slice(&entry.to_le_bytes());
        (slot + 1) % super::ENTRIES
    }

    pub fn finish(&self, mem: &[u8], pic: Picture, out: &mut [u8]) -> Result<usize, Error> {
        let stat = &mem[STATUS..HISTORY];
        if read(mem, rm::FENCE) != pic.seq || read(stat, 0) != pic.seq || read(stat, 4) != 0 {
            return Err(Error::Device);
        }
        let bits = read(stat, 8) as usize;
        let n = bits / 8;
        let expected_type = if pic.key { 3 } else { 0 };
        if bits % 8 != 0
            || n < 6
            || n > self.max_packet - 64
            || read(stat, 16) != (1 << 16) | expected_type
            || read(stat, 32) != 0
            || read(stat, 36) as usize != n - 1
        {
            return Err(Error::Bitstream);
        }
        let slice = &mem[self.output..self.output + n];
        if slice[..4] != [0, 0, 0, 1]
            || slice[4] & 0x9f != if pic.key { 5 } else { 1 }
            || slice[4] & 0x60 == 0
        {
            return Err(Error::Bitstream);
        }
        let prefix = if pic.key { self.parameters(out) } else { 0 };
        out[prefix..prefix + n].copy_from_slice(slice);
        Ok(prefix + n)
    }

    /// Build the SPS and PPS corresponding to the firmware slice settings.
    /// Two Exp-Golomb-coded dimensions <= 256 MB fit alongside the fixed VUI.
    fn parameters(&self, out: &mut [u8]) -> usize {
        let mut bits = 0b110110100u128; // SPS ID 0, log2-4=0, POC 2, one reference, no gaps
        let mut len = 9;
        for value in [self.width / 16, self.height / 16] {
            let count = 2 * value.ilog2() + 1;
            bits = (bits << count) | u128::from(value);
            len += count;
        }
        // Frame only, direct 8x8, no crop, VUI full range BT.709, stop bit.
        bits = (bits << 43) | (0xd37010101u128 << 7) | 1;
        len += 43;
        let count = (len + 7) / 8;
        let data = (bits << (8 * count - len)).to_be_bytes();
        out[..8].copy_from_slice(&[0, 0, 0, 1, 0x67, 66, 0xc0, self.level]);
        let mut i = 8;
        for &b in &data[16 - count as usize..] {
            if b <= 3 && out[i - 2..i] == [0, 0] {
                out[i] = 3;
                i += 1;
            }
            out[i] = b;
            i += 1;
        }
        out[i..i + 8].copy_from_slice(&[0, 0, 0, 1, 0x68, 0xce, 0x3c, 0x80]);
        i + 8
    }

    /// Full-range BT.709 with a 2x2 chroma box filter. Each plane is stored
    /// as rows of 16-byte by 16-row tiles, with UV interleaved.
    fn upload(&self, dst: &mut [u8], pixels: &[u32], stride: usize) {
        let tile = |x: usize, y: usize| {
            (y / 16) * self.pitch * 16 + (x / 16) * 256 + (y % 16) * 16 + x % 16
        };
        for y in (0..self.height as usize).step_by(2) {
            for x in (0..self.width as usize).step_by(2) {
                let (mut cb, mut cr) = (0, 0);
                let pos = tile(x, y);
                for dy in 0..2 {
                    for dx in 0..2 {
                        let p = pixels[(y + dy) * stride + x + dx];
                        let (r, g, b) = (
                            ((p >> 16) & 255) as i32,
                            ((p >> 8) & 255) as i32,
                            (p & 255) as i32,
                        );
                        dst[pos + dy * 16 + dx] =
                            ((3483 * r + 11718 * g + 1183 * b + 8192) >> 14) as u8;
                        cb += -1877 * r - 6315 * g + 8192 * b;
                        cr += 8192 * r - 7441 * g - 751 * b;
                    }
                }
                let uv = self.luma + tile(x, y / 2);
                dst[uv] = (128 + ((cb + 32768) >> 16)).clamp(0, 255) as u8;
                dst[uv + 1] = (128 + ((cr + 32768) >> 16)).clamp(0, 255) as u8;
            }
        }
    }
}
