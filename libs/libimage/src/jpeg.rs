// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! JPEG (JFIF) decoder — Baseline (SOF0) and Progressive (SOF2).
//!
//! Supports 8-bit precision, 1-3 components, chroma subsampling 4:4:4,
//! 4:2:2 and 4:2:0, restart intervals, and the full progressive scan model
//! (DC initial + refinement, AC initial + refinement with EOB runs).
//!
//! The sample planes live in a scratch buffer of the caller.
//! Fixed-point integer math only (no FPU).

mod bits;
mod colors;
mod scan;
mod transform;

use crate::types::*;
use crate::jpeg_tables::*;
use alloc::{vec, vec::Vec};
use bits::HuffTable;

macro_rules! trace { ($($arg:tt)*) => {}; }

macro_rules! fail { ($code:expr, $($arg:tt)*) => { return $code; }; }

// ---------------------------------------------------------------------------
// JPEG markers
// ---------------------------------------------------------------------------

const M_SOI: u8 = 0xD8;
const M_EOI: u8 = 0xD9;
const M_SOF0: u8 = 0xC0; // Baseline DCT, 8-bit
const M_SOF1: u8 = 0xC1; // Extended sequential DCT, 8/12-bit Huffman
const M_SOF2: u8 = 0xC2; // Progressive DCT
const M_DHT: u8 = 0xC4;
const M_DQT: u8 = 0xDB;
const M_DRI: u8 = 0xDD;
const M_SOS: u8 = 0xDA;
const M_APP14: u8 = 0xEE;

// Maximum image dimensions we support
const MAX_DIM: u32 = 16384;
// Max components: Y, Cb, Cr, K (for CMYK / YCCK).
const MAX_COMP: usize = 4;
// Max quantization tables (per JPEG: 4 selectors).
const MAX_QTABLES: usize = 4;

// Adobe APP14 color-transform values.
// 0 = no transform: 3-comp RGB, 4-comp CMYK
// 1 = YCbCr (3-comp)
// 2 = YCCK (4-comp, equivalent to YCbCr+K with K not transformed)
const ADOBE_TRANSFORM_UNKNOWN: u8 = 0xFF;

// ---------------------------------------------------------------------------
// Helper: read big-endian values from byte slice
// ---------------------------------------------------------------------------

fn read_u16_be(data: &[u8], off: usize) -> u16 {
    ((data[off] as u16) << 8) | data[off + 1] as u16
}

// ---------------------------------------------------------------------------
// Frame / Component info
// ---------------------------------------------------------------------------

#[derive(Copy, Clone)]
struct Component {
    id: u8,
    h_samples: u8,
    v_samples: u8,
    qt_id: u8,
    dc_table: u8,
    ac_table: u8,
    dc_pred: i32,
    /// For progressive: number of horizontal blocks across the whole image.
    blocks_x: u32,
    /// Number of vertical blocks across the whole image.
    blocks_y: u32,
    /// Place of the first block of this component among the coefficients.
    /// Only used by the progressive path.
    coef_offset: u32,
}

struct FrameInfo {
    width: u16,
    height: u16,
    num_comp: u8,
    progressive: bool,
    /// Sample precision in bits (8 or 12).
    precision: u8,
    comp: [Component; MAX_COMP],
    max_h: u8,
    max_v: u8,
    /// Adobe APP14 color transform (0xFF if no APP14 marker present).
    /// 0 = unknown/RGB/CMYK, 1 = YCbCr, 2 = YCCK.
    adobe_transform: u8,
}

impl FrameInfo {
    const fn new() -> Self {
        const COMP_INIT: Component = Component {
            id: 0, h_samples: 1, v_samples: 1, qt_id: 0,
            dc_table: 0, ac_table: 0, dc_pred: 0,
            blocks_x: 0, blocks_y: 0, coef_offset: 0,
        };
        FrameInfo {
            width: 0, height: 0, num_comp: 0, progressive: false,
            precision: 8,
            comp: [COMP_INIT; MAX_COMP],
            max_h: 1, max_v: 1,
            adobe_transform: ADOBE_TRANSFORM_UNKNOWN,
        }
    }
}

