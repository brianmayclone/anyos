// SPDX-License-Identifier: MIT
//! Describe one single-slice HEVC operation for a serial decoder.
//! The caller owns memory, layout transitions and the video coding scope.
use super::{HevcReferences, Result};
use ash::vk;

/// Capture the validated headers while the order planner still has the
/// access unit and its session parameters. Never mix in a later packet.
pub(in crate::sequence) struct Command {
    pub(in crate::sequence) kind: u8,
    pub(in crate::sequence) profile: crate::Profile,
    pub(in crate::sequence) ids: [u8; 3],
    pub(in crate::sequence) extent: vk::Extent2D,
    pub(in crate::sequence) range: u64,
}

impl core::fmt::Debug for Command {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("Command")
            .field("kind", &self.kind)
            .field("ids", &self.ids)
            .field("extent", &[self.extent.width, self.extent.height])
            .field("range", &self.range)
            .finish()
    }
}

impl HevcReferences {
    pub(crate) fn check_layout(&self, layout: &crate::readback::Layout, first: bool) -> Result<()> {
        let cmd = self.command.as_ref().ok_or("missing HEVC command")?;
        if first && cmd.kind < 16 {
            return Err("HEVC recording must start at random access");
        }
        if cmd.profile != layout.seq.profile
            || cmd.extent.width != layout.seq.coded_width
            || cmd.extent.height != layout.seq.coded_height
        {
            return Err("HEVC readback layout mismatch");
        }
        Ok(())
    }

    /// Describe a decode from the planned packet at buffer offset zero into
    /// the selected output layer. All nested pointers expire on callback return.
    /// This does not validate Vulkan handles or submit work to a queue.
    pub fn with_decode_info<T>(
        &self,
        input: vk::Buffer,
        output: vk::ImageView,
        dpb: vk::ImageView,
        layers: u32,
        record: impl FnOnce(&vk::VideoDecodeInfoKHR<'_>) -> T,
    ) -> Result<T> {
        self.with_records(input, output, dpb, layers, |info, _, _| record(info))
    }

    /// Build matching begin and decode descriptions for one coding scope.
    /// The caller must have completed prior decodes and preserved all active
    /// pictures. Initialize a new session before its first decode only.
    /// Pointers in both descriptions expire when the callback returns.
    pub fn with_coding_scope<T>(
        &self,
        session: vk::VideoSessionKHR,
        parameters: vk::VideoSessionParametersKHR,
        input: vk::Buffer,
        output: vk::ImageView,
        dpb: vk::ImageView,
        layers: u32,
        record: impl FnOnce(&vk::VideoBeginCodingInfoKHR<'_>, &vk::VideoDecodeInfoKHR<'_>) -> T,
    ) -> Result<T> {
        if session == vk::VideoSessionKHR::null()
            || parameters == vk::VideoSessionParametersKHR::null()
        {
            return Err("missing HEVC session or parameters");
        }
        self.with_records(input, output, dpb, layers, |info, setup, active| {
            // with_slots bounds the combined list to 16. The reconstruction
            // layer enters the scope unassociated, even when reusing a layer.
            // Only the decode operation specifies its new slot and POC.
            let mut bound = [vk::VideoReferenceSlotInfoKHR::default(); 16];
            bound[0].slot_index = -1;
            bound[0].p_picture_resource = setup.p_picture_resource;
            bound[1..1 + active.len()].copy_from_slice(active);
            let begin = vk::VideoBeginCodingInfoKHR::default()
                .video_session(session)
                .video_session_parameters(parameters)
                .reference_slots(&bound[..1 + active.len()]);
            record(&begin, info)
        })
    }

    fn with_records<T>(
        &self,
        input: vk::Buffer,
        output: vk::ImageView,
        dpb: vk::ImageView,
        layers: u32,
        record: impl FnOnce(
            &vk::VideoDecodeInfoKHR<'_>,
            &vk::VideoReferenceSlotInfoKHR<'_>,
            &[vk::VideoReferenceSlotInfoKHR<'_>],
        ) -> T,
    ) -> Result<T> {
        let cmd = self
            .command
            .as_ref()
            .ok_or("no HEVC decode for skipped picture")?;
        if input == vk::Buffer::null() || output == vk::ImageView::null() {
            return Err("expected HEVC input and output");
        }
        let mut flags = vk::native::StdVideoDecodeH265PictureInfoFlags {
            _bitfield_align_1: [],
            _bitfield_1: Default::default(),
            __bindgen_padding_0: [0; 3],
        };
        flags.set_IrapPicFlag(u32::from(cmd.kind >= 16));
        flags.set_IdrPicFlag(u32::from(matches!(cmd.kind, 19 | 20)));
        flags.set_IsReference(u32::from(self.setup.is_some()));
        let picture = vk::native::StdVideoDecodeH265PictureInfo {
            flags,
            sps_video_parameter_set_id: cmd.ids[0],
            pps_seq_parameter_set_id: cmd.ids[1],
            pps_pic_parameter_set_id: cmd.ids[2],
            PicOrderCntVal: self.poc,
            // Only explicit short-term sets are accepted by the planner.
            NumDeltaPocsOfRefRpsIdx: 0,
            NumBitsForSTRefPicSetInSlice: self.set_bits,
            RefPicSetStCurrBefore: self.before,
            RefPicSetStCurrAfter: self.after,
            RefPicSetLtCurr: [0xff; 8],
            reserved: 0,
        };
        self.with_slots(dpb, cmd.extent, layers, |setup, active| {
            let mut codec = vk::VideoDecodeH265PictureInfoKHR::default()
                .std_picture_info(&picture)
                .slice_segment_offsets(&[0]);
            let dst = vk::VideoPictureResourceInfoKHR::default()
                .image_view_binding(output)
                .base_array_layer(if output == dpb {
                    setup.slot_index as u32
                } else {
                    0
                })
                .coded_extent(cmd.extent);
            let mut info = vk::VideoDecodeInfoKHR::default()
                .src_buffer(input)
                .src_buffer_range(cmd.range)
                .dst_picture_resource(dst)
                .setup_reference_slot(setup)
                .push_next(&mut codec);
            if !active.is_empty() {
                info = info.reference_slots(active);
            }
            record(&info, setup, active)
        })
    }
}

#[cfg(test)]
mod tests;
