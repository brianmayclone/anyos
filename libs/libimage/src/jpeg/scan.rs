// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! The scans of a JPEG file: from the bits to the coefficients of the blocks.

use super::bits::BitReader;
use super::transform::Block;
use super::{FrameInfo, Tables, MAX_COMP, MAX_QTABLES};
use crate::jpeg_tables::ZIGZAG;
use crate::types::*;

/// A baseline file: the samples of each block are written at once.
pub(super) fn decode_baseline(
    data: &[u8], sos_pos: usize, frame: &mut FrameInfo, tables: &Tables,
    quant: &[[i32; 64]; MAX_QTABLES], restart_interval: u16,
    planes: &mut [u8], plane_offset: &[usize; MAX_COMP], plane_w: &[usize; MAX_COMP],
    mcus_x: usize, mcus_y: usize,
) -> i32 {
    let mut bits = BitReader::new(data, sos_pos);
    let precision = frame.precision;
    let mut left = restart_interval;
    for mcu_y in 0..mcus_y {
        for mcu_x in 0..mcus_x {
            if restart_interval > 0 {
                if left == 0 {
                    bits.restart();
                    frame.comp.iter_mut().for_each(|comp| comp.dc_pred = 0);
                    left = restart_interval;
                }
                left -= 1;
            }
            for (c, comp) in frame.comp[..frame.num_comp as usize].iter_mut().enumerate() {
                let (Some(dc), Some(ac)) = (tables.dc.get(comp.dc_table as usize), tables.ac.get(comp.ac_table as usize)) else {
                    return ERR_INVALID_DATA;
                };
                let quant = &quant[comp.qt_id as usize];
                let (h_blocks, v_blocks) = (comp.h_samples as usize, comp.v_samples as usize);
                for (bv, bh) in (0..v_blocks).flat_map(|bv| (0..h_blocks).map(move |bh| (bv, bh))) {
                    let mut block = Block::new();
                    let Some(size) = bits.symbol(dc) else {
                        return ERR_INVALID_DATA;
                    };
                    // Only damaged files have more than 16 bits.
                    comp.dc_pred = comp.dc_pred.wrapping_add(bits.value(size.min(16)));
                    block.set(0, comp.dc_pred.wrapping_mul(quant[0]));

                    let mut k = 1;
                    while k < 64 {
                        if let Some((run, value, length)) = bits.peek_value(ac) {
                            if k + run < 64 {
                                bits.accept(length);
                                let place = ZIGZAG[k + run] as usize;
                                block.set(place, value.wrapping_mul(quant[place]));
                                k += run + 1;
                                continue;
                            }
                        }
                        let Some(symbol) = bits.symbol(ac) else {
                            return ERR_INVALID_DATA;
                        };
                        if symbol == 0 {
                            break;
                        }
                        k += (symbol >> 4) as usize;
                        if k >= 64 {
                            break;
                        }
                        let place = ZIGZAG[k] as usize;
                        block.set(place, bits.value(symbol & 15).wrapping_mul(quant[place]));
                        k += 1;
                    }
                    let (x, y) = ((mcu_x * h_blocks + bh) * 8, (mcu_y * v_blocks + bv) * 8);
                    block.write(precision, &mut planes[plane_offset[c] + y * plane_w[c] + x..], plane_w[c]);
                }
            }
        }
    }
    ERR_OK
}

/// One scan of a progressive file.
pub(super) struct Scan {
    pub(super) entropy_pos: usize,
    pub(super) components: usize,
    pub(super) comp_indices: [usize; MAX_COMP],
    /// First and last coefficient of the scan, in zigzag order.
    pub(super) ss: u8,
    pub(super) se: u8,
    /// The bit of the scan before, 0 in the first one, and the one of this.
    pub(super) ah: u8,
    pub(super) al: u8,
}

/// Returns (status, position-after-scan).
pub(super) fn decode_progressive(
    data: &[u8], scan: &Scan, frame: &mut FrameInfo, tables: &Tables,
    restart_interval: u16, coefs: &mut [[i16; 64]],
) -> (i32, usize) {
    let mut bits = BitReader::new(data, scan.entropy_pos);
    // Blocks that the last "end of band" still covers.
    let mut eobrun = 0;
    let mut left = restart_interval;

    let interleaved = scan.components > 1;
    let (width, height) = (frame.width as usize, frame.height as usize);
    let (max_h, max_v) = (frame.max_h as usize, frame.max_v as usize);
    let (mcus_x, mcus_y) = if interleaved {
        (width.div_ceil(max_h * 8), height.div_ceil(max_v * 8))
    } else {
        // Only the blocks that the component needs (T.81, A.1.5). That can be
        // fewer than the buffer has. The others keep what earlier scans wrote.
        let comp = &frame.comp[scan.comp_indices[0]];
        ((width * comp.h_samples as usize).div_ceil(max_h * 8), (height * comp.v_samples as usize).div_ceil(max_v * 8))
    };
    frame.comp.iter_mut().for_each(|comp| comp.dc_pred = 0);

    for my in 0..mcus_y {
        for mx in 0..mcus_x {
            if restart_interval > 0 {
                if left == 0 {
                    bits.restart();
                    frame.comp.iter_mut().for_each(|comp| comp.dc_pred = 0);
                    eobrun = 0;
                    left = restart_interval;
                }
                left -= 1;
            }
            for &c in &scan.comp_indices[..scan.components] {
                let comp = &mut frame.comp[c];
                let (h_blocks, v_blocks) = if interleaved { (comp.h_samples as usize, comp.v_samples as usize) } else { (1, 1) };
                for (bv, bh) in (0..v_blocks).flat_map(|bv| (0..h_blocks).map(move |bh| (bv, bh))) {
                    let (bx, by) = (mx * h_blocks + bh, my * v_blocks + bv);
                    let block = &mut coefs[comp.coef_offset as usize + by * comp.blocks_x as usize + bx];
                    let rc = progressive_block(&mut bits, &mut eobrun, comp, tables, block, scan);
                    if rc != ERR_OK {
                        return (rc, bits.pos);
                    }
                }
            }
        }
    }

    // The reader never goes past a marker, so the next one is still ahead.
    (ERR_OK, bits.pos)
}