// ---------------------------------------------------------------------------
// Public API: probe
// ---------------------------------------------------------------------------

/// Detect a JPEG file and return metadata. Recognises SOF0 (baseline) and
/// SOF2 (progressive) frames.
pub fn probe(data: &[u8]) -> Option<ImageInfo> {
    if data.len() < 4 || data[0] != 0xFF || data[1] != M_SOI {
        return None;
    }

    let mut pos: usize = 2;
    while pos + 4 <= data.len() {
        if data[pos] != 0xFF {
            pos += 1;
            continue;
        }
        while pos + 1 < data.len() && data[pos + 1] == 0xFF {
            pos += 1;
        }
        if pos + 1 >= data.len() {
            break;
        }

        let marker = data[pos + 1];
        pos += 2;

        if marker == M_EOI || marker == 0x00 {
            break;
        }
        if marker == M_SOI {
            continue;
        }

        if pos + 2 > data.len() {
            break;
        }
        let seg_len = read_u16_be(data, pos) as usize;
        if seg_len < 2 || pos + seg_len > data.len() {
            break;
        }

        let is_sof = marker == M_SOF0 || marker == M_SOF1 || marker == M_SOF2;
        if is_sof {
            if seg_len < 8 {
                return None;
            }
            let precision = data[pos + 2];
            if precision != 8 && precision != 12 {
                return None;
            }
            let height = read_u16_be(data, pos + 3) as u32;
            let width = read_u16_be(data, pos + 5) as u32;
            let num_comp = data[pos + 7] as u32;

            if width == 0 || height == 0 || width > MAX_DIM || height > MAX_DIM {
                return None;
            }
            if num_comp == 0 || num_comp > MAX_COMP as u32 {
                return None;
            }

            let mut max_h: u32 = 1;
            let mut max_v: u32 = 1;
            let mut hv_per_comp = [(1u32, 1u32); MAX_COMP];
            if pos + 8 + (num_comp as usize) * 3 <= pos + seg_len {
                for i in 0..num_comp as usize {
                    let off = pos + 8 + i * 3;
                    let hv = data[off + 1];
                    let h = (hv >> 4) as u32;
                    let v = (hv & 0x0F) as u32;
                    if h > max_h { max_h = h; }
                    if v > max_v { max_v = v; }
                    hv_per_comp[i] = (h, v);
                }
            }

            if num_comp == 1 {
                (max_h, max_v, hv_per_comp[0]) = (1, 1, (1, 1));
            }

            let mcu_w = max_h * 8;
            let mcu_h = max_v * 8;
            let mcus_x = (width + mcu_w - 1) / mcu_w;
            let mcus_y = (height + mcu_h - 1) / mcu_h;

            let mut plane_total: u32 = 0;
            let mut coef_total: u32 = 0;
            for i in 0..num_comp as usize {
                let (h, v) = hv_per_comp[i];
                let pw = mcus_x * h * 8;
                let ph = mcus_y * v * 8;
                plane_total += pw * ph;
                coef_total += mcus_x * h * mcus_y * v * 64; // i16 elements
            }

            // Progressive needs the coefficient buffer too.
            let coef_bytes = if marker == M_SOF2 { coef_total * 2 } else { 0 };

            // Generous slack for alignment + Huffman scratch.
            let scratch = plane_total + coef_bytes + 4096;

            return Some(ImageInfo {
                width,
                height,
                format: FMT_JPEG,
                scratch_needed: scratch,
            });
        }

        pos += seg_len;
    }

    None
}

// ---------------------------------------------------------------------------
// Public API: decode
// ---------------------------------------------------------------------------

