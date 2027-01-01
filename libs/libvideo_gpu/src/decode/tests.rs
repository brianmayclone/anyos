// SPDX-License-Identifier: MIT
//! Route the real recording code through ash dispatch without a Vulkan driver.
extern crate std;
mod serial;
use super::{record, Job, Picture};
use crate::{readback::Layout, sequence::Sequence, Profile};
use ash::vk::{
    self, AccessFlags2 as Access, Handle, ImageLayout as LayoutVk, PipelineStageFlags2 as Stage,
};
use core::{
    cell::{Cell, RefCell},
    ffi::{c_char, c_void, CStr},
    mem, ptr,
};
use std::vec::Vec;

const EXTENT: vk::Extent2D = vk::Extent2D {
    width: 128,
    height: 96,
};
const DPB: u64 = 10;
const OUTPUT: u64 = 11;
const STAGING: u64 = 20;
const INPUT: u64 = 21;
const QUERY: u64 = 22;
fn luma_bytes() -> u64 {
    if PROFILE.with(Cell::get) == Profile::HevcMain10 {
        128 * 96 * 2
    } else {
        128 * 96
    }
}
type Cmd = vk::CommandBuffer;

std::thread_local! {
    static INTER: Cell<Option<bool>> = const { Cell::new(None) };
    static PROFILE: Cell<Profile> = const { Cell::new(Profile::AvcHigh) };
    static DEST: Cell<u64> = const { Cell::new(DPB) };
    static LOG: RefCell<Vec<&'static str>> = const { RefCell::new(Vec::new()) };
}

// Assert after returning to Rust so a failed check cannot unwind across FFI.
fn event(cmd: Cmd, name: &'static str, valid: bool) {
    LOG.with(|log| {
        log.borrow_mut().push(if valid && cmd.as_raw() == 1 {
            name
        } else {
            "invalid"
        })
    });
}

// Only the second serial picture reconstructs into layer 1. Distinct
// output images and the standalone IDR path always use layer 0.
fn output_layer() -> u32 {
    u32::from(DEST.with(Cell::get) == DPB && INTER.with(Cell::get) == Some(true))
}

unsafe extern "system" fn barrier(cmd: Cmd, info: *const vk::DependencyInfo) {
    let d = &*info;
    let dst = DEST.with(Cell::get);
    let output_layout = if dst == DPB {
        LayoutVk::VIDEO_DECODE_DPB_KHR
    } else {
        LayoutVk::VIDEO_DECODE_DST_KHR
    };
    match (d.image_memory_barrier_count, d.buffer_memory_barrier_count) {
        (1 | 2, 1) => {
            let input = &*d.p_buffer_memory_barriers;
            let images = core::slice::from_raw_parts(
                d.p_image_memory_barriers,
                d.image_memory_barrier_count as usize,
            );
            event(
                cmd,
                "prepare",
                input.buffer.as_raw() == INPUT
                    && input.size == 256
                    && input.src_stage_mask == Stage::HOST
                    && input.src_access_mask == Access::HOST_WRITE
                    && input.dst_stage_mask == Stage::VIDEO_DECODE_KHR
                    && input.dst_access_mask == Access::VIDEO_DECODE_READ_KHR
                    && images.len() == if dst == DPB { 1 } else { 2 }
                    && images.iter().all(|i| {
                        if let Some(inter) = INTER.with(Cell::get) {
                            return serial::transition(i, inter);
                        }
                        i.old_layout == LayoutVk::UNDEFINED
                            && i.dst_stage_mask == Stage::VIDEO_DECODE_KHR
                            && i.dst_access_mask == Access::VIDEO_DECODE_WRITE_KHR
                            && i.subresource_range.aspect_mask == vk::ImageAspectFlags::COLOR
                    })
                    && images.iter().any(|i| {
                        i.image.as_raw() == DPB && i.new_layout == LayoutVk::VIDEO_DECODE_DPB_KHR
                    })
                    && images
                        .iter()
                        .any(|i| i.image.as_raw() == dst && i.new_layout == output_layout),
            );
        }
        (1, 0) => {
            let i = &*d.p_image_memory_barriers;
            let range = i.subresource_range;
            let selected = i.image.as_raw() == dst
                && range.aspect_mask == vk::ImageAspectFlags::COLOR
                && range.base_array_layer == output_layer()
                && range.layer_count == 1;
            if i.old_layout == LayoutVk::TRANSFER_SRC_OPTIMAL {
                return event(
                    cmd,
                    "restore",
                    selected
                        && dst == DPB
                        && INTER.with(Cell::get).is_some()
                        && i.new_layout == LayoutVk::VIDEO_DECODE_DPB_KHR
                        && i.src_stage_mask == Stage::COPY
                        && i.src_access_mask == Access::TRANSFER_READ
                        && i.dst_stage_mask == Stage::VIDEO_DECODE_KHR
                        && i.dst_access_mask
                            == (Access::VIDEO_DECODE_READ_KHR | Access::VIDEO_DECODE_WRITE_KHR),
                );
            }
            event(
                cmd,
                "transfer",
                selected
                    && i.old_layout == output_layout
                    && i.new_layout == LayoutVk::TRANSFER_SRC_OPTIMAL
                    && i.src_stage_mask == Stage::VIDEO_DECODE_KHR
                    && i.src_access_mask == Access::VIDEO_DECODE_WRITE_KHR
                    && i.dst_stage_mask == Stage::COPY
                    && i.dst_access_mask == Access::TRANSFER_READ,
            );
        }
        (0, 1) => {
            let b = &*d.p_buffer_memory_barriers;
            event(
                cmd,
                "host",
                b.buffer.as_raw() == STAGING
                    && b.size == luma_bytes() * 3 / 2
                    && b.src_stage_mask == Stage::COPY
                    && b.src_access_mask == Access::TRANSFER_WRITE
                    && b.dst_stage_mask == Stage::HOST
                    && b.dst_access_mask == Access::HOST_READ,
            );
        }
        _ => event(cmd, "unexpected barrier", false),
    }
}

