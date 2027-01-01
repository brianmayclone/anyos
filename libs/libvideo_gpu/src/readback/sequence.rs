// SPDX-License-Identifier: MIT
//! Compare a bounded clip in decode order against presentation-order YUV.
//! No pixel data is copied or retained from the staging buffer.
use super::{Error, Layout};
use crate::Result;

#[cfg(test)]
mod tests;

pub struct FrameComparison<'a> {
    layout: &'a Layout,
    planar: &'a [u8],
    frame_bytes: usize,
    presentation: [u8; 256],
    frames: usize,
    next: usize,
    failed: bool,
}

impl<'a> FrameComparison<'a> {
    /// Each entry of order identifies the packet that produced the corresponding
    /// visible reference picture. Only complete one-picture-per-packet clips
    /// with all pictures displayed are supported.
    pub fn new(layout: &'a Layout, order: &[u8], planar: &'a [u8]) -> Result<Self> {
        if order.is_empty() || order.len() > 256 {
            return Err("unsupported reference frame count");
        }
        let mut presentation = [0; 256];
        let mut seen = [false; 256];
        for (index, &tag) in order.iter().enumerate() {
            let packet = usize::from(tag);
            if packet >= order.len() || seen[packet] {
                return Err("invalid reference frame permutation");
            }
            seen[packet] = true;
            presentation[packet] = index as u8;
        }
        // Layout already checked the larger coded allocation including padding.
        let pixels = layout.seq.width as usize * layout.seq.height as usize;
        let frame_bytes = (pixels + pixels / 2) * layout.bytes;
        if frame_bytes.checked_mul(order.len()) != Some(planar.len()) {
            return Err("reference clip size mismatch");
        }
        Ok(Self {
            layout,
            planar,
            frame_bytes,
            presentation,
            frames: order.len(),
            next: 0,
            failed: false,
        })
    }

    /// Choose a fill whose first visible luma sample differs from the next
    /// reference, including all-black frames and repeated identical pictures.
    pub(crate) fn fill_byte(&self) -> Result<u8> {
        if self.failed || self.next >= self.frames {
            return Err("unexpected readback frame");
        }
        let start = usize::from(self.presentation[self.next]) * self.frame_bytes;
        Ok(
            if self.planar[start..start + self.layout.bytes]
                .iter()
                .all(|&b| b == 0)
            {
                0xff
            } else {
                0
            },
        )
    }

    /// Call once per completed copy, inside the queue's consume callback.
    /// A mismatch permanently invalidates the run, including a failed retry.
    pub fn compare(&mut self, planes: &[u8]) -> Result<usize> {
        if self.failed || self.next >= self.frames {
            self.failed = true;
            return Err("unexpected readback frame");
        }
        self.failed = true;
        let start = usize::from(self.presentation[self.next]) * self.frame_bytes;
        let expected = &self.planar[start..start + self.frame_bytes];
        let samples = self
            .layout
            .compare(planes, expected)
            .map_err(|error| match error {
                Error::PlaneSize => "readback plane size mismatch",
                Error::ReferenceSize => "readback reference size mismatch",
                Error::Mismatch { .. } => "readback pixel mismatch",
            })?;
        self.next += 1;
        self.failed = false;
        Ok(samples)
    }

    pub fn finish(self) -> Result<usize> {
        if self.failed || self.next != self.frames {
            return Err("incomplete or failed frame comparison");
        }
        Ok(self.next)
    }
}