/// Decode a JPEG (baseline or progressive) into ARGB8888 pixels.
pub fn decode(data: &[u8], out: &mut [u32], scratch: &mut [u8]) -> i32 {
    if data.len() < 4 || data[0] != 0xFF || data[1] != M_SOI {
        fail!(ERR_INVALID_DATA, "");
    }

    let mut frame = FrameInfo::new();
    let mut quant = [[0i32; 64]; MAX_QTABLES];
    let mut tables = Tables { dc: vec![HuffTable::new(); 4], ac: vec![HuffTable::new(); 4] };
    let mut restart_interval: u16 = 0;

    // ── Parse markers up to first SOS, collecting frame info + tables. ──
    let mut pos: usize = 2;
    let mut sof_seen = false;
    let mut sos_pos: usize = 0;
    // Per-scan state, populated when we hit SOS.
    let mut scan_ns: usize = 0;
    let mut scan_comp_indices: [usize; MAX_COMP] = [0; MAX_COMP];
    let mut scan_ss: u8 = 0;
    let mut scan_se: u8 = 63;
    let mut scan_ah: u8 = 0;
    let mut scan_al: u8 = 0;

    loop {
        if pos + 2 > data.len() {
            fail!(ERR_INVALID_DATA, "");
        }
        if data[pos] != 0xFF {
            pos += 1;
            continue;
        }
        while pos + 1 < data.len() && data[pos + 1] == 0xFF {
            pos += 1;
        }
        if pos + 1 >= data.len() {
            fail!(ERR_INVALID_DATA, "");
        }
        let marker = data[pos + 1];
        pos += 2;

        if marker == M_EOI || marker == 0x00 {
            fail!(ERR_INVALID_DATA, "");
        }
        if marker == M_SOI {
            continue;
        }

        if marker == M_SOS {
            if !sof_seen {
                fail!(ERR_INVALID_DATA, "");
            }
            if pos + 2 > data.len() {
                fail!(ERR_INVALID_DATA, "");
            }
            let seg_len = read_u16_be(data, pos) as usize;
            if seg_len < 6 || pos + seg_len > data.len() {
                fail!(ERR_INVALID_DATA, "");
            }
            let ns = data[pos + 2] as usize;
            if ns == 0 || ns > MAX_COMP || seg_len < 6 + 2 * ns {
                fail!(ERR_INVALID_DATA, "");
            }
            for i in 0..ns {
                let off = pos + 3 + i * 2;
                let comp_id = data[off];
                let td_ta = data[off + 1];
                let td = td_ta >> 4;
                let ta = td_ta & 0x0F;
                let mut found = false;
                for c in 0..frame.num_comp as usize {
                    if frame.comp[c].id == comp_id {
                        frame.comp[c].dc_table = td;
                        frame.comp[c].ac_table = ta;
                        scan_comp_indices[i] = c;
                        found = true;
                        break;
                    }
                }
                if !found {
                    fail!(ERR_INVALID_DATA, "");
                }
            }
            // Ss, Se, Ah, Al
            let off = pos + 3 + ns * 2;
            scan_ss = data[off];
            scan_se = data[off + 1];
            let ah_al = data[off + 2];
            scan_ah = ah_al >> 4;
            scan_al = ah_al & 0x0F;
            scan_ns = ns;
            sos_pos = pos + seg_len;
            break;
        }

        if pos + 2 > data.len() {
            fail!(ERR_INVALID_DATA, "");
        }
        let seg_len = read_u16_be(data, pos) as usize;
        if seg_len < 2 || pos + seg_len > data.len() {
            fail!(ERR_INVALID_DATA, "");
        }

        match marker {
            M_SOF0 | M_SOF1 | M_SOF2 => {
                if seg_len < 8 {
                    fail!(ERR_INVALID_DATA, "");
                }
                let precision = data[pos + 2];
                if precision != 8 && precision != 12 {
                    fail!(ERR_UNSUPPORTED, "");
                }
                frame.precision = precision;
                frame.height = read_u16_be(data, pos + 3);
                frame.width = read_u16_be(data, pos + 5);
                frame.num_comp = data[pos + 7];
                frame.progressive = marker == M_SOF2;

                if frame.width == 0 || frame.height == 0
                    || frame.width as u32 > MAX_DIM || frame.height as u32 > MAX_DIM
                {
                    fail!(ERR_INVALID_DATA, "");
                }
                if frame.num_comp == 0 || frame.num_comp > MAX_COMP as u8 {
                    fail!(ERR_UNSUPPORTED, "");
                }

                let mut max_h: u8 = 1;
                let mut max_v: u8 = 1;
                for i in 0..frame.num_comp as usize {
                    let off = pos + 8 + i * 3;
                    if off + 2 >= pos + seg_len {
                        fail!(ERR_INVALID_DATA, "");
                    }
                    frame.comp[i].id = data[off];
                    let hv = data[off + 1];
                    frame.comp[i].h_samples = hv >> 4;
                    frame.comp[i].v_samples = hv & 0x0F;
                    frame.comp[i].qt_id = data[off + 2];
                    if frame.comp[i].qt_id as usize >= MAX_QTABLES {
                        fail!(ERR_INVALID_DATA, "quantization table");
                    }
                    if frame.comp[i].h_samples == 0 || frame.comp[i].h_samples > 4
                        || frame.comp[i].v_samples == 0 || frame.comp[i].v_samples > 4
                    {
                        fail!(ERR_UNSUPPORTED, "");
                    }
                    if frame.comp[i].h_samples > max_h {
                        max_h = frame.comp[i].h_samples;
                    }
                    if frame.comp[i].v_samples > max_v {
                        max_v = frame.comp[i].v_samples;
                    }
                }
                // The blocks of a single component simply follow each other,
                // whatever sampling the file names (T.81, A.2.2).
                if frame.num_comp == 1 {
                    (frame.comp[0].h_samples, frame.comp[0].v_samples) = (1, 1);
                    (max_h, max_v) = (1, 1);
                }
                frame.max_h = max_h;
                frame.max_v = max_v;
                sof_seen = true;
            }

            M_DQT => {
                let mut qpos = pos + 2;
                while qpos < pos + seg_len {
                    let pq_tq = data[qpos];
                    let precision_q = pq_tq >> 4;
                    let tq = (pq_tq & 0x0F) as usize;
                    qpos += 1;
                    if tq >= MAX_QTABLES {
                        fail!(ERR_INVALID_DATA, "");
                    }
                    for i in 0..64usize {
                        let zi = ZIGZAG[i] as usize;
                        if precision_q == 0 {
                            if qpos >= data.len() {
                                fail!(ERR_INVALID_DATA, "");
                            }
                            quant[tq][zi] = data[qpos] as i32;
                            qpos += 1;
                        } else {
                            if qpos + 1 >= data.len() {
                                fail!(ERR_INVALID_DATA, "");
                            }
                            quant[tq][zi] = read_u16_be(data, qpos) as i32;
                            qpos += 2;
                        }
                    }
                }
            }

            M_DHT => {
                let rc = tables.read(&data[pos + 2..pos + seg_len]);
                if rc != ERR_OK {
                    return rc;
                }
            }

            M_DRI => {
                if seg_len >= 4 {
                    restart_interval = read_u16_be(data, pos + 2);
                }
            }

            M_APP14 => {
                // Adobe APP14 marker: "Adobe\0" + 5 data bytes.
                //   bytes 2..7 : "Adobe"
                //   byte 7..8  : Version (u16)
                //   byte 9..10 : Flags0 (u16)
                //   byte 11..12: Flags1 (u16)
                //   byte 13    : Color transform
                if seg_len >= 14
                    && data[pos + 2] == b'A' && data[pos + 3] == b'd'
                    && data[pos + 4] == b'o' && data[pos + 5] == b'b'
                    && data[pos + 6] == b'e'
                {
                    frame.adobe_transform = data[pos + 13];
                }
            }

            _ => {}
        }

        pos += seg_len;
    }

    if !sof_seen || sos_pos == 0 || frame.width == 0 {
        fail!(ERR_INVALID_DATA, "");
    }

    // Populate any Huffman tables that the file omitted with the JPEG-spec
    // standard tables from T.81 Annex K. This makes MJPEG-style streams
    // (which leave out DHT markers) decode correctly. Tables that the file
    // explicitly defined via DHT are NOT overwritten.
    let standard: [(&mut HuffTable, _, &[u8]); 4] = {
        let ([dc0, dc1, ..], [ac0, ac1, ..]) = (&mut tables.dc[..], &mut tables.ac[..]) else { return ERR_INVALID_DATA };
        [
            (dc0, &STD_DC_LUMA_BITS, &STD_DC_LUMA_VALS),
            (dc1, &STD_DC_CHROMA_BITS, &STD_DC_CHROMA_VALS),
            (ac0, &STD_AC_LUMA_BITS, &STD_AC_LUMA_VALS),
            (ac1, &STD_AC_CHROMA_BITS, &STD_AC_CHROMA_VALS),
        ]
    };
    for (table, counts, symbols) in standard {
        if table.num_codes == 0 {
            table.build(counts, symbols);
        }
    }

    let width = frame.width as usize;
    let height = frame.height as usize;

    if out.len() < width * height {
        return ERR_BUFFER_TOO_SMALL;
    }

    // ── Scratch layout: planes (u8), then optionally coefficient buffer (i16). ──
    let mcu_w = frame.max_h as usize * 8;
    let mcu_h = frame.max_v as usize * 8;
    let mcus_x = (width + mcu_w - 1) / mcu_w;
    let mcus_y = (height + mcu_h - 1) / mcu_h;

    let mut plane_offset = [0usize; MAX_COMP];
    let mut plane_w = [0usize; MAX_COMP];
    let mut scratch_used = 0usize;

    for c in 0..frame.num_comp as usize {
        let pw = mcus_x * frame.comp[c].h_samples as usize * 8;
        let ph = mcus_y * frame.comp[c].v_samples as usize * 8;
        plane_w[c] = pw;
        plane_offset[c] = scratch_used;
        scratch_used += pw * ph;

        // Block grid for progressive (only used in SOF2 path).
        frame.comp[c].blocks_x = (mcus_x as u32) * frame.comp[c].h_samples as u32;
        frame.comp[c].blocks_y = (mcus_y as u32) * frame.comp[c].v_samples as u32;
    }

    if scratch_used > scratch.len() {
        return ERR_SCRATCH_TOO_SMALL;
    }

    let (planes, rest) = scratch.split_at_mut(scratch_used);
    planes.fill(0);

    if frame.progressive {
        let mut coef_total = 0;
        for comp in &mut frame.comp[..frame.num_comp as usize] {
            comp.coef_offset = coef_total;
            coef_total += comp.blocks_x * comp.blocks_y;
        }
        // SAFETY: every pattern of bits is an i16.
        let (_, coefs, _) = unsafe { rest.align_to_mut::<i16>() };
        let Some(coefs) = coefs.get_mut(..coef_total as usize * 64) else {
            return ERR_SCRATCH_TOO_SMALL;
        };
        coefs.fill(0);
        let coefs = coefs.as_chunks_mut::<64>().0;

        // Decode all scans into the coefficient buffer.
        let first = scan::Scan {
            entropy_pos: sos_pos, components: scan_ns, comp_indices: scan_comp_indices,
            ss: scan_ss, se: scan_se, ah: scan_ah, al: scan_al,
        };
        let rc = decode_progressive(data, first, &mut frame, &mut tables, restart_interval, coefs);
        if rc != ERR_OK {
            return rc;
        }

        // Dequantize + iDCT every block into its component plane.
        scan::finish_progressive(&frame, &quant, coefs, planes, &plane_offset, &plane_w);
    } else {
        // Baseline: single scan, decode-and-iDCT each block immediately.
        let rc = scan::decode_baseline(
            data, sos_pos, &mut frame, &tables, &quant, restart_interval,
            planes, &plane_offset, &plane_w, mcus_x, mcus_y,
        );
        if rc != ERR_OK {
            return rc;
        }
    }

    // ── Color conversion + chroma upsampling ──
    let planes = core::array::from_fn(|c| colors::Plane { samples: &planes[plane_offset[c]..], width: plane_w[c] });
    colors::convert(&frame, &planes, out);

    ERR_OK
}

