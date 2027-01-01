// SPDX-License-Identifier: MIT
//! Session parameter storage and updates for AVC and HEVC.
use super::{event, std, Alloc, Case};
use ash::vk::{self, Handle};
use core::cell::Cell;

std::thread_local! {
    static CODEC: Cell<u32> = const { Cell::new(0) };
}

pub(super) fn select(op: vk::VideoCodecOperationFlagsKHR) {
    CODEC.with(|codec| codec.set(op.as_raw()));
}

unsafe fn valid(info: &vk::VideoSessionParametersCreateInfoKHR) -> bool {
    if info.video_session.as_raw() != 4
        || !info.video_session_parameters_template.is_null()
        || !info.flags.is_empty()
        || info.p_next.is_null()
    {
        return false;
    }
    let ty = (*info.p_next.cast::<vk::BaseInStructure>()).s_type;
    let codec = CODEC.with(Cell::get);
    if codec == vk::VideoCodecOperationFlagsKHR::DECODE_H264.as_raw()
        && ty == vk::StructureType::VIDEO_DECODE_H264_SESSION_PARAMETERS_CREATE_INFO_KHR
    {
        let p = &*info
            .p_next
            .cast::<vk::VideoDecodeH264SessionParametersCreateInfoKHR>();
        p.max_std_sps_count == 1
            && p.max_std_pps_count == 1
            && p.p_parameters_add_info.is_null()
            && p.p_next.is_null()
    } else if codec == vk::VideoCodecOperationFlagsKHR::DECODE_H265.as_raw()
        && ty == vk::StructureType::VIDEO_DECODE_H265_SESSION_PARAMETERS_CREATE_INFO_KHR
    {
        let p = &*info
            .p_next
            .cast::<vk::VideoDecodeH265SessionParametersCreateInfoKHR>();
        p.max_std_vps_count == 1
            && p.max_std_sps_count == 1
            && p.max_std_pps_count == 1
            && p.p_parameters_add_info.is_null()
            && p.p_next.is_null()
    } else {
        false
    }
}

pub(super) unsafe extern "system" fn create(
    device: vk::Device,
    info: *const vk::VideoSessionParametersCreateInfoKHR,
    _: Alloc,
    out: *mut vk::VideoSessionParametersKHR,
) -> vk::Result {
    if device.as_raw() != 3 || !valid(&*info) {
        event('!');
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    }
    *out = match event('<') {
        Case::ParameterFailure => return vk::Result::ERROR_OUT_OF_DEVICE_MEMORY,
        Case::NullParameters => vk::VideoSessionParametersKHR::null(),
        _ => vk::VideoSessionParametersKHR::from_raw(30),
    };
    vk::Result::SUCCESS
}

pub(super) unsafe extern "system" fn destroy(
    device: vk::Device,
    parameters: vk::VideoSessionParametersKHR,
    _: Alloc,
) {
    event(if device.as_raw() == 3 && parameters.as_raw() == 30 {
        '>'
    } else {
        '!'
    });
}

unsafe fn valid_avc_update(info: &vk::VideoSessionParametersUpdateInfoKHR) -> bool {
    if info.s_type != vk::StructureType::VIDEO_SESSION_PARAMETERS_UPDATE_INFO_KHR
        || info.update_sequence_count != 1
        || info.p_next.is_null()
        || (*info.p_next.cast::<vk::BaseInStructure>()).s_type
            != vk::StructureType::VIDEO_DECODE_H264_SESSION_PARAMETERS_ADD_INFO_KHR
    {
        return false;
    }
    let add = &*info
        .p_next
        .cast::<vk::VideoDecodeH264SessionParametersAddInfoKHR>();
    if !add.p_next.is_null()
        || add.std_sps_count != 1
        || add.std_pps_count != 1
        || add.p_std_sp_ss.is_null()
        || add.p_std_pp_ss.is_null()
    {
        return false;
    }
    let sps = &*add.p_std_sp_ss;
    let pps = &*add.p_std_pp_ss;
    sps.seq_parameter_set_id == 3
        && pps.seq_parameter_set_id == 3
        && pps.pic_parameter_set_id == 11
        && sps.pic_width_in_mbs_minus1 == 7
        && sps.pic_height_in_map_units_minus1 == 5
        && sps.frame_crop_right_offset == 1
        && sps.frame_crop_bottom_offset == 1
        && sps.pSequenceParameterSetVui.is_null()
}

