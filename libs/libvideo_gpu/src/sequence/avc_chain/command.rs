// SPDX-License-Identifier: MIT
//! Vulkan descriptions for a progressive AVC chain with two alternating DPB layers.
use super::{reference, AvcFrame, Result};
use ash::vk;

impl AvcFrame {
    /// Build matching begin and decode records. The input packet starts at
    /// offset zero. All pointers expire when the callback returns. The caller
    /// must keep the previous reconstruction alive until decode completes.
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
            || input == vk::Buffer::null()
            || output == vk::ImageView::null()
            || dpb == vk::ImageView::null()
            || layers < 2
        {
            return Err("missing AVC coding resources");
        }
        let idr = self.picture.flags.IdrPicFlag() != 0;
        if self.setup > 1
            || self.picture.flags.is_reference() == 0
            || idr != self.previous.is_none()
            || (idr && self.setup != 0)
            || self
                .previous
                .is_some_and(|(slot, _)| slot != (self.setup ^ 1))
        {
            return Err("invalid AVC reference slots");
        }
        let packet = &self.packet;
        if packet.offsets.as_slice() != [0]
            || packet.payload_len <= 4
            || packet.payload_len > packet.bytes.len()
            || !packet.bytes.starts_with(&[0, 0, 0, 1])
        {
            return Err("expected one AVC slice");
        }

        let resource = |view, layer| {
            vk::VideoPictureResourceInfoKHR::default()
                .image_view_binding(view)
                .coded_extent(vk::Extent2D {
                    width: self.sequence.coded_width,
                    height: self.sequence.coded_height,
                })
                .base_array_layer(layer)
        };
        let layer = u32::from(self.setup);
        let current = resource(dpb, layer);
        let dst = resource(output, if output == dpb { layer } else { 0 });
        let reconstruction = reference(&self.picture);
        let mut current_info =
            vk::VideoDecodeH264DpbSlotInfoKHR::default().std_reference_info(&reconstruction);
        let setup = vk::VideoReferenceSlotInfoKHR::default()
            .slot_index(self.setup.into())
            .picture_resource(&current)
            .push_next(&mut current_info);
        let mut picture = vk::VideoDecodeH264PictureInfoKHR::default()
            .std_picture_info(&self.picture)
            .slice_offsets(&packet.offsets);
        let mut decode = vk::VideoDecodeInfoKHR::default()
            .src_buffer(input)
            .src_buffer_range(packet.bytes.len() as u64)
            .dst_picture_resource(dst)
            .setup_reference_slot(&setup)
            .push_next(&mut picture);

        // A reconstruction enters unassociated. Only the decode assigns its slot.
        let mut bound = [vk::VideoReferenceSlotInfoKHR::default(); 2];
        bound[0] = bound[0].slot_index(-1).picture_resource(&current);
        let previous;
        let mut previous_info;
        if let Some((slot, pic)) = &self.previous {
            previous = resource(dpb, u32::from(*slot));
            previous_info = vk::VideoDecodeH264DpbSlotInfoKHR::default().std_reference_info(pic);
            bound[1] = bound[1]
                .slot_index((*slot).into())
                .picture_resource(&previous)
                .push_next(&mut previous_info);
            decode = decode.reference_slots(&bound[1..]);
        }
        let begin = vk::VideoBeginCodingInfoKHR::default()
            .video_session(session)
            .video_session_parameters(parameters)
            .reference_slots(&bound[..1 + usize::from(self.previous.is_some())]);
        Ok(record(&begin, &decode))
    }
}