/// The Huffman tables of a file.
struct Tables {
    dc: Vec<HuffTable>,
    ac: Vec<HuffTable>,
}

impl Tables {
    /// The contents of a DHT segment.
    fn read(&mut self, mut data: &[u8]) -> i32 {
        while let Some((&kind, rest)) = data.split_first() {
            let place = (kind & 0x0F) as usize;
            if place >= 4 {
                return ERR_UNSUPPORTED;
            }
            let Some((counts, rest)) = rest.split_first_chunk::<16>() else {
                return ERR_INVALID_DATA;
            };
            let total = counts.iter().map(|&count| count as usize).sum::<usize>();
            if total > 256 || total > rest.len() {
                return ERR_INVALID_DATA;
            }
            let tables = if kind >> 4 == 0 { &mut self.dc } else { &mut self.ac };
            tables[place].build(counts, &rest[..total]);
            data = &rest[total..];
        }
        ERR_OK
    }
}

// ---------------------------------------------------------------------------
// Progressive scan loop
// ---------------------------------------------------------------------------

fn decode_progressive(
    data: &[u8], mut scan: scan::Scan, frame: &mut FrameInfo, tables: &mut Tables,
    mut restart_interval: u16, coefs: &mut [[i16; 64]],
) -> i32 {
    loop {
        // ── Decode this scan into the coefficient buffer ──
        let (rc, mut pos) = scan::decode_progressive(data, &scan, frame, tables, restart_interval, coefs);
        if rc != ERR_OK {
            return rc;
        }

        // ── Walk markers until we hit another SOS or EOI ──
        loop {
            if pos + 2 > data.len() {
                fail!(ERR_INVALID_DATA, "");
            }
            if data[pos] != 0xFF {
                pos += 1;
                continue;
            }
            while pos + 1 < data.len() && data[pos + 1] == 0xFF {
                pos += 1;
            }
            if pos + 1 >= data.len() {
                fail!(ERR_INVALID_DATA, "");
            }
            let marker = data[pos + 1];
            pos += 2;

            if marker == M_EOI {
                return ERR_OK;
            }
            // Restart markers between scans: just skip.
            if (0xD0..=0xD7).contains(&marker) {
                continue;
            }
            if marker == 0x00 {
                continue;
            }

            if pos + 2 > data.len() {
                fail!(ERR_INVALID_DATA, "");
            }
            let seg_len = read_u16_be(data, pos) as usize;
            if seg_len < 2 || pos + seg_len > data.len() {
                fail!(ERR_INVALID_DATA, "");
            }

            match marker {
                M_DHT => {
                    let rc = tables.read(&data[pos + 2..pos + seg_len]);
                    if rc != ERR_OK {
                        return rc;
                    }
                }
                M_DRI => {
                    if seg_len >= 4 {
                        restart_interval = read_u16_be(data, pos + 2);
                    }
                }
                M_SOS => {
                    if seg_len < 6 {
                        fail!(ERR_INVALID_DATA, "");
                    }
                    let n = data[pos + 2] as usize;
                    if n == 0 || n > MAX_COMP || seg_len < 6 + 2 * n {
                        fail!(ERR_INVALID_DATA, "");
                    }
                    let mut new_comp = [0usize; MAX_COMP];
                    for i in 0..n {
                        let off = pos + 3 + i * 2;
                        let comp_id = data[off];
                        let td_ta = data[off + 1];
                        let td = td_ta >> 4;
                        let ta = td_ta & 0x0F;
                        let mut found = false;
                        for c in 0..frame.num_comp as usize {
                            if frame.comp[c].id == comp_id {
                                frame.comp[c].dc_table = td;
                                frame.comp[c].ac_table = ta;
                                new_comp[i] = c;
                                found = true;
                                break;
                            }
                        }
                        if !found {
                            fail!(ERR_INVALID_DATA, "");
                        }
                    }
                    let off = pos + 3 + n * 2;
                    scan = scan::Scan {
                        entropy_pos: pos + seg_len, components: n, comp_indices: new_comp,
                        ss: data[off], se: data[off + 1], ah: data[off + 2] >> 4, al: data[off + 2] & 0x0F,
                    };
                    break; // restart outer loop with the new scan
                }
                _ => {
                    // Skip APP/COM/etc.
                }
            }

            pos += seg_len;
        }
    }
}

