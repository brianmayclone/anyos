// SPDX-License-Identifier: MIT
use super::*;

pub(super) fn transition(i: &vk::ImageMemoryBarrier2, inter: bool) -> bool {
    let dpb = i.image.as_raw() == DPB;
    let (old, stage, access) = if !inter {
        (LayoutVk::UNDEFINED, Stage::NONE, Access::NONE)
    } else if dpb {
        (
            LayoutVk::VIDEO_DECODE_DPB_KHR,
            Stage::VIDEO_DECODE_KHR,
            Access::VIDEO_DECODE_WRITE_KHR,
        )
    } else {
        (
            LayoutVk::TRANSFER_SRC_OPTIMAL,
            Stage::COPY,
            Access::TRANSFER_READ,
        )
    };
    let mut dst = Access::VIDEO_DECODE_WRITE_KHR;
    if dpb {
        dst |= Access::VIDEO_DECODE_READ_KHR;
    }
    i.old_layout == old
        && i.src_stage_mask == stage
        && i.src_access_mask == access
        && i.dst_stage_mask == Stage::VIDEO_DECODE_KHR
        && i.dst_access_mask == dst
        && i.subresource_range.aspect_mask == vk::ImageAspectFlags::COLOR
        && i.subresource_range.base_array_layer == 0
        && i.subresource_range.layer_count == if dpb { 3 } else { 1 }
}

unsafe fn slot(s: &vk::VideoReferenceSlotInfoKHR, layer: u32, bound: bool) -> bool {
    if !s.p_picture_resource.as_ref().is_some_and(|p| {
        p.image_view_binding.as_raw() == DPB + 100
            && p.coded_extent == EXTENT
            && p.base_array_layer == layer
    }) {
        return false;
    }
    if !bound {
        return s.slot_index == -1 && s.p_next.is_null();
    }
    s.slot_index == layer as i32
        && !s.p_next.is_null()
        && (*s.p_next.cast::<vk::BaseInStructure>()).s_type
            == vk::StructureType::VIDEO_DECODE_H265_DPB_SLOT_INFO_KHR
        && (*s.p_next.cast::<vk::VideoDecodeH265DpbSlotInfoKHR>())
            .p_std_reference_info
            .as_ref()
            .is_some_and(|r| {
                r.PicOrderCntVal == layer as i32 && r.flags.unused_for_reference() == 0
            })
}

pub(super) unsafe fn begin_valid(b: &vk::VideoBeginCodingInfoKHR, inter: bool) -> bool {
    b.video_session.as_raw() == 2
        && b.video_session_parameters.as_raw() == 3
        && b.reference_slot_count == 1 + u32::from(inter)
        && !b.p_reference_slots.is_null()
        && slot(&*b.p_reference_slots, u32::from(inter), false)
        && (!inter || slot(&*b.p_reference_slots.add(1), 0, true))
}

pub(super) unsafe fn decode_valid(d: &vk::VideoDecodeInfoKHR, inter: bool) -> bool {
    if d.p_next.is_null()
        || (*d.p_next.cast::<vk::BaseInStructure>()).s_type
            != vk::StructureType::VIDEO_DECODE_H265_PICTURE_INFO_KHR
    {
        return false;
    }
    let h = &*d.p_next.cast::<vk::VideoDecodeH265PictureInfoKHR>();
    let mut before = [0xff; 8];
    if inter {
        before[0] = 0;
    }
    d.p_setup_reference_slot
        .as_ref()
        .is_some_and(|s| slot(s, u32::from(inter), true))
        && d.reference_slot_count == u32::from(inter)
        && (!inter
            || d.p_reference_slots
                .as_ref()
                .is_some_and(|s| slot(s, 0, true)))
        && h.slice_segment_count == 1
        && h.p_slice_segment_offsets.as_ref() == Some(&0)
        && h.p_std_picture_info.as_ref().is_some_and(|p| {
            p.flags.IdrPicFlag() == u32::from(!inter)
                && p.flags.IsReference() == 1
                && p.PicOrderCntVal == i32::from(inter)
                && p.RefPicSetStCurrBefore == before
                && p.RefPicSetStCurrAfter == [0xff; 8]
                && p.RefPicSetLtCurr == [0xff; 8]
        })
}

mod queue;

fn fixture() -> (crate::HevcResources, Layout) {
    PROFILE.with(|v| v.set(Profile::HevcMain));
    DEST.with(|v| v.set(OUTPUT));
    let layout = Layout::new(&Sequence {
        profile: Profile::HevcMain,
        min_block_size: 8,
        id: 5,
        vps_id: Some(0),
        coded_width: 128,
        coded_height: 96,
        width: 126,
        height: 94,
        left: 0,
        top: 0,
        bit_depth: 8,
    })
    .unwrap();
    let r = crate::HevcResources {
        query: vk::QueryPool::from_raw(QUERY),
        session: vk::VideoSessionKHR::from_raw(2),
        parameters: vk::VideoSessionParametersKHR::from_raw(3),
        dpb: vk::Image::from_raw(DPB),
        dpb_view: vk::ImageView::from_raw(DPB + 100),
        output: vk::Image::from_raw(OUTPUT),
        output_view: vk::ImageView::from_raw(OUTPUT + 100),
        input: vk::Buffer::from_raw(INPUT),
        staging: vk::Buffer::from_raw(STAGING),
        layers: 3,
    };
    (r, layout)
}

fn recording(second: bool) -> Vec<&'static str> {
    let mut expected = std::vec![
        "prepare",
        "reset query",
        "begin coding",
        "begin query",
        "decode",
        "end query",
        "end coding",
        "transfer",
        "copy",
        "host"
    ];
    if !second {
        expected.insert(3, "reset coding");
    }
    expected
}

#[test]
fn hevc_recording_preserves_the_idr_across_coding_scopes() {
    record_pair(false);
}

#[test]
fn coincident_output_restores_each_reconstructed_layer_before_host_read() {
    record_pair(true);
}

fn record_pair(coincident: bool) {
    let instance = unsafe { ash::Instance::load_with(load, vk::Instance::from_raw(4)) };
    let device = unsafe { ash::Device::load_with(load, vk::Device::from_raw(5)) };
    let (mut r, layout) = fixture();
    let [idr, inter] = crate::sequence::test_plans();
    let mut recorder = crate::HevcRecorder::new();
    let mut emit = |resources: &crate::HevcResources, plan: &crate::sequence::HevcReferences| unsafe {
        recorder.record(
            &device,
            &instance,
            Cmd::from_raw(1),
            resources,
            plan,
            &layout,
        )
    };
    assert!(emit(&r, &inter).is_err());
    // Image and view handles must agree on whether output shares the DPB.
    let shared_image = crate::HevcResources { output: r.dpb, ..r };
    let shared_view = crate::HevcResources {
        output_view: r.dpb_view,
        ..r
    };
    assert!(emit(&shared_image, &idr).is_err());
    assert!(emit(&shared_view, &idr).is_err());
    assert!(LOG.with(|log| log.borrow().is_empty()));
    if coincident {
        r.output = r.dpb;
        r.output_view = r.dpb_view;
        DEST.with(|v| v.set(DPB));
    }
    for (second, plan) in [(false, &idr), (true, &inter)] {
        INTER.with(|v| v.set(Some(second)));
        emit(&r, plan).unwrap();
        INTER.with(|v| v.set(None));
        let calls = LOG.with(|log| mem::take(&mut *log.borrow_mut()));
        let mut expected = recording(second);
        if coincident {
            expected.insert(expected.len() - 1, "restore");
        }
        assert_eq!(calls, expected);
    }
}
