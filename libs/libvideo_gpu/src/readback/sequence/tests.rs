// SPDX-License-Identifier: MIT
use super::FrameComparison;
use crate::{readback::Layout, sequence::Sequence, Profile};
use alloc::vec::Vec;

// A three-cycle distinguishes the presentation map from its inverse.
const ORDER: [u8; 4] = [0, 2, 3, 1];
const SAMPLES: usize = 12 * 10 * 3 / 2;

fn fixture(ten: bool) -> (Layout, [Vec<u8>; 4], Vec<u8>) {
    let layout = Layout::new(&Sequence {
        profile: if ten {
            Profile::HevcMain10
        } else {
            Profile::HevcMain
        },
        min_block_size: 8,
        id: 0,
        vps_id: Some(0),
        coded_width: 16,
        coded_height: 16,
        left: 2,
        top: 2,
        width: 12,
        height: 10,
        bit_depth: if ten { 10 } else { 8 },
    })
    .unwrap();
    // Solid colors in decode order. Use distinct Y, U and V values.
    let colors = [11u16, 43, 79, 127].map(|y| {
        let y = if ten { y + 512 } else { y };
        [y, y + 1, y + 2]
    });
    let packed = colors.map(|[y, u, v]| {
        let mut frame = Vec::new();
        for sample in [y; 256]
            .into_iter()
            .chain([u, v].into_iter().cycle().take(128))
        {
            if ten {
                frame.extend_from_slice(&(sample << 6).to_le_bytes());
            } else {
                frame.push(sample as u8);
            }
        }
        frame
    });
    let mut planar = Vec::new();
    for index in ORDER {
        let [y, u, v] = colors[index as usize];
        for sample in [y; 120].into_iter().chain([u; 30]).chain([v; 30]) {
            if ten {
                planar.extend_from_slice(&sample.to_le_bytes());
            } else {
                planar.push(sample as u8);
            }
        }
    }
    (layout, packed, planar)
}

#[test]
fn reordered_cropped_references_match_in_decode_order() {
    for ten in [false, true] {
        let (layout, frames, planar) = fixture(ten);
        let mut comparison = FrameComparison::new(&layout, &ORDER, &planar).unwrap();
        for frame in frames {
            assert_eq!(comparison.compare(&frame), Ok(SAMPLES));
        }
        assert_eq!(comparison.finish(), Ok(4));
    }
}

#[test]
fn rejects_duplicate_and_out_of_bounds_decode_indices() {
    let (layout, _, planar) = fixture(false);
    for order in [[0, 2, 3, 2], [0, 0, 2, 3], [0, 2, 4, 1], [255, 2, 3, 1]] {
        assert!(FrameComparison::new(&layout, &order, &planar).is_err());
    }
}

#[test]
fn rejects_truncated_or_oversized_reference_and_short_readback() {
    let (layout, frames, mut planar) = fixture(true);
    let len = planar.len();
    assert!(FrameComparison::new(&layout, &ORDER, &planar[..len - 1]).is_err());
    planar.push(0);
    assert!(FrameComparison::new(&layout, &ORDER, &planar).is_err());
    let mut comparison = FrameComparison::new(&layout, &ORDER, &planar[..len]).unwrap();
    assert!(comparison.compare(&frames[0][..layout.len() - 1]).is_err());
    assert!(comparison.compare(&frames[0]).is_err());
    assert!(comparison.finish().is_err());
}

#[test]
fn swapped_frames_stop_comparison_even_if_retried_correctly() {
    let (layout, frames, planar) = fixture(false);
    let mut comparison = FrameComparison::new(&layout, &ORDER, &planar).unwrap();
    assert_eq!(comparison.compare(&frames[0]), Ok(SAMPLES));
    assert!(comparison.compare(&frames[2]).is_err());
    assert!(comparison.compare(&frames[1]).is_err());
    assert!(comparison.compare(&frames[2]).is_err());
    assert!(comparison.finish().is_err());
}

#[test]
fn final_visible_chroma_mismatch_invalidates_the_sequence() {
    let (layout, frames, planar) = fixture(false);
    let mut comparison = FrameComparison::new(&layout, &ORDER, &planar).unwrap();
    for frame in &frames[..3] {
        assert_eq!(comparison.compare(frame), Ok(SAMPLES));
    }
    let mut damaged = frames[3].clone();
    damaged[256 + 5 * 16 + 13] ^= 1;
    assert!(comparison.compare(&damaged).is_err());
    assert!(comparison.compare(&frames[3]).is_err());
    assert!(comparison.finish().is_err());
}

#[test]
fn incomplete_and_extra_frames_cannot_finish_successfully() {
    let (layout, frames, planar) = fixture(false);
    let mut short = FrameComparison::new(&layout, &ORDER, &planar).unwrap();
    let mut extra = FrameComparison::new(&layout, &ORDER, &planar).unwrap();
    for frame in &frames[..3] {
        short.compare(frame).unwrap();
        extra.compare(frame).unwrap();
    }
    assert!(short.finish().is_err());
    extra.compare(&frames[3]).unwrap();
    assert!(extra.compare(&frames[0]).is_err());
    assert!(extra.finish().is_err());
}
