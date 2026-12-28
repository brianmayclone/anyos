// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! How large pictures are kept in memory.

const MAX_DECODE_DIM: u32 = 2048;

/// The size to decode a picture of `orig_w` x `orig_h` at. With both targets
/// it fills their box: the picture can be cut to it, and a smaller one would
/// be blurred.
pub fn decode_size(
    orig_w: u32,
    orig_h: u32,
    target_w: Option<u32>,
    target_h: Option<u32>,
) -> (u32, u32) {
    let (mut tw, mut th) = match (target_w, target_h) {
        (Some(w), Some(h)) if w > 0 && h > 0 && orig_w > 0 && orig_h > 0 => {
            let by_width = (w, (orig_h as u64 * w as u64 / orig_w as u64).max(1) as u32);
            let by_height = ((orig_w as u64 * h as u64 / orig_h as u64).max(1) as u32, h);
            if by_width.1 >= h {
                by_width
            } else {
                by_height
            }
        }
        (Some(w), None) if w > 0 && orig_w > 0 => {
            (w, (orig_h as u64 * w as u64 / orig_w as u64).max(1) as u32)
        }
        (None, Some(h)) if h > 0 && orig_h > 0 => {
            ((orig_w as u64 * h as u64 / orig_h as u64).max(1) as u32, h)
        }
        _ => {
            if orig_w > MAX_DECODE_DIM || orig_h > MAX_DECODE_DIM {
                let max_dim = orig_w.max(orig_h) as u64;
                return (
                    ((orig_w as u64 * MAX_DECODE_DIM as u64) / max_dim).max(1) as u32,
                    ((orig_h as u64 * MAX_DECODE_DIM as u64) / max_dim).max(1) as u32,
                );
            }
            return (orig_w, orig_h);
        }
    };
    let max_target = tw.max(th);
    if max_target > MAX_DECODE_DIM {
        tw = ((tw as u64 * MAX_DECODE_DIM as u64) / max_target as u64).max(1) as u32;
        th = ((th as u64 * MAX_DECODE_DIM as u64) / max_target as u64).max(1) as u32;
    }

    if orig_w <= tw.saturating_mul(2) && orig_h <= th.saturating_mul(2) {
        return (orig_w, orig_h);
    }

    (tw.max(1), th.max(1))
}
