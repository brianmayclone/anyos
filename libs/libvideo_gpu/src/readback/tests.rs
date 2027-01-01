// SPDX-License-Identifier: MIT
//! Host-only comparisons of synthetic two-plane images against planar samples.
use super::{Error, Layout};
use crate::{
    sequence::Sequence,
    Profile::{self, AvcHigh, HevcMain, HevcMain10},
};
use alloc::vec::Vec;
use ash::vk;

fn sequence(profile: Profile) -> Sequence {
    Sequence {
        profile,
        min_block_size: if profile == AvcHigh { 16 } else { 8 },
        id: 0,
        vps_id: (profile != AvcHigh).then_some(0),
        coded_width: 32,
        coded_height: 16,
        left: 2,
        top: 4,
        width: 26,
        height: 10,
        bit_depth: if profile == HevcMain10 { 10 } else { 8 },
    }
}

// Fill the entire coded image, including margins. Select rows and columns
// independently of Layout, and deinterleave U and V in separate passes.
fn samples(ten: bool) -> (Vec<u8>, Vec<u8>) {
    let words: Vec<u16> = (0u16..768)
        .map(|i| (i * 13 + 19) % if ten { 1024 } else { 256 })
        .collect();
    let mut visible = Vec::new();
    for row in words[..512].chunks_exact(32).skip(4).take(10) {
        visible.extend_from_slice(&row[2..28]);
    }
    for component in [0, 1] {
        for row in words[512..].chunks_exact(32).skip(2).take(5) {
            visible.extend(row[2..28].chunks_exact(2).map(|uv| uv[component]));
        }
    }
    if ten {
        // P010 stores samples in the high ten bits. Set all discarded bits.
        (
            words
                .into_iter()
                .flat_map(|x| ((x << 6) | 63).to_le_bytes())
                .collect(),
            visible.into_iter().flat_map(u16::to_le_bytes).collect(),
        )
    } else {
        (
            words.into_iter().map(|x| x as u8).collect(),
            visible.into_iter().map(|x| x as u8).collect(),
        )
    }
}

#[test]
fn copies_both_coded_planes_from_the_requested_layer() {
    for profile in [AvcHigh, HevcMain, HevcMain10] {
        let layout = Layout::new(&sequence(profile)).unwrap();
        let stride = if profile == HevcMain10 { 2 } else { 1 };
        assert_eq!(layout.len(), 768 * stride);
        for layer in [0, 3] {
            let [y, uv] = layout.regions(layer);
            for (region, aspect, width, height, offset) in [
                (y, vk::ImageAspectFlags::PLANE_0, 32, 16, 0),
                (uv, vk::ImageAspectFlags::PLANE_1, 16, 8, 512 * stride),
            ] {
                assert_eq!(region.buffer_offset, offset as u64);
                assert_eq!(region.buffer_row_length, 0);
                assert_eq!(region.buffer_image_height, 0);
                let sub = region.image_subresource;
                assert!(sub.aspect_mask == aspect);
                assert_eq!(
                    (sub.mip_level, sub.base_array_layer, sub.layer_count),
                    (0, layer, 1)
                );
                assert!(region.image_offset == vk::Offset3D::default());
                assert!(
                    region.image_extent
                        == vk::Extent3D {
                            width,
                            height,
                            depth: 1
                        }
                );
            }
        }
    }
}

#[test]
fn compares_only_visible_samples_with_nonzero_crop() {
    for profile in [AvcHigh, HevcMain, HevcMain10] {
        let layout = Layout::new(&sequence(profile)).unwrap();
        let (mut packed, planar) = samples(profile == HevcMain10);
        assert_eq!(layout.compare(&packed, &planar), Ok(390));
        // Change the first and last coded samples, both outside the crop.
        packed[..2].fill(0xff);
        packed[layout.len() - 2..].fill(0);
        assert_eq!(layout.compare(&packed, &planar), Ok(390));
    }
}

