// SPDX-License-Identifier: MIT
//! The part of a picture that differs from the one before it. A program hands
//! over its whole window for every small change, so the copy and all steps
//! after it only take what is new.

/// A picture without any change. Zero stands for the whole picture.
pub const NOTHING: u64 = 1;

/// Left, top, width and height of a changed part.
pub fn unpack(area: u64, width: u32, height: u32) -> Option<[u32; 4]> {
    if area == 0 {
        return Some([0, 0, width, height]);
    }
    let [x, y, w, h] = [0, 16, 32, 48].map(|shift| (area >> shift) as u32 & 0xffff);
    (w == 0 && h == 0 || x + w <= width && y + h <= height).then_some([x, y, w, h])
}

const BLOCK: usize = 16;

unsafe fn block_differs(a: *const u32, b: *const u32) -> bool {
    let (a, b) = (a as *const u64, b as *const u64);
    let mut differs = 0;
    for i in 0..BLOCK / 2 {
        differs |= a.add(i).read_unaligned() ^ b.add(i).read_unaligned();
    }
    differs != 0
}

/// Index of the first of `n` pixels that differs, or `n`.
unsafe fn first(a: *const u32, b: *const u32, n: usize) -> usize {
    let mut i = 0;
    while i + BLOCK <= n && !block_differs(a.add(i), b.add(i)) {
        i += BLOCK;
    }
    while i < n && a.add(i).read_unaligned() == b.add(i).read_unaligned() {
        i += 1;
    }
    i
}

/// One past the last pixel from `from` to `n` that differs, or `from`.
unsafe fn end(a: *const u32, b: *const u32, from: usize, n: usize) -> usize {
    let mut i = n;
    while i >= from + BLOCK && !block_differs(a.add(i - BLOCK), b.add(i - BLOCK)) {
        i -= BLOCK;
    }
    while i > from && a.add(i - 1).read_unaligned() == b.add(i - 1).read_unaligned() {
        i -= 1;
    }
    i
}

/// Bring `dest` up to date with a picture of the same size. Returns the changed
/// part for `unpack`. With `known` false `dest` holds something else, and all of
/// it is copied.
///
/// The program may draw while this runs. What it changes behind the comparison
/// differs from `dest` at the next call.
///
/// # Safety
/// `dest` has room for all pixels, and each `row` below `height` has `width`
/// readable pixels outside of `dest`.
pub unsafe fn copy_changed(
    dest: *mut u32,
    width: usize,
    height: usize,
    known: bool,
    row: impl Fn(usize) -> *const u32,
) -> u64 {
    let old = |y: usize| dest.add(y * width) as *const u32;
    let (mut left, mut right, mut top, mut bottom) = (0, width, 0, height);
    if known {
        while top < height && first(row(top), old(top), width) == width {
            top += 1;
        }
        if top == height {
            return NOTHING;
        }
        while bottom > top + 1 && first(row(bottom - 1), old(bottom - 1), width) == width {
            bottom -= 1;
        }
        (left, right) = (width, 0);
        for y in top..bottom {
            left = first(row(y), old(y), left);
            right = end(row(y), old(y), right, width);
            if left == 0 && right == width {
                break;
            }
        }
        // The program put the old pixels back in the meantime.
        if left >= right {
            return NOTHING;
        }
    }
    for y in top..bottom {
        core::ptr::copy_nonoverlapping(
            row(y).add(left) as *const u8,
            dest.add(y * width + left) as *mut u8,
            (right - left) * 4,
        );
    }
    if !known {
        return 0;
    }
    left as u64 | (top as u64) << 16 | ((right - left) as u64) << 32 | ((bottom - top) as u64) << 48
}

#[test]
fn only_the_difference_is_copied() {
    extern crate std;
    use std::{vec, vec::Vec};
    let (w, h) = (67, 41);
    let old: Vec<u32> = (0..w * h).map(|i| i as u32 * 7).collect();
    let run = |dest: &mut Vec<u32>, new: &[u32], known| unsafe {
        copy_changed(dest.as_mut_ptr(), w, h, known, |y| new[y * w..].as_ptr())
    };
    let mut dest = old.clone();
    assert_eq!(run(&mut dest, &old, true), NOTHING);
    assert_eq!(unpack(NOTHING, 67, 41), Some([1, 0, 0, 0]));
    assert_eq!(run(&mut vec![0; w * h], &old, false), 0);
    assert_eq!(unpack(0, 67, 41), Some([0, 0, 67, 41]));
    // Every pair of corners gives exactly its box.
    for (x0, y0, x1, y1) in [(0, 0, 66, 40), (3, 5, 3, 5), (17, 2, 60, 9), (66, 40, 66, 40), (0, 40, 66, 40), (15, 0, 16, 40)] {
        for (first, second) in [((x0, y0), (x1, y1)), ((x1, y0), (x0, y1))] {
            let mut new = old.clone();
            new[first.1 * w + first.0] ^= 1;
            if first != second {
                new[second.1 * w + second.0] ^= 1 << 31;
            }
            let mut dest = old.clone();
            let area = run(&mut dest, &new, true);
            assert_eq!(unpack(area, 67, 41), Some([x0, y0, x1 - x0 + 1, y1 - y0 + 1].map(|v| v as u32)));
            assert_eq!(dest, new);
        }
    }
    // A damaged header never leads outside.
    assert_eq!(unpack(60 | 8 << 32 | 1 << 48, 67, 41), None);
}