// ---------------------------------------------------------------------------
// Host-only tests (cargo test --features host --lib)
// ---------------------------------------------------------------------------

#[cfg(all(test, feature = "host"))]
mod tests {
    use super::*;
    use alloc::vec;

    /// Damaged files must be refused, not stop the program.
    #[test]
    fn huffman_table_with_too_many_codes() {
        let mut table = HuffTable::new();
        for bits in 0..16 {
            let mut counts = [0u8; 16];
            counts[bits] = 255;
            table.build(&counts, &[7; 255]);
            assert!(table.num_codes <= 1 << (bits + 1).min(8));
        }
    }

    #[test]
    fn scan_parameters_out_of_range() {
        let tables = Tables { dc: vec![HuffTable::new(); 4], ac: vec![HuffTable::new(); 4] };
        let mut frame = FrameInfo::new();
        for (ss, se, ah, al) in [(1, 64, 0, 0), (1, 255, 1, 0), (9, 3, 0, 0), (0, 0, 0, 14)] {
            let mut bits = bits::BitReader::new(&[0; 64], 0);
            let scan = scan::Scan { entropy_pos: 0, components: 1, comp_indices: [0; 4], ss, se, ah, al };
            let result = scan::progressive_block(&mut bits, &mut 0, &mut frame.comp[0], &tables, &mut [0; 64], &scan);
            assert_eq!(result, ERR_INVALID_DATA);
        }
    }

