// SPDX-License-Identifier: MIT
//! Compare a completed, CPU-visible two-plane copy to a planar 4:2:0
//! reference. This code never submits work or infers where the copy came from.
use crate::{sequence::Sequence, Profile};
use ash::vk;
pub(crate) mod buffer;
mod sequence;
pub use sequence::FrameComparison;

#[cfg(test)]
mod tests;

#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    PlaneSize,
    ReferenceSize,
    Mismatch {
        plane: char,
        x: u32,
        y: u32,
        expected: u16,
        actual: u16,
    },
}

/// Tightly packed NV12 or P010LE, including the coded area outside the crop.
/// The reference contains only the visible pixels, in Y, U, V order.
#[derive(Debug)]
pub struct Layout {
    pub(crate) seq: Sequence,
    bytes: usize,
    luma: usize,
    total: usize,
}

impl Layout {
    pub fn new(seq: &Sequence) -> Result<Self, &'static str> {
        let bytes = match (seq.profile, seq.bit_depth) {
            (Profile::HevcMain10, 10) => 2usize,
            (Profile::AvcHigh | Profile::HevcMain, 8) => 1,
            _ => return Err("unsupported readback depth"),
        };
        let (w, h) = (seq.coded_width, seq.coded_height);
        if seq.width == 0
            || seq.height == 0
            || (w | h | seq.width | seq.height | seq.left | seq.top) & 1 != 0
            || seq.width > w
            || seq.height > h
            || seq.left > w - seq.width
            || seq.top > h - seq.height
        {
            return Err("invalid 4:2:0 readback crop");
        }
        let luma = (w as usize)
            .checked_mul(h as usize)
            .and_then(|n| n.checked_mul(bytes))
            .ok_or("readback overflow")?;
        let total = luma
            .checked_add(luma / 2)
            .filter(|&n| n <= isize::MAX as usize)
            .ok_or("readback overflow")?;
        Ok(Self {
            seq: *seq,
            bytes,
            luma,
            total,
        })
    }

    /// Exact byte range to copy, excluding any allocation padding.
    pub fn len(&self) -> usize {
        self.total
    }

    pub fn is_empty(&self) -> bool {
        self.total == 0
    }

    /// The second plane consists of U/V pairs, so its extent is in
    /// half-resolution texels. Zero row length selects tight packing.
    pub fn regions(&self, layer: u32) -> [vk::BufferImageCopy; 2] {
        let region = |aspect, offset, div| {
            vk::BufferImageCopy::default()
                .buffer_offset(offset)
                .image_subresource(
                    vk::ImageSubresourceLayers::default()
                        .aspect_mask(aspect)
                        .base_array_layer(layer)
                        .layer_count(1),
                )
                .image_extent(vk::Extent3D {
                    width: self.seq.coded_width / div,
                    height: self.seq.coded_height / div,
                    depth: 1,
                })
        };
        [
            region(vk::ImageAspectFlags::PLANE_0, 0, 1),
            region(vk::ImageAspectFlags::PLANE_1, self.luma as u64, 2),
        ]
    }

    /// Copy the visible NV12 samples at their coded positions. Never expose
    /// decoder padding outside the crop to a consumer of the output texture.
    pub fn copy_nv12(&self, planes: &[u8], output: &mut [u8]) -> Result<(), Error> {
        if self.bytes != 1 || planes.len() != self.total || output.len() != self.total {
            return Err(Error::PlaneSize);
        }
        let s = &self.seq;
        let pitch = s.coded_width as usize;
        output.fill(0);
        for (base, div) in [(0, 1), (self.luma, 2)] {
            let start = base + (s.top / div) as usize * pitch + s.left as usize;
            for y in 0..(s.height / div) as usize {
                let row = start + y * pitch;
                let range = row..row + s.width as usize;
                output[range.clone()].copy_from_slice(&planes[range]);
            }
        }
        Ok(())
    }

    /// Return the number of matching component samples, or the first
    /// difference in visible component coordinates. P010 stores its ten
    /// significant bits at the high end, yuv420p10le at the low end.
    pub fn compare(&self, planes: &[u8], planar: &[u8]) -> Result<usize, Error> {
        if planes.len() != self.total {
            return Err(Error::PlaneSize);
        }
        let s = &self.seq;
        let pixels = s.width as usize * s.height as usize;
        let samples = pixels + pixels / 2;
        if planar.len() != samples * self.bytes {
            return Err(Error::ReferenceSize);
        }
        let pitch = s.coded_width as usize * self.bytes;
        let mut reference = planar.chunks_exact(self.bytes);
        for (plane, div, base) in [
            ('Y', 1, 0),
            ('U', 2, self.luma),
            ('V', 2, self.luma + self.bytes),
        ] {
            let start = base + s.left as usize * self.bytes + (s.top / div) as usize * pitch;
            for y in 0..s.height / div {
                let row = start + y as usize * pitch;
                for x in 0..s.width / div {
                    let i = row + x as usize * div as usize * self.bytes;
                    let r = reference.next().ok_or(Error::ReferenceSize)?;
                    let (actual, expected) = if self.bytes == 1 {
                        (u16::from(planes[i]), u16::from(r[0]))
                    } else {
                        (
                            u16::from_le_bytes([planes[i], planes[i + 1]]) >> 6,
                            u16::from_le_bytes([r[0], r[1]]),
                        )
                    };
                    if actual != expected {
                        return Err(Error::Mismatch {
                            plane,
                            x,
                            y,
                            expected,
                            actual,
                        });
                    }
                }
            }
        }
        Ok(samples)
    }
}
