// SPDX-License-Identifier: MIT
//! Disposable test guests only. Copy the completed desktop while it is
//! stable. Neither encoding nor file I/O runs on the render thread.

use super::Compositor;
use crate::app::disk;
use alloc::{format, vec::Vec};
use anyos_std::{fs, println};
use libgpu::{adapters, CompositionTarget};

#[derive(Default)]
pub(super) struct Photo {
    requested: bool,
    pub(super) glass: bool,
    sequence: u32,
}

pub(crate) struct Image {
    number: u32,
    width: u32,
    height: u32,
    pixels: Vec<u32>,
    mapped: bool,
    pitch: u32,
    card: Option<(u16, u16, u16)>,
    surface: bool,
    glass: bool,
}

pub(crate) fn save(image: Image, session: u32) {
    let path = format!("/System/var/desktop-{}.png", image.number);
    let Some(data) = png_write::encode_png(image.width, image.height, &image.pixels) else {
        println!("DESKTOP_PNG failed encode");
        return;
    };
    if !disk::is_current(session) {
        println!("DESKTOP_PNG cancelled");
        return;
    }
    if fs::stat(&path, &mut [0; 7]) == 0 || fs::write_bytes(&path, &data).is_err() {
        println!("DESKTOP_PNG failed write {}", path);
        return;
    }
    // Check the exact snapshot on the disk worker. In direct mode it was
    // copied from the mapped canvas, before the driver's scanout transfer.
    let nonblack = image.pixels.iter().filter(|&&p| p & 0x00ff_ffff != 0).count();
    println!(
        "DESKTOP_RGB image={} mapped={} pitch={} nonblack={} total={}",
        image.number, image.mapped, image.pitch, nonblack, image.pixels.len()
    );
    if nonblack == 0 {
        println!("DESKTOP_PNG failed black {}", path);
        return;
    }
    let (bdf, vendor, device) = image.card.unwrap_or_default();
    println!(
        "DESKTOP_PNG saved {} {}x{} card={} bdf={:04x} pci={:04x}:{:04x} surface={} glass={}",
        path,
        image.width,
        image.height,
        image.card.is_some(),
        bdf,
        vendor,
        device,
        image.surface,
        image.glass
    );
}

impl Compositor {
    pub(crate) fn request_photo(&mut self) {
        self.photo.requested = true;
        self.photo.glass = false;
        self.damage_all();
    }

    pub(crate) fn finish_photo(&mut self, permitted: bool) {
        if !core::mem::take(&mut self.photo.requested) {
            return;
        }
        if !permitted {
            println!("DESKTOP_PNG cancelled");
            return;
        }
        let mut pixels = Vec::new();
        if pixels.try_reserve_exact(self.back_buffer.len()).is_err() {
            println!("DESKTOP_PNG failed allocation");
            return;
        }
        pixels.extend_from_slice(&self.back_buffer);
        let card = match self.gpu_scene.discovery.active() {
            Some(CompositionTarget::Card(id))
                if self
                    .gpu_scene
                    .device
                    .as_ref()
                    .is_some_and(|d| d.uses_vulkan()) =>
            {
                adapters::unpack(id)
            }
            _ => None,
        };
        let number = self.photo.sequence.saturating_add(1);
        let image = Image {
            number,
            width: self.fb_width,
            height: self.fb_height,
            pixels,
            mapped: self.back_buffer.direct() && self.back_buffer.as_ptr() == self.fb_ptr.cast_const(),
            pitch: self.fb_pitch,
            card,
            surface: card.is_some() && self.gpu_frame_us().is_some(),
            glass: card.is_some() && self.photo.glass,
        };
        if disk::queue_photo(image) {
            self.photo.sequence = number;
        } else {
            println!("DESKTOP_PNG busy or unavailable");
        }
    }
}
