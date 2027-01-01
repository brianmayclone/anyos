// SPDX-License-Identifier: MIT
//! Route the real recording code through ash dispatch without a Vulkan driver.
extern crate std;
use super::{record, Job};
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
const LUMA: u64 = 128 * 96;
type Cmd = vk::CommandBuffer;

std::thread_local! {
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
            event(
                cmd,
                "transfer",
                i.image.as_raw() == dst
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
                    && b.size == LUMA * 3 / 2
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
    p.image_view_binding.as_raw() == id + 100 && p.coded_extent == EXTENT && p.base_array_layer == 0
}

unsafe extern "system" fn begin(cmd: Cmd, info: *const vk::VideoBeginCodingInfoKHR) {
    let b = &*info;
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

unsafe extern "system" fn decode(cmd: Cmd, info: *const vk::VideoDecodeInfoKHR) {
    let d = &*info;
    let setup = d.p_setup_reference_slot.as_ref().is_some_and(|s| {
        s.slot_index == 0
            && s.p_picture_resource
                .as_ref()
                .is_some_and(|p| picture(p, DPB))
            && s.p_next
                .cast::<vk::VideoDecodeH264DpbSlotInfoKHR>()
                .as_ref()
                .is_some_and(|slot| {
                    slot.s_type == vk::StructureType::VIDEO_DECODE_H264_DPB_SLOT_INFO_KHR
                        && slot
                            .p_std_reference_info
                            .as_ref()
                            .is_some_and(|r| r.FrameNum == 0 && r.PicOrderCnt == [0, 0])
                })
    });
    let avc = d
        .p_next
        .cast::<vk::VideoDecodeH264PictureInfoKHR>()
        .as_ref()
        .is_some_and(|p| {
            p.s_type == vk::StructureType::VIDEO_DECODE_H264_PICTURE_INFO_KHR
                && p.slice_count == 2
                && !p.p_slice_offsets.is_null()
                && core::slice::from_raw_parts(p.p_slice_offsets, 2) == [0, 96]
                && p.p_std_picture_info.as_ref().is_some_and(|pic| {
                    pic.flags.IdrPicFlag() == 1 && pic.pic_parameter_set_id == 11
                })
        });
    event(
        cmd,
        "decode",
        setup
            && avc
            && d.reference_slot_count == 0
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
            && r.image_subresource.base_array_layer == 0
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
                LUMA,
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
    let layout = Layout::new(&Sequence {
        profile: Profile::AvcHigh,
        min_block_size: 16,
        id: 3,
        vps_id: None,
        coded_width: 128,
        coded_height: 96,
        width: 126,
        height: 94,
        left: 0,
        top: 0,
        bit_depth: 8,
    })
    .unwrap();
    // StdVideo picture contains only integer fields and flag bits.
    let mut picture: vk::native::StdVideoDecodeH264PictureInfo = unsafe { mem::zeroed() };
    picture.flags.set_IdrPicFlag(1);
    picture.flags.set_is_reference(1);
    picture.flags.set_is_intra(1);
    picture.seq_parameter_set_id = 3;
    picture.pic_parameter_set_id = 11;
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
            offsets: &[0, 96],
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
            "output {output}"
        );
    }
}
