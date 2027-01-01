// SPDX-License-Identifier: MIT
//! Inspect the temporary decode command without submitting it to a device.
use super::super::{Bits, Dpb, HevcReferences};
use alloc::vec;
use ash::vk::{self, Handle};

const EXTENT: vk::Extent2D = vk::Extent2D {
    width: 128,
    height: 96,
};

fn plan(dpb: Dpb, poc: i32, kind: u8, data: &str) -> (Dpb, HevcReferences) {
    let mut bytes = vec![0; data.len().div_ceil(8)];
    for (i, bit) in data.bytes().enumerate() {
        bytes[i / 8] |= (bit - b'0') << (7 - i % 8);
    }
    let (next, mut refs) = dpb
        .plan(&mut Bits { bytes, at: 0 }, poc, kind, 2, false)
        .unwrap();
    refs.command = Some(super::Command {
        kind,
        profile: crate::Profile::HevcMain,
        ids: [1, 2, 3],
        extent: EXTENT,
        range: 96,
    });
    (next, refs)
}

fn check_slot(slot: &vk::VideoReferenceSlotInfoKHR, layer: i32, poc: i32, unused: bool) {
    assert_eq!(slot.slot_index, layer);
    assert!(slot.s_type == vk::StructureType::VIDEO_REFERENCE_SLOT_INFO_KHR);
    // SAFETY: the command owns this chain for the duration of the callback.
    unsafe {
        let resource = slot.p_picture_resource.as_ref().unwrap();
        assert_eq!(resource.image_view_binding.as_raw(), 12);
        assert!(resource.coded_extent == EXTENT);
        assert_eq!(resource.base_array_layer, layer as u32);
        let header = slot.p_next.cast::<vk::BaseInStructure>().as_ref().unwrap();
        assert!(header.s_type == vk::StructureType::VIDEO_DECODE_H265_DPB_SLOT_INFO_KHR);
        let dpb = &*slot.p_next.cast::<vk::VideoDecodeH265DpbSlotInfoKHR>();
        let r = dpb.p_std_reference_info.as_ref().unwrap();
        assert_eq!(r.PicOrderCntVal, poc);
        assert_eq!(r.flags.unused_for_reference(), u32::from(unused));
        assert_eq!(r.flags.used_for_long_term_reference(), 0);
    }
}

fn inspect(
    refs: &HevcReferences,
    layer: i32,
    active: &[(i32, i32)],
) -> vk::native::StdVideoDecodeH265PictureInfo {
    refs.with_decode_info(
        vk::Buffer::from_raw(10),
        vk::ImageView::from_raw(11),
        vk::ImageView::from_raw(12),
        3,
        |d| {
            assert!(d.s_type == vk::StructureType::VIDEO_DECODE_INFO_KHR);
            assert_eq!(
                (
                    d.src_buffer.as_raw(),
                    d.src_buffer_offset,
                    d.src_buffer_range
                ),
                (10, 0, 96)
            );
            assert_eq!(d.dst_picture_resource.image_view_binding.as_raw(), 11);
            assert_eq!(d.dst_picture_resource.base_array_layer, 0);
            assert!(d.dst_picture_resource.coded_extent == EXTENT);
            assert_eq!(d.reference_slot_count as usize, active.len());
            // SAFETY: inspect all borrowed records now. Only the pointer-free
            // StdVideo picture is copied out of this callback.
            unsafe {
                check_slot(
                    d.p_setup_reference_slot.as_ref().unwrap(),
                    layer,
                    refs.poc,
                    refs.setup.is_none(),
                );
                for (i, &(slot, poc)) in active.iter().enumerate() {
                    assert!(!d.p_reference_slots.is_null());
                    check_slot(&*d.p_reference_slots.add(i), slot, poc, false);
                }
                let header = d.p_next.cast::<vk::BaseInStructure>().as_ref().unwrap();
                assert!(header.s_type == vk::StructureType::VIDEO_DECODE_H265_PICTURE_INFO_KHR);
                let codec = &*d.p_next.cast::<vk::VideoDecodeH265PictureInfoKHR>();
                assert_eq!(codec.slice_segment_count, 1);
                assert_eq!(codec.p_slice_segment_offsets.as_ref(), Some(&0));
                let p = codec.p_std_picture_info.as_ref().unwrap();
                assert_eq!(
                    [
                        p.sps_video_parameter_set_id,
                        p.pps_seq_parameter_set_id,
                        p.pps_pic_parameter_set_id
                    ],
                    [1, 2, 3]
                );
                assert_eq!(p.PicOrderCntVal, refs.poc);
                assert_eq!(p.NumBitsForSTRefPicSetInSlice, refs.set_bits);
                assert_eq!(p.flags.short_term_ref_pic_set_sps_flag(), 0);
                assert_eq!(p.RefPicSetStCurrBefore, refs.before);
                assert_eq!(p.RefPicSetStCurrAfter, refs.after);
                assert_eq!(p.RefPicSetLtCurr, [0xff; 8]);
                *p
            }
        },
    )
    .unwrap()
}

#[test]
fn idr_has_one_reconstruction_and_no_active_references() {
    for kind in [19, 20] {
        let (_, refs) = plan(Dpb::default(), 0, kind, "");
        let p = inspect(&refs, 0, &[]);
        assert_eq!(p.flags.IrapPicFlag(), 1);
        assert_eq!(p.flags.IdrPicFlag(), 1);
        assert_eq!(p.flags.IsReference(), 1);
        assert_eq!(p.NumBitsForSTRefPicSetInSlice, 0);
        assert_eq!(p.RefPicSetStCurrBefore, [0xff; 8]);
        assert_eq!(p.RefPicSetStCurrAfter, [0xff; 8]);
    }
}