    fn load_file(path: &str) -> Vec<u8> {
        std::fs::read(path).unwrap_or_else(|e| {
            panic!("failed to read {}: {}", path, e);
        })
    }

    fn save_ppm(path: &str, pixels: &[u32], w: u32, h: u32) {
        use std::io::Write;
        let mut out = std::fs::File::create(path).expect("create ppm");
        write!(out, "P6\n{} {}\n255\n", w, h).expect("ppm header");
        for &p in pixels {
            let r = ((p >> 16) & 0xFF) as u8;
            let g = ((p >> 8) & 0xFF) as u8;
            let b = (p & 0xFF) as u8;
            out.write_all(&[r, g, b]).expect("ppm pixel");
        }
    }

    /// Path to the codec-corpus root. Tests that need corpus files are
    /// skipped (with a warning) if it doesn't exist on disk, so the test
    /// suite still passes on systems where the corpus hasn't been cloned.
    const CORPUS: &str = "../../third_party/codec-corpus";

    fn try_corpus(rel: &str) -> Option<Vec<u8>> {
        let p = format!("{}/{}", CORPUS, rel);
        std::fs::read(&p).ok()
    }

    fn decode_or_panic(data: &[u8]) -> (u32, u32, Vec<u32>) {
        let info = probe(data).expect("probe");
        let mut px = vec![0u32; info.width as usize * info.height as usize];
        let mut sc = vec![0u8; info.scratch_needed as usize];
        let rc = decode(data, &mut px, &mut sc);
        assert_eq!(rc, ERR_OK, "decode failed rc={}", rc);
        (info.width, info.height, px)
    }

