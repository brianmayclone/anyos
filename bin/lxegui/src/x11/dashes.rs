//! X11 line styles. Distances count steps along a zero-width raster line.
use super::{word, GraphicsContext};
use alloc::vec::Vec;

const STYLE: u32 = 1 << 5;
const OFFSET: u32 = 1 << 20;
const LIST: u32 = 1 << 21;

#[derive(Default)]
pub(super) struct Dashes {
    style: u8,
    offset: u16,
    // Cumulative ends let a clipped line skip directly to any visible pixel.
    // The empty representation denotes the default four-pixel dash.
    ends: Vec<u32>,
}

impl Dashes {
    pub(super) fn change(&mut self, field: impl Fn(u32) -> Option<u32>) -> Result<(), u32> {
        let style = field(STYLE).map(|v| v as u8);
        let length = field(LIST).map(|v| v as u8);
        if let Some(bad) = style.filter(|s| *s > 2) {
            return Err(u32::from(bad));
        }
        if length == Some(0) {
            return Err(0);
        }
        if let Some(style) = style {
            self.style = style;
        }
        if let Some(offset) = field(OFFSET) {
            self.offset = offset as u16;
        }
        if let Some(length) = length {
            self.ends.clear();
            self.ends.push(u32::from(length));
        }
        Ok(())
    }

    pub(super) fn copy_from(&mut self, src: &Self, mask: u32) {
        if mask & STYLE != 0 {
            self.style = src.style;
        }
        if mask & OFFSET != 0 {
            self.offset = src.offset;
        }
        if mask & LIST != 0 {
            self.ends.clone_from(&src.ends);
        }
    }

    pub(super) fn color(&self, distance: u64, gc: &GraphicsContext) -> Option<u32> {
        if self.style == 0 {
            return Some(gc.color);
        }
        let ends = if self.ends.is_empty() {
            &[4][..]
        } else {
            &self.ends
        };
        let period = u64::from(ends[ends.len() - 1]);
        // An odd list switches foreground and background on its next pass.
        let pos = distance + u64::from(self.offset);
        let phase = (pos % period) as u32;
        let index = ends.partition_point(|&end| end <= phase);
        let swap = ends.len() & 1 != 0 && (pos / period) & 1 != 0;
        if (index & 1 == 0) != swap {
            Some(gc.color)
        } else if self.style == 2 {
            Some(gc.background)
        } else {
            None
        }
    }
}

impl GraphicsContext {
    /// SetDashes validates the entire list before replacing either GC field.
    pub fn set_dashes(&mut self, b: &[u8]) -> Result<(), u8> {
        if b.len() < 12 {
            return Err(16); // BadLength
        }
        let n = usize::from(word(b, 10));
        if b.len() != 12 + n.next_multiple_of(4) {
            return Err(16);
        }
        let list = &b[12..12 + n];
        if list.is_empty() || list.contains(&0) {
            return Err(2); // BadValue
        }
        let mut ends = Vec::new();
        ends.try_reserve_exact(n).map_err(|_| 11u8)?; // BadAlloc
        let mut end = 0;
        for &length in list {
            end += u32::from(length);
            ends.push(end);
        }
        self.dashes.offset = word(b, 8);
        self.dashes.ends = ends;
        Ok(())
    }
}
