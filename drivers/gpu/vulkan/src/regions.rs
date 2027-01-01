// SPDX-License-Identifier: MIT
//! A window and its decorations often damage the same few rectangles in
//! alternating order. Keep the corresponding Vulkan attachments and their
//! framebuffer objects together. Only the 2D entry point uses this cache.
use crate::{Gl, device::Result};

const LIMIT: u64 = 16 << 20;
const COUNT: usize = 8;

pub(super) struct Region {
    pub size: (u32, u32),
    pub pair: (usize, usize),
    bytes: u64,
}

impl Gl {
    pub(super) fn keep_region(&mut self, pair: (usize, usize)) {
        let Some(size) = self.image(pair.0).map(|i| i.size) else {
            self.release(pair.1);
            return;
        };
        let bytes = [pair.0, pair.1].into_iter()
            .map(|i| self.image(i).map_or(LIMIT + 1, |image| image.span.size))
            .fold(0u64, u64::saturating_add);
        if bytes > LIMIT {
            self.release(pair.0);
            self.release(pair.1);
            return;
        }
        let mut total = bytes + self.regions.iter().map(|r| r.bytes).sum::<u64>();
        while self.regions.len() >= COUNT || total > LIMIT {
            let old = self.regions.remove(0);
            total -= old.bytes;
            self.release(old.pair.0);
            self.release(old.pair.1);
        }
        self.regions.push(Region { size, pair, bytes });
    }

    pub(super) fn resize_region(&mut self, size: (u32, u32)) -> Result<()> {
        if self.size == size {
            return Ok(());
        }
        // The viewport, render area, scissor and readback use the requested
        // extent. A moving window can reuse a larger backing without copying
        // the unused rows or clearing them.
        let fits = |(w, h): (u32, u32)| w >= size.0 && h >= size.1;
        if self.image(self.main.0).is_some_and(|image| fits(image.size)) {
            self.leave_target()?;
            self.aim(self.main())?;
            self.size = size;
            return self.clear_target(Some([0.; 4]), Some(1.));
        }
        let Some(i) = self.regions.iter().position(|r| fits(r.size)) else {
            return self.new_target(size.0, size.1, true);
        };
        let next = self.regions.remove(i);
        // Keep the real layouts and resource serials for barriers. Clear on
        // first use, just as a newly allocated color/depth pair would.
        self.aim((Some(next.pair.0), Some(next.pair.1)))?;
        self.keep_region(self.main);
        self.size = size;
        self.main = next.pair;
        self.clear_target(Some([0.; 4]), Some(1.))
    }
}

#[cfg(all(test, feature = "host"))]
#[test]
fn alternating_regions_reuse_cleared_attachments() {
    let mut gl = Gl::open(8, 8).unwrap();
    let first = gl.main;
    let mut pixels = [0; 8 * 8 * 4];
    for _ in 0..12 {
        gl.clear_target(Some([1., 1., 1., 1.]), None).unwrap();
        gl.read_back(&mut pixels).unwrap();
        assert_eq!(pixels, [255; 8 * 8 * 4]);
        gl.resize_region((9, 7)).unwrap();
        gl.clear_target(Some([1., 0., 0., 1.]), None).unwrap();
        gl.fetch().unwrap();
        gl.resize_region((8, 8)).unwrap();
        assert_eq!(gl.main, first);
        gl.read_back(&mut pixels).unwrap();
        assert!(pixels.chunks_exact(4).all(|p| p == [0, 0, 0, 255]));
        assert_eq!(gl.serials, 4);
    }
    gl.resize_region((128, 128)).unwrap();
    let serial = gl.serials;
    for side in [15, 97, 23, 128, 99] {
        gl.resize_region((side, side)).unwrap();
        gl.clear_target(Some([0., 1., 0., 1.]), None).unwrap();
        let mut out = alloc::vec![0; (side * side * 4) as usize];
        gl.read_back(&mut out).unwrap();
        assert!(out.chunks_exact(4).all(|p| p == [0, 255, 0, 255]));
        assert_eq!(gl.serials, serial);
    }
    for w in 130..150 {
        gl.resize_region((w, 32)).unwrap();
        assert!(gl.regions.len() <= COUNT);
    }
    // Two 1,536 × 1,024 pairs cannot both fit under the byte limit.
    for w in [1536, 1537, 1538] {
        gl.resize_region((w, 1024)).unwrap();
        assert!(gl.regions.iter().map(|r| r.bytes).sum::<u64>() <= LIMIT);
    }
    gl.close();
}
