// SPDX-License-Identifier: MIT
//! Isolated VM fixture compiled only with --cfg anyos_test_uvc.
//! Replaces the physical device selector entirely in this build.
use crate::drivers::usb::media::{self, uvc};
#[derive(Clone, Copy)]
pub struct Device {
    pub mode: [u8; media::RECORD],
}
pub fn select() -> Option<Device> {
    let mut mode = [0; media::RECORD];
    mode[..16].copy_from_slice(&[1, 1, 0, 129, 2, 2, 1, 1, 32, 0, 16, 0, 21, 22, 5, 0]);
    Some(Device { mode })
}

pub struct Camera {
    frames: uvc::Frames,
    offset: usize,
    fid: u8,
}

impl Camera {
    pub fn open(dev: Device) -> Result<Self, ()> {
        let frames = uvc::negotiate_bulk(&dev.mode, 4096, 1024, |request, selector, data| {
            match (request, selector) {
                (0x85, 0x100) => data.copy_from_slice(&26u16.to_le_bytes()),
                (0x81, 0x100) => {
                    data[18..22].copy_from_slice(&1024u32.to_le_bytes());
                    data[22..26].copy_from_slice(&258u32.to_le_bytes());
                }
                (1, 0x100 | 0x200) => {}
                _ => return None,
            }
            Some(data.len())
        })
        .ok_or(())?;
        Ok(Self {
            frames,
            offset: 0,
            fid: 0,
        })
    }
    pub fn frame_size(&self) -> usize {
        self.frames.frame_size()
    }
    pub fn next(&mut self) -> Result<Option<&[u8]>, ()> {
        let mut payload = [0; 258];
        payload[0] = 2;
        payload[1] = self.fid;
        for (i, pair) in payload[2..].chunks_exact_mut(2).enumerate() {
            pair.copy_from_slice(&[
                ((self.offset / 2 + i) / 32 * 12 + self.fid as usize) as u8,
                128,
            ]);
        }
        self.offset += 256;
        if self.offset == 1024 {
            payload[1] |= 2;
            self.offset = 0;
            self.fid ^= 1;
        }
        Ok(self.frames.push(&payload))
    }
}
