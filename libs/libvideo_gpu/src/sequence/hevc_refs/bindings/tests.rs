// SPDX-License-Identifier: MIT
//! Inspect the temporary Vulkan pointer chains only during with_slots().
use super::super::{Bits, Dpb, HevcReferences};
use alloc::vec;
use ash::vk::{self, Handle};

const EXTENT: vk::Extent2D = vk::Extent2D {
    width: 128,
    height: 96,
};

fn view() -> vk::ImageView {
    vk::ImageView::from_raw(71)
}

fn bits(data: &str) -> Bits {
    let mut bytes = vec![0; data.len().div_ceil(8)];
    for (i, bit) in data.bytes().enumerate() {
        bytes[i / 8] |= (bit - b'0') << (7 - i % 8);
    }
    Bits { bytes, at: 0 }
}

fn check(slot: &vk::VideoReferenceSlotInfoKHR, layer: u8, poc: i32, unused: bool) {
    assert!(slot.s_type == vk::StructureType::VIDEO_REFERENCE_SLOT_INFO_KHR);
    assert_eq!(slot.slot_index, i32::from(layer));
    // SAFETY: with_slots keeps the resource and chained codec records alive
    // through this callback. Check the discriminator before reading the cast.
    unsafe {
        let resource = slot.p_picture_resource.as_ref().unwrap();
        assert!(resource.s_type == vk::StructureType::VIDEO_PICTURE_RESOURCE_INFO_KHR);
        assert!(resource.image_view_binding == view());
        assert_eq!(resource.base_array_layer, u32::from(layer));
        assert!(resource.coded_extent == EXTENT);
        assert!(resource.coded_offset == vk::Offset2D::default());
        let header = slot.p_next.cast::<vk::BaseInStructure>().as_ref().unwrap();
        assert!(header.s_type == vk::StructureType::VIDEO_DECODE_H265_DPB_SLOT_INFO_KHR);
        let codec = &*slot.p_next.cast::<vk::VideoDecodeH265DpbSlotInfoKHR>();
        assert!(codec.p_next.is_null());
        let reference = codec.p_std_reference_info.as_ref().unwrap();
        assert_eq!(reference.PicOrderCntVal, poc);
        assert_eq!(reference.flags.used_for_long_term_reference(), 0);
        assert_eq!(reference.flags.unused_for_reference(), u32::from(unused));
    }
}

fn leading_pair() -> (Dpb, HevcReferences) {
    let (dpb, _) = Dpb::default().plan(&mut bits(""), 0, 20, 2, false).unwrap();
    // CRA 2 retains POC 0 without using it to decode the CRA itself.
    dpb.plan(&mut bits("001010100"), 2, 21, 2, false).unwrap()
}

#[test]
fn setup_avoids_retained_layers_and_reuses_released_ones() {
    let (dpb, cra) = leading_pair();
    assert_eq!(cra.setup, Some(1));
    let poc = cra
        .with_slots(view(), EXTENT, 3, |setup, active| {
            assert!(active.is_empty());
            check(setup, 1, 2, false);
            cra.poc
        })
        .unwrap();
    assert_eq!(poc, 2);
    // POC 3 retains only the CRA. Slot 0 can now be overwritten.
    let (_, next) = dpb.plan(&mut bits("0010111"), 3, 1, 2, false).unwrap();
    assert_eq!(next.setup, Some(0));
    assert_eq!(next.before[0], 1);
    next.with_slots(view(), EXTENT, 3, |setup, active| {
        check(setup, 0, 3, false);
        assert_eq!(active.len(), 1);
        check(&active[0], 1, 2, false);
    })
    .unwrap();
}

#[test]
fn leading_picture_uses_both_directions_without_overwriting_either() {
    let (dpb, _) = leading_pair();
    for kind in [8, 9] {
        let (_, picture) = dpb
            .plan(&mut bits("00100101111"), 1, kind, 2, false)
            .unwrap();
        assert_eq!(picture.setup, (kind == 9).then_some(2));
        assert_eq!((picture.before[0], picture.after[0]), (0, 1));
        picture
            .with_slots(view(), EXTENT, 3, |setup, active| {
                check(setup, 2, 1, kind == 8);
                assert_eq!(active.len(), 2);
                check(&active[0], picture.before[0], 0, false);
                check(&active[1], picture.after[0], 2, false);
                assert!(active
                    .iter()
                    .all(|slot| slot.slot_index != setup.slot_index));
            })
            .unwrap();
    }
}

fn rejected(plan: &HevcReferences, image: vk::ImageView, layers: u32) {
    let result = plan.with_slots(image, EXTENT, layers, |_, _| -> () {
        panic!("invalid binding reached callback")
    });
    assert!(result.is_err());
}

#[test]
fn rejects_missing_resources_and_skipped_leading_pictures() {
    let (dpb, cra) = leading_pair();
    rejected(&cra, vk::ImageView::null(), 3);
    rejected(&cra, view(), 0);
    rejected(&cra, view(), 1);
    let (_, non_ref) = dpb.plan(&mut bits("00100101111"), 1, 8, 2, false).unwrap();
    rejected(&non_ref, view(), 2);
    for kind in [8, 9] {
        let (_, skipped) = dpb.plan(&mut bits(""), 1, kind, 2, true).unwrap();
        rejected(&skipped, view(), 3);
    }
}

#[test]
fn rejects_aliases_and_missing_active_references_before_callback() {
    let (dpb, _) = leading_pair();
    let (_, mut plan) = dpb.plan(&mut bits("00100101111"), 1, 9, 2, false).unwrap();
    assert_eq!(plan.reference_poc(0), Some(0));
    assert_eq!(plan.reference_poc(1), Some(2));
    assert_eq!(plan.reference_poc(2), None);
    assert_eq!(plan.reference_poc(0xff), None);
    for invalid in [0, 2, 0xff] {
        // Alias the other reference, overwrite the setup slot, or omit POC 2.
        plan.after[0] = invalid;
        rejected(&plan, view(), 3);
    }
    plan.after[0] = 1;
    plan.setup = Some(0);
    rejected(&plan, view(), 3);

    // Reconstruction fits layer 0 but the active picture in layer 1 does not.
    let (_, next) = dpb.plan(&mut bits("0010111"), 3, 1, 2, false).unwrap();
    rejected(&next, view(), 1);
}
