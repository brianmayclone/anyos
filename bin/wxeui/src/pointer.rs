//! Render a copied ARGB cursor over a top-level canvas. The backing buffer
//! stays pristine so moving the pointer cannot leave pixels in an app frame.
extern crate alloc;
use alloc::vec::Vec;
use libanyui_client::Canvas;

#[derive(Default)]
pub struct Pointer {
    image: Vec<u8>,
    shape: [u8; 4],
    position: Option<u32>,
    dirty: bool,
    saved: Vec<(usize, u32)>,
}

impl Pointer {
    pub fn replace(&mut self, metadata: u32, image: &[u8]) -> Option<()> {
        let [w, h, x, y] = metadata.to_le_bytes();
        if metadata != 0 && (w > 128 || h > 128 || x >= w || y >= h) {
            return None;
        }
        if image.len() != w as usize * h as usize * 4 {
            return None;
        }
        self.dirty = !self.image.is_empty() || !image.is_empty();
        self.shape = [w, h, x, y];
        self.image.clear();
        self.image.extend_from_slice(image);
        Some(())
    }

    pub fn present(&mut self, canvas: &Canvas, pixels: &mut [u32], width: u32,
                   position: Option<u32>, new_frame: Option<[u32; 4]>) {
        if let Some(area) = new_frame.filter(|_| self.image.is_empty() && !self.dirty) {
            self.position = position;
            canvas.update_rect(pixels, area);
            return;
        }
        if new_frame.is_none() && !self.dirty && (self.image.is_empty() || position == self.position) {
            return;
        }
        self.position = position;
        self.dirty = false;
        if let Some(pos) = position {
            let [w, _, hot_x, hot_y] = self.shape;
            let left = pos as i16 as i32 - hot_x as i32;
            let top = (pos >> 16) as i16 as i32 - hot_y as i32;
            for (i, rgba) in self.image.chunks_exact(4).enumerate() {
                let x = left + i as i32 % w as i32;
                let y = top + i as i32 / w as i32;
                if x < 0 || x >= width as i32 || y < 0 || rgba[3] == 0 {
                    continue;
                }
                let index = y as usize * width as usize + x as usize;
                let Some(pixel) = pixels.get_mut(index) else { continue };
                self.saved.push((index, *pixel));
                let alpha = rgba[3] as u32;
                let mut color = 0xff000000;
                for c in 0..3 {
                    let bg = (*pixel >> (c * 8)) & 255;
                    let fg = rgba[c] as u32;
                    color |= ((fg * alpha + bg * (255 - alpha) + 127) / 255) << (c * 8);
                }
                *pixel = color;
            }
        }
        canvas.copy_pixels_from(pixels);
        for (index, original) in self.saved.drain(..) {
            pixels[index] = original;
        }
    }
}