#[test]
fn cra_retains_idr_for_non_reference_leading_picture() {
    let (dpb, _) = plan(Dpb::default(), 0, 20, "");
    let (dpb, cra) = plan(dpb, 2, 21, "001010100");
    let p = inspect(&cra, 1, &[]);
    assert_eq!(p.flags.IrapPicFlag(), 1);
    assert_eq!(p.flags.IdrPicFlag(), 0);
    assert_eq!(p.flags.IsReference(), 1);
    assert_eq!(p.NumBitsForSTRefPicSetInSlice, 8);
    let (_, rasl) = plan(dpb, 1, 8, "00100101111");
    let p = inspect(&rasl, 2, &[(0, 0), (1, 2)]);
    assert_eq!(p.flags.IrapPicFlag(), 0);
    assert_eq!(p.flags.IdrPicFlag(), 0);
    assert_eq!(p.flags.IsReference(), 0);
    assert_eq!(p.NumBitsForSTRefPicSetInSlice, 10);
    assert_eq!(
        (p.RefPicSetStCurrBefore[0], p.RefPicSetStCurrAfter[0]),
        (0, 1)
    );
}

#[test]
fn rejects_missing_input_or_views() {
    let (_, refs) = plan(Dpb::default(), 0, 20, "");
    for (input, output, dpb) in [(0, 11, 12), (10, 0, 12), (10, 11, 0), (10, 0, 0)] {
        let result = refs.with_decode_info(
            vk::Buffer::from_raw(input),
            vk::ImageView::from_raw(output),
            vk::ImageView::from_raw(dpb),
            3,
            |_| -> () { panic!("invalid resources reached callback") },
        );
        assert!(result.is_err());
    }
}

#[test]
fn coincident_destination_follows_the_setup_slot() {
    let (dpb, idr) = plan(Dpb::default(), 0, 20, "");
    let (_, inter) = plan(dpb, 1, 1, "0010111");
    let view = vk::ImageView::from_raw(12);
    for (layer, refs) in [(0, idr), (1, inter)] {
        refs.with_decode_info(vk::Buffer::from_raw(10), view, view, 3, |d| {
            assert!(d.dst_picture_resource.image_view_binding == view);
            assert_eq!(d.dst_picture_resource.base_array_layer, layer);
            assert!(d.dst_picture_resource.coded_extent == EXTENT);
            // The setup record and its nested pointers are live in this callback.
            unsafe {
                check_slot(
                    d.p_setup_reference_slot.as_ref().unwrap(),
                    layer as i32,
                    refs.poc,
                    false,
                );
            }
        })
        .unwrap();
    }
}

fn check_scope(refs: &HevcReferences, layer: i32, active: &[(i32, i32)]) {
    let count = refs
        .with_coding_scope(
            vk::VideoSessionKHR::from_raw(71),
            vk::VideoSessionParametersKHR::from_raw(82),
            vk::Buffer::from_raw(10),
            vk::ImageView::from_raw(11),
            vk::ImageView::from_raw(12),
            3,
            |begin, decode| {
                assert!(begin.s_type == vk::StructureType::VIDEO_BEGIN_CODING_INFO_KHR);
                assert_eq!(begin.video_session.as_raw(), 71);
                assert_eq!(begin.video_session_parameters.as_raw(), 82);
                assert_eq!(begin.reference_slot_count as usize, 1 + active.len());
                assert_eq!(decode.reference_slot_count as usize, active.len());
                assert!(!begin.p_reference_slots.is_null());
                // SAFETY: compare the two sets of bindings while both chains live.
                unsafe {
                    let setup = decode.p_setup_reference_slot.as_ref().unwrap();
                    check_slot(setup, layer, refs.poc, refs.setup.is_none());
                    let first = &*begin.p_reference_slots;
                    assert_eq!(first.slot_index, -1);
                    assert!(first.p_next.is_null());
                    assert!(first.p_picture_resource == setup.p_picture_resource);
                    for (i, &(slot, poc)) in active.iter().enumerate() {
                        assert!(!decode.p_reference_slots.is_null());
                        let bound = &*begin.p_reference_slots.add(i + 1);
                        let used = &*decode.p_reference_slots.add(i);
                        check_slot(used, slot, poc, false);
                        assert_eq!(bound.slot_index, used.slot_index);
                        assert!(bound.p_picture_resource == used.p_picture_resource);
                    }
                }
                begin.reference_slot_count
            },
        )
        .unwrap();
    assert_eq!(count as usize, 1 + active.len());
}

#[test]
fn coding_scope_binds_reconstruction_then_active_pictures_in_decode_order() {
    let (dpb, idr) = plan(Dpb::default(), 0, 20, "");
    check_scope(&idr, 0, &[]);
    let (dpb, _) = plan(dpb, 2, 21, "001010100");
    let (_, rasl) = plan(dpb, 1, 8, "00100101111");
    check_scope(&rasl, 2, &[(0, 0), (1, 2)]);
    let (_, next) = plan(dpb, 3, 1, "0010111");
    check_scope(&next, 0, &[(1, 2)]);
}

#[test]
fn coding_scope_rejects_missing_session_or_parameters() {
    let (_, idr) = plan(Dpb::default(), 0, 20, "");
    for (session, parameters) in [(0, 82), (71, 0)] {
        let result = idr.with_coding_scope(
            vk::VideoSessionKHR::from_raw(session),
            vk::VideoSessionParametersKHR::from_raw(parameters),
            vk::Buffer::from_raw(10),
            vk::ImageView::from_raw(11),
            vk::ImageView::from_raw(12),
            3,
            |_, _| -> () { panic!("invalid session reached callback") },
        );
        assert!(result.is_err());
    }
}
