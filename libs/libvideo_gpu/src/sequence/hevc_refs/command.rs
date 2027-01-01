// SPDX-License-Identifier: MIT
//! Describe one single-slice HEVC operation for a serial decoder.
//! The caller owns memory, layout transitions and the video coding scope.
use super::{HevcReferences, Result};
use ash::vk;

/// Capture the validated headers while the order planner still has the
/// access unit and its session parameters. Never mix in a later packet.
pub(in crate::sequence) struct Command {
    pub(in crate::sequence) kind: u8,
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
    /// Describe a decode from the planned packet at buffer offset zero into
    /// a distinct output image. All nested pointers expire on callback return.
    /// This does not validate Vulkan handles or submit work to a queue.
    pub fn with_decode_info<T>(
        &self,
        input: vk::Buffer,
        output: vk::ImageView,
        dpb: vk::ImageView,
        layers: u32,
        record: impl FnOnce(&vk::VideoDecodeInfoKHR<'_>) -> T,
    ) -> Result<T> {
        let cmd = self
            .command
            .as_ref()
            .ok_or("no HEVC decode for skipped picture")?;
        if input == vk::Buffer::null() || output == vk::ImageView::null() || output == dpb {
            return Err("expected HEVC input and separate output");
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
            record(&info)
        })
    }
}

#[cfg(test)]
mod tests;