#[test]
fn reports_visible_coordinates_and_unshifted_component_values() {
    for profile in [AvcHigh, HevcMain10] {
        let layout = Layout::new(&sequence(profile)).unwrap();
        let ten = profile == HevcMain10;
        let (packed, planar) = samples(ten);
        // Absolute coded sample index, visible component, x and y.
        for (index, plane, x, y) in [(443usize, 'Y', 25, 9), (730, 'U', 12, 4), (617, 'V', 3, 1)] {
            let mut changed = packed.clone();
            let expected = ((index * 13 + 19) % if ten { 1024 } else { 256 }) as u16;
            let actual = expected ^ if ten { 512 } else { 128 };
            if ten {
                changed[index * 2..index * 2 + 2].copy_from_slice(&(actual << 6).to_le_bytes());
            } else {
                changed[index] = actual as u8;
            }
            assert_eq!(
                layout.compare(&changed, &planar),
                Err(Error::Mismatch {
                    plane,
                    x,
                    y,
                    expected,
                    actual
                })
            );
        }
    }
}

#[test]
fn rejects_wrong_buffer_lengths_and_invalid_geometry() {
    for profile in [AvcHigh, HevcMain10] {
        let s = sequence(profile);
        let layout = Layout::new(&s).unwrap();
        let (packed, planar) = samples(profile == HevcMain10);
        assert!(layout
            .compare(&packed[..packed.len() - 1], &planar)
            .is_err());
        assert!(layout
            .compare(&packed, &planar[..planar.len() - 1])
            .is_err());
        let mut extra = packed.clone();
        extra.push(0);
        assert!(layout.compare(&extra, &planar).is_err());
        let mut extra = planar.clone();
        extra.push(0);
        assert!(layout.compare(&packed, &extra).is_err());
        for invalid in [
            Sequence {
                coded_width: u32::MAX - 15,
                coded_height: u32::MAX - 15,
                ..s
            },
            Sequence {
                coded_width: 31,
                ..s
            },
            Sequence {
                coded_height: 15,
                ..s
            },
            Sequence { width: 0, ..s },
            Sequence { height: 0, ..s },
            Sequence { left: 1, ..s },
            Sequence { top: 3, ..s },
            Sequence { width: 25, ..s },
            Sequence { height: 9, ..s },
            Sequence { left: 8, ..s },
            Sequence { top: 8, ..s },
            Sequence {
                left: u32::MAX - 1,
                ..s
            },
            Sequence { bit_depth: 12, ..s },
        ] {
            assert!(Layout::new(&invalid).is_err(), "{invalid:?}");
        }
    }
}

#[test]
fn nv12_keeps_visible_bytes_in_place_and_clears_all_margins() {
    let (planes, planar) = samples(false);
    for profile in [AvcHigh, HevcMain] {
        let layout = Layout::new(&sequence(profile)).unwrap();
        let mut output = [0xa5; 768];
        layout.copy_nv12(&planes, &mut output).unwrap();
        assert_eq!(layout.compare(&output, &planar), Ok(390));
        // UV rows start after 16 coded Y rows. Each UV pair covers two columns.
        for (i, &byte) in output.iter().enumerate() {
            let row = i / 32;
            let visible =
                (2..28).contains(&(i % 32)) && ((4..14).contains(&row) || (18..23).contains(&row));
            assert_eq!(byte, if visible { planes[i] } else { 0 }, "byte {i}");
        }
    }
}

#[test]
fn nv12_rejects_wrong_sizes_and_p010_before_writing() {
    let layout = Layout::new(&sequence(AvcHigh)).unwrap();
    let input = [0x33; 769];
    for (src, dst) in [(767, 768), (769, 768), (768, 767), (768, 769), (390, 390)] {
        let mut output = [0xa5; 769];
        assert!(layout.copy_nv12(&input[..src], &mut output[..dst]).is_err());
        assert_eq!(output, [0xa5; 769]);
    }
    let p010 = Layout::new(&sequence(HevcMain10)).unwrap();
    let (planes, _) = samples(true);
    for size in [768, 1536] {
        let mut output = [0xa5; 1536];
        assert!(p010.copy_nv12(&planes, &mut output[..size]).is_err());
        assert_eq!(output, [0xa5; 1536]);
    }
}