    #[test]
    fn corpus_baseline_3comp() {
        let Some(d) = try_corpus("image-rs/test-images/jpg/portrait_2.jpg") else {
            eprintln!("corpus not present - skipping");
            return;
        };
        let (w, h, px) = decode_or_panic(&d);
        assert!(w > 0 && h > 0);
        // First pixel should be opaque ARGB.
        assert_eq!(px[0] >> 24, 0xFF);
    }

    #[test]
    fn corpus_progressive_3comp() {
        let Some(d) = try_corpus("image-rs/test-images/jpg/progressive/cat.jpg") else {
            eprintln!("corpus not present - skipping");
            return;
        };
        let (w, h, _) = decode_or_panic(&d);
        assert!(w > 0 && h > 0);
    }

    #[test]
    fn corpus_grayscale() {
        // Try a grayscale baseline file. Several exist in image-rs/test-images.
        let candidates = [
            "image-rs/test-images/jpg/dnt_disable.jpg",
            "image-rs/test-images/jpg/grayscale.jpg",
        ];
        for c in candidates {
            if let Some(d) = try_corpus(c) {
                if probe(&d).is_some() {
                    let (w, h, px) = decode_or_panic(&d);
                    assert!(w > 0 && h > 0);
                    // Grayscale -> R=G=B
                    let p = px[0];
                    assert_eq!((p >> 16) & 0xFF, (p >> 8) & 0xFF);
                    assert_eq!((p >> 8) & 0xFF, p & 0xFF);
                    return;
                }
            }
        }
        eprintln!("corpus grayscale candidates not present - skipping");
    }