unsafe extern "system" fn reset(cmd: Cmd, pool: vk::QueryPool, index: u32, count: u32) {
    event(
        cmd,
        "reset query",
        pool.as_raw() == QUERY && index == 0 && count == 1,
    );
}
unsafe extern "system" fn begin_query(
    cmd: Cmd,
    pool: vk::QueryPool,
    index: u32,
    flags: vk::QueryControlFlags,
) {
    event(
        cmd,
        "begin query",
        pool.as_raw() == QUERY && index == 0 && flags.is_empty(),
    );
}
unsafe extern "system" fn end_query(cmd: Cmd, pool: vk::QueryPool, index: u32) {
    event(cmd, "end query", pool.as_raw() == QUERY && index == 0);
}

fn picture(p: &vk::VideoPictureResourceInfoKHR, id: u64) -> bool {
    p.image_view_binding.as_raw() == id + 100
        && p.coded_extent == EXTENT
        && p.base_array_layer == output_layer()
}

unsafe extern "system" fn begin(cmd: Cmd, info: *const vk::VideoBeginCodingInfoKHR) {
    let b = &*info;
    if let Some(inter) = INTER.with(Cell::get) {
        return event(cmd, "begin coding", serial::begin_valid(b, inter));
    }
    event(
        cmd,
        "begin coding",
        b.video_session.as_raw() == 2
            && b.video_session_parameters.as_raw() == 3
            && b.reference_slot_count == 1
            && b.p_reference_slots.as_ref().is_some_and(|s| {
                s.slot_index == -1
                    && s.p_picture_resource
                        .as_ref()
                        .is_some_and(|p| picture(p, DPB))
            }),
    );
}

unsafe extern "system" fn control(cmd: Cmd, info: *const vk::VideoCodingControlInfoKHR) {
    event(
        cmd,
        "reset coding",
        (*info).flags == vk::VideoCodingControlFlagsKHR::RESET,
    );
}