/// Give a coefficient that is not zero its next bit.
#[inline(always)]
fn refine(bits: &mut BitReader, value: &mut i16, bit: i16) {
    if bits.read_bits(1) != 0 && *value & bit == 0 {
        *value = if *value > 0 { value.wrapping_add(bit) } else { value.wrapping_sub(bit) };
    }
}

pub(super) fn progressive_block(
    bits: &mut BitReader, eobrun: &mut u32, comp: &mut super::Component, tables: &Tables,
    block: &mut [i16; 64], &Scan { ss, se, ah, al, .. }: &Scan,
) -> i32 {
    // The limits of ITU T.81, G.1.1.1.1.
    if se > 63 || ss > se || al > 13 {
        return ERR_INVALID_DATA;
    }
    let (Some(dc), Some(ac)) = (tables.dc.get(comp.dc_table as usize), tables.ac.get(comp.ac_table as usize)) else {
        return ERR_INVALID_DATA;
    };

    if ss == 0 {
        if ah == 0 {
            let Some(size @ 0..=15) = bits.symbol(dc) else {
                return ERR_INVALID_DATA;
            };
            comp.dc_pred = comp.dc_pred.wrapping_add(bits.value(size));
            block[0] = (comp.dc_pred << al) as i16;
        } else {
            block[0] |= (bits.read_bits(1) << al) as i16;
        }
        return ERR_OK;
    }

    let (mut k, last) = (ss as usize, se as usize);
    if ah == 0 {
        if *eobrun > 0 {
            *eobrun -= 1;
            return ERR_OK;
        }
        while k <= last {
            if let Some((run, value, length)) = bits.peek_value(ac) {
                k += run;
                if k > last {
                    return ERR_INVALID_DATA;
                }
                bits.accept(length);
                block[ZIGZAG[k] as usize] = (value << al) as i16;
                k += 1;
                continue;
            }
            let Some(symbol) = bits.symbol(ac) else {
                return ERR_INVALID_DATA;
            };
            let (run, size) = (symbol >> 4, symbol & 15);
            if size == 0 {
                if run < 15 {
                    *eobrun = (1 << run) + bits.read_bits(run) as u32 - 1;
                    break;
                }
                k += 16;
            } else {
                k += run as usize;
                if k > last {
                    return ERR_INVALID_DATA;
                }
                block[ZIGZAG[k] as usize] = (bits.value(size) << al) as i16;
                k += 1;
            }
        }
        return ERR_OK;
    }

    // Another bit for the band, as in libjpeg's decode_mcu_AC_refine: the
    // coefficients that are not zero get theirs on the way over `run` zeros,
    // then a new one can follow at the next zero.
    let bit = 1i16 << al;
    if *eobrun == 0 {
        while k <= last {
            let Some(symbol) = bits.symbol(ac) else {
                return ERR_INVALID_DATA;
            };
            let mut run = symbol >> 4;
            let new = match symbol & 15 {
                0 if run != 15 => {
                    *eobrun = (1 << run) + bits.read_bits(run) as u32;
                    break;
                }
                0 => 0,
                1 => if bits.read_bits(1) != 0 { bit } else { -bit },
                _ => return ERR_INVALID_DATA,
            };
            while k <= last {
                let value = &mut block[ZIGZAG[k] as usize];
                if *value != 0 {
                    refine(bits, value, bit);
                } else if run == 0 {
                    break;
                } else {
                    run -= 1;
                }
                k += 1;
            }
            if new != 0 {
                if k > last {
                    return ERR_INVALID_DATA;
                }
                block[ZIGZAG[k] as usize] = new;
            }
            k += 1;
        }
    }
    if *eobrun > 0 {
        for &place in ZIGZAG.get(k..=last).unwrap_or(&[]) {
            let value = &mut block[place as usize];
            if *value != 0 {
                refine(bits, value, bit);
            }
        }
        *eobrun -= 1;
    }
    ERR_OK
}

/// Write the samples of all blocks of a progressive file.
pub(super) fn finish_progressive(
    frame: &FrameInfo, quant: &[[i32; 64]; MAX_QTABLES], coefs: &[[i16; 64]],
    planes: &mut [u8], plane_offset: &[usize; MAX_COMP], plane_w: &[usize; MAX_COMP],
) {
    for (c, comp) in frame.comp[..frame.num_comp as usize].iter().enumerate() {
        let quant = &quant[comp.qt_id as usize];
        // The sum of the amounts stays below 32 bits.
        let is_small = quant.iter().all(|&factor| factor < 1024);
        let (across, first) = (comp.blocks_x as usize, comp.coef_offset as usize);
        for (at, coefs) in coefs[first..][..across * comp.blocks_y as usize].iter().enumerate() {
            let mut block = Block::new();
            let mut sum = 0u32;
            for ((value, &coef), &factor) in block.values.iter_mut().zip(coefs).zip(quant) {
                *value = (coef as i32).wrapping_mul(factor);
                sum = sum.wrapping_add(value.unsigned_abs());
            }
            block.sum = if is_small { sum } else { u32::MAX };
            let place = plane_offset[c] + at / across * 8 * plane_w[c] + at % across * 8;
            block.write(frame.precision, &mut planes[place..], plane_w[c]);
        }
    }
}