unsafe fn valid_hevc_update(
    info: &vk::VideoSessionParametersUpdateInfoKHR,
    profile: crate::Profile,
) -> bool {
    if info.s_type != vk::StructureType::VIDEO_SESSION_PARAMETERS_UPDATE_INFO_KHR
        || info.update_sequence_count != 1
        || info.p_next.is_null()
        || (*info.p_next.cast::<vk::BaseInStructure>()).s_type
            != vk::StructureType::VIDEO_DECODE_H265_SESSION_PARAMETERS_ADD_INFO_KHR
    {
        return false;
    }
    let add = &*info
        .p_next
        .cast::<vk::VideoDecodeH265SessionParametersAddInfoKHR>();
    if !add.p_next.is_null()
        || add.std_vps_count != 1
        || add.std_sps_count != 1
        || add.std_pps_count != 1
        || add.p_std_vp_ss.is_null()
        || add.p_std_sp_ss.is_null()
        || add.p_std_pp_ss.is_null()
    {
        return false;
    }
    let vps = &*add.p_std_vp_ss;
    let sps = &*add.p_std_sp_ss;
    let pps = &*add.p_std_pp_ss;
    let (idc, depth) = match profile {
        crate::Profile::HevcMain => (1, 0),
        crate::Profile::HevcMain10 => (2, 2),
        _ => return false,
    };
    // These records must remain live while the driver consumes the update.
    for ptr in [vps.pProfileTierLevel, sps.pProfileTierLevel] {
        let Some(tier) = ptr.as_ref() else {
            return false;
        };
        if tier.general_profile_idc != idc
            || tier.general_level_idc
                != vk::native::StdVideoH265LevelIdc_STD_VIDEO_H265_LEVEL_IDC_1_0
        {
            return false;
        }
    }
    for ptr in [vps.pDecPicBufMgr, sps.pDecPicBufMgr] {
        let Some(dpb) = ptr.as_ref() else {
            return false;
        };
        if dpb.max_dec_pic_buffering_minus1[0] != 3 {
            return false;
        }
    }
    vps.vps_video_parameter_set_id == 0
        && sps.sps_video_parameter_set_id == 0
        && sps.sps_seq_parameter_set_id == 5
        && pps.sps_video_parameter_set_id == 0
        && pps.pps_seq_parameter_set_id == 5
        && pps.pps_pic_parameter_set_id == 9
        && sps.bit_depth_luma_minus8 == depth
        && sps.bit_depth_chroma_minus8 == depth
        && sps.pic_width_in_luma_samples == 128
        && sps.pic_height_in_luma_samples == 96
        && sps.conf_win_right_offset == 1
        && sps.conf_win_bottom_offset == 1
        && sps.pSequenceParameterSetVui.is_null()
}

pub(super) unsafe extern "system" fn update(
    device: vk::Device,
    parameters: vk::VideoSessionParametersKHR,
    info: *const vk::VideoSessionParametersUpdateInfoKHR,
) -> vk::Result {
    let case = event('+');
    let codec = CODEC.with(Cell::get);
    let valid = device.as_raw() == 3
        && parameters.as_raw() == 30
        && !info.is_null()
        && match case {
            Case::AvcUpdate | Case::AvcUpdateFailure => {
                codec == vk::VideoCodecOperationFlagsKHR::DECODE_H264.as_raw()
                    && valid_avc_update(&*info)
            }
            Case::HevcUpdate { profile, .. } => {
                codec == vk::VideoCodecOperationFlagsKHR::DECODE_H265.as_raw()
                    && valid_hevc_update(&*info, profile)
            }
            _ => false,
        };
    if !valid {
        event('!');
        return vk::Result::ERROR_INITIALIZATION_FAILED;
    }
    if matches!(
        case,
        Case::AvcUpdateFailure | Case::HevcUpdate { fail: true, .. }
    ) {
        vk::Result::ERROR_OUT_OF_DEVICE_MEMORY
    } else {
        vk::Result::SUCCESS
    }
}