unsafe fn codec_info(slot: *const c_void, picture: *const c_void) -> bool {
    if slot.is_null() || picture.is_null() {
        return false;
    }
    // Inspect the common header before interpreting either codec-specific chain.
    let slot_type = (*slot.cast::<vk::BaseInStructure>()).s_type;
    let picture_type = (*picture.cast::<vk::BaseInStructure>()).s_type;
    if PROFILE.with(Cell::get) == Profile::AvcHigh {
        if slot_type != vk::StructureType::VIDEO_DECODE_H264_DPB_SLOT_INFO_KHR
            || picture_type != vk::StructureType::VIDEO_DECODE_H264_PICTURE_INFO_KHR
        {
            return false;
        }
        let reference = &*slot.cast::<vk::VideoDecodeH264DpbSlotInfoKHR>();
        let info = &*picture.cast::<vk::VideoDecodeH264PictureInfoKHR>();
        reference
            .p_std_reference_info
            .as_ref()
            .is_some_and(|r| r.FrameNum == 0 && r.PicOrderCnt == [0, 0])
            && info.slice_count == 2
            && !info.p_slice_offsets.is_null()
            && core::slice::from_raw_parts(info.p_slice_offsets, 2) == [0, 96]
            && info.p_std_picture_info.as_ref().is_some_and(|p| {
                p.flags.IdrPicFlag() == 1
                    && p.seq_parameter_set_id == 3
                    && p.pic_parameter_set_id == 11
            })
    } else {
        if slot_type != vk::StructureType::VIDEO_DECODE_H265_DPB_SLOT_INFO_KHR
            || picture_type != vk::StructureType::VIDEO_DECODE_H265_PICTURE_INFO_KHR
        {
            return false;
        }
        let reference = &*slot.cast::<vk::VideoDecodeH265DpbSlotInfoKHR>();
        let info = &*picture.cast::<vk::VideoDecodeH265PictureInfoKHR>();
        reference.p_std_reference_info.as_ref().is_some_and(|r| {
            r.PicOrderCntVal == 0
                && r.flags.used_for_long_term_reference() == 0
                && r.flags.unused_for_reference() == 0
        }) && info.slice_segment_count == 3
            && !info.p_slice_segment_offsets.is_null()
            && core::slice::from_raw_parts(info.p_slice_segment_offsets, 3) == [0, 64, 160]
            && info.p_std_picture_info.as_ref().is_some_and(|p| {
                p.flags.IrapPicFlag() == 1
                    && p.flags.IdrPicFlag() == 1
                    && p.flags.IsReference() == 1
                    && p.flags.short_term_ref_pic_set_sps_flag() == 0
                    && p.PicOrderCntVal == 0
                    && p.sps_video_parameter_set_id == 0
                    && p.pps_seq_parameter_set_id == 5
                    && p.pps_pic_parameter_set_id == 9
                    && p.RefPicSetStCurrBefore == [0xff; 8]
                    && p.RefPicSetStCurrAfter == [0xff; 8]
                    && p.RefPicSetLtCurr == [0xff; 8]
            })
    }
}

unsafe extern "system" fn decode(cmd: Cmd, info: *const vk::VideoDecodeInfoKHR) {
    let d = &*info;
    let setup = if let Some(inter) = INTER.with(Cell::get) {
        serial::decode_valid(d, inter)
    } else {
        d.p_setup_reference_slot.as_ref().is_some_and(|s| {
            s.slot_index == 0
                && s.p_picture_resource
                    .as_ref()
                    .is_some_and(|p| picture(p, DPB))
                && codec_info(s.p_next, d.p_next)
        }) && d.reference_slot_count == 0
    };
    event(
        cmd,
        "decode",
        setup
            && d.src_buffer.as_raw() == INPUT
            && d.src_buffer_offset == 0
            && d.src_buffer_range == 256
            && picture(&d.dst_picture_resource, DEST.with(Cell::get)),
    );
}

unsafe extern "system" fn end(cmd: Cmd, _: *const vk::VideoEndCodingInfoKHR) {
    event(cmd, "end coding", true);
}

unsafe extern "system" fn copy(
    cmd: Cmd,
    image: vk::Image,
    layout: LayoutVk,
    buffer: vk::Buffer,
    count: u32,
    regions: *const vk::BufferImageCopy,
) {
    let plane = |r: &vk::BufferImageCopy, aspect, offset, width, height| {
        r.image_subresource.aspect_mask == aspect
            && r.image_subresource.base_array_layer == output_layer()
            && r.image_subresource.layer_count == 1
            && r.buffer_offset == offset
            && r.image_extent
                == vk::Extent3D {
                    width,
                    height,
                    depth: 1,
                }
    };
    event(
        cmd,
        "copy",
        image.as_raw() == DEST.with(Cell::get)
            && layout == LayoutVk::TRANSFER_SRC_OPTIMAL
            && buffer.as_raw() == STAGING
            && count == 2
            && !regions.is_null()
            && plane(&*regions, vk::ImageAspectFlags::PLANE_0, 0, 128, 96)
            && plane(
                &*regions.add(1),
                vk::ImageAspectFlags::PLANE_1,
                luma_bytes(),
                64,
                48,
            ),
    );
}

