// SPDX-License-Identifier: MIT
//! Bind logical HEVC reference slots to layers of a single DPB array view.
//! This describes a decode operation only. No queue work is submitted here.
use super::{HevcReferences, Result};
use ash::vk::{self, native::StdVideoDecodeH265ReferenceInfo as Reference};

#[cfg(test)]
mod tests;

pub(crate) fn reference(poc: i32, unused: bool) -> Reference {
    let mut flags = vk::native::StdVideoDecodeH265ReferenceInfoFlags {
        _bitfield_align_1: [],
        _bitfield_1: Default::default(),
        __bindgen_padding_0: [0; 3],
    };
    flags.set_unused_for_reference(u32::from(unused));
    Reference {
        flags,
        PicOrderCntVal: poc,
    }
}

impl HevcReferences {
    /// POC expected in a currently active DPB layer before reconstruction.
    pub fn reference_poc(&self, slot: u8) -> Option<i32> {
        self.active.get(usize::from(slot)).copied().flatten()
    }

    /// Build the setup and active slots for VkVideoDecodeInfoKHR. The caller
    /// provides the session's DPB view, coded extent and usable layer count.
    /// All pointers into the stack-backed pNext chains expire on return.
    pub fn with_slots<T>(
        &self,
        view: vk::ImageView,
        extent: vk::Extent2D,
        layers: u32,
        bind: impl FnOnce(&vk::VideoReferenceSlotInfoKHR<'_>, &[vk::VideoReferenceSlotInfoKHR<'_>]) -> T,
    ) -> Result<T> {
        if view == vk::ImageView::null() || extent.width == 0 || extent.height == 0 {
            return Err("invalid HEVC DPB view or extent");
        }
        let setup = self.reconstruction.ok_or("skipped HEVC picture")?;
        if u32::from(setup) >= layers || self.setup.is_some_and(|s| s != setup) {
            return Err("invalid HEVC reconstruction layer");
        }
        let mut indices = [setup; 16];
        let mut records = [reference(self.poc, self.setup.is_none()); 16];
        let mut count = 1;
        for slot in self
            .before
            .into_iter()
            .chain(self.after)
            .filter(|&s| s != 0xff)
        {
            if count == indices.len()
                || u32::from(slot) >= layers
                || indices[..count].contains(&slot)
            {
                return Err("invalid or reused HEVC DPB layer");
            }
            let poc = self.reference_poc(slot).ok_or("missing HEVC DPB picture")?;
            indices[count] = slot;
            records[count] = reference(poc, false);
            count += 1;
        }
        if self.active.iter().flatten().count() != count - 1 {
            return Err("incomplete HEVC DPB bindings");
        }

        // Fill all backing storage before taking addresses. The first element
        // is the new reconstruction, the remaining elements are read-only.
        let resources = indices.map(|layer| {
            vk::VideoPictureResourceInfoKHR::default()
                .image_view_binding(view)
                .base_array_layer(u32::from(layer))
                .coded_extent(extent)
        });
        let mut chains = [vk::VideoDecodeH265DpbSlotInfoKHR::default(); 16];
        let mut slots = [vk::VideoReferenceSlotInfoKHR::default(); 16];
        for (i, chain) in chains.iter_mut().take(count).enumerate() {
            *chain = vk::VideoDecodeH265DpbSlotInfoKHR::default().std_reference_info(&records[i]);
            slots[i] = vk::VideoReferenceSlotInfoKHR::default()
                .slot_index(i32::from(indices[i]))
                .picture_resource(&resources[i])
                .push_next(chain);
        }
        Ok(bind(&slots[0], &slots[1..count]))
    }
}