    #[test]
    fn corpus_cmyk_app14() {
        let Some(d) = try_corpus("jpeg-conformance/valid/ycck.jpg") else {
            eprintln!("corpus not present - skipping");
            return;
        };
        // Should now decode (4-component + Adobe APP14 transform=2, YCCK).
        let (w, h, _) = decode_or_panic(&d);
        assert!(w > 0 && h > 0);
    }

    #[test]
    fn corpus_12bit() {
        let Some(d) = try_corpus("mozjpeg/testorig12.jpg") else {
            eprintln!("corpus not present - skipping");
            return;
        };
        let (w, h, _) = decode_or_panic(&d);
        assert!(w > 0 && h > 0);
    }

    #[test]
    fn corpus_mjpeg_no_dht() {
        let Some(d) = try_corpus("jpeg-conformance/valid/mjpeg.jpg") else {
            eprintln!("corpus not present - skipping");
            return;
        };
        let (w, h, _) = decode_or_panic(&d);
        assert!(w > 0 && h > 0);
    }

    #[test]
    fn decode_p150_progressive() {
        let data = load_file("/tmp/p150-prog.jpg");
        let info = probe(&data).expect("probe");
        let mut pixels = vec![0u32; (info.width as usize) * (info.height as usize)];
        let mut scratch = vec![0u8; info.scratch_needed as usize];
        let rc = decode(&data, &mut pixels, &mut scratch);
        eprintln!("p150-prog: rc={}", rc);
        assert_eq!(rc, ERR_OK);
        save_ppm("/tmp/p150-prog-decoded.ppm", &pixels, info.width, info.height);
    }

    #[test]
    fn decode_libjpeg_progressive() {
        let data = load_file("/tmp/plasma-default.jpg");
        let info = probe(&data).expect("probe");
        let mut pixels = vec![0u32; (info.width as usize) * (info.height as usize)];
        let mut scratch = vec![0u8; info.scratch_needed as usize];
        let rc = decode(&data, &mut pixels, &mut scratch);
        eprintln!("libjpeg-prog: rc={}", rc);
        assert_eq!(rc, ERR_OK);
        save_ppm("/tmp/plasma-default-decoded.ppm", &pixels, info.width, info.height);
    }

    #[test]
    fn decode_red_progressive() {
        let data = load_file("/tmp/red-prog.jpg");
        let info = probe(&data).expect("probe");
        let mut pixels = vec![0u32; (info.width as usize) * (info.height as usize)];
        let mut scratch = vec![0u8; info.scratch_needed as usize];
        let rc = decode(&data, &mut pixels, &mut scratch);
        eprintln!("red-prog: rc={} pixel[0]={:08X} pixel[mid]={:08X}",
            rc, pixels[0], pixels[pixels.len()/2]);
        assert_eq!(rc, ERR_OK);
        save_ppm("/tmp/red-prog-decoded.ppm", &pixels, info.width, info.height);
    }

    #[test]
    fn decode_plasma_progressive() {
        let data = load_file("/tmp/plasma-prog.jpg");
        let info = probe(&data).expect("probe");
        let mut pixels = vec![0u32; (info.width as usize) * (info.height as usize)];
        let mut scratch = vec![0u8; info.scratch_needed as usize];
        let rc = decode(&data, &mut pixels, &mut scratch);
        eprintln!("plasma-prog: rc={}", rc);
        assert_eq!(rc, ERR_OK);
        save_ppm("/tmp/plasma-prog-decoded.ppm", &pixels, info.width, info.height);
    }

}