fn load(name: &CStr) -> *const c_void {
    match name.to_bytes() {
        b"vkGetDeviceProcAddr" => get_proc as *const c_void,
        b"vkCmdPipelineBarrier2" => barrier as *const c_void,
        b"vkCmdResetQueryPool" => reset as *const c_void,
        b"vkCmdBeginQuery" => begin_query as *const c_void,
        b"vkCmdEndQuery" => end_query as *const c_void,
        b"vkCmdBeginVideoCodingKHR" => begin as *const c_void,
        b"vkCmdControlVideoCodingKHR" => control as *const c_void,
        b"vkCmdDecodeVideoKHR" => decode as *const c_void,
        b"vkCmdEndVideoCodingKHR" => end as *const c_void,
        b"vkCmdCopyImageToBuffer" => copy as *const c_void,
        _ => ptr::null(),
    }
}

unsafe extern "system" fn get_proc(_: vk::Device, name: *const c_char) -> vk::PFN_vkVoidFunction {
    let address = load(CStr::from_ptr(name));
    if address.is_null() {
        None
    } else {
        Some(mem::transmute::<*const c_void, unsafe extern "system" fn()>(address))
    }
}

#[test]
fn records_one_queried_idr_and_two_plane_copy_for_both_layouts() {
    let instance = unsafe { ash::Instance::load_with(load, vk::Instance::from_raw(4)) };
    let device = unsafe { ash::Device::load_with(load, vk::Device::from_raw(5)) };
    for profile in [Profile::AvcHigh, Profile::HevcMain, Profile::HevcMain10] {
        PROFILE.with(|v| v.set(profile));
        let avc = profile == Profile::AvcHigh;
        let layout = Layout::new(&Sequence {
            profile,
            min_block_size: if avc { 16 } else { 8 },
            id: if avc { 3 } else { 5 },
            vps_id: (!avc).then_some(0),
            coded_width: 128,
            coded_height: 96,
            width: 126,
            height: 94,
            left: 0,
            top: 0,
            bit_depth: if profile == Profile::HevcMain10 {
                10
            } else {
                8
            },
        })
        .unwrap();
        // StdVideo pictures contain only integer fields and flag bits.
        let picture = if avc {
            let mut p: vk::native::StdVideoDecodeH264PictureInfo = unsafe { mem::zeroed() };
            p.flags.set_IdrPicFlag(1);
            p.flags.set_is_reference(1);
            p.flags.set_is_intra(1);
            p.seq_parameter_set_id = 3;
            p.pic_parameter_set_id = 11;
            Picture::Avc(p)
        } else {
            let mut p: vk::native::StdVideoDecodeH265PictureInfo = unsafe { mem::zeroed() };
            p.flags.set_IrapPicFlag(1);
            p.flags.set_IdrPicFlag(1);
            p.flags.set_IsReference(1);
            p.pps_seq_parameter_set_id = 5;
            p.pps_pic_parameter_set_id = 9;
            p.RefPicSetStCurrBefore = [0xff; 8];
            p.RefPicSetStCurrAfter = [0xff; 8];
            p.RefPicSetLtCurr = [0xff; 8];
            Picture::Hevc(p)
        };
        for output in [DPB, OUTPUT] {
            DEST.with(|v| v.set(output));
            let job = Job {
                query: vk::QueryPool::from_raw(QUERY),
                session: vk::VideoSessionKHR::from_raw(2),
                parameters: vk::VideoSessionParametersKHR::from_raw(3),
                dpb: vk::Image::from_raw(DPB),
                dpb_view: vk::ImageView::from_raw(DPB + 100),
                output: vk::Image::from_raw(output),
                output_view: vk::ImageView::from_raw(output + 100),
                extent: EXTENT,
                input: vk::Buffer::from_raw(INPUT),
                range: 256,
                offsets: if avc { &[0, 96] } else { &[0, 64, 160] },
                picture: &picture,
                staging: vk::Buffer::from_raw(STAGING),
                layout: &layout,
            };
            unsafe { record::record(&device, &instance, Cmd::from_raw(1), &job) };
            let calls = LOG.with(|log| mem::take(&mut *log.borrow_mut()));
            assert_eq!(
                calls.as_slice(),
                [
                    "prepare",
                    "reset query",
                    "begin coding",
                    "reset coding",
                    "begin query",
                    "decode",
                    "end query",
                    "end coding",
                    "transfer",
                    "copy",
                    "host"
                ],
                "{profile:?} output {output}"
            );
        }
    }
}
