//! A canvas that is drawn in pixels of the display. The game paints into a
//! picture of the same size and shows only the part that has changed.

use anyos_std::{vec, Vec};
use libanyui_client::{self as ui, Widget};
use libpixel::shape::{over, Surface};

pub struct Board {
    pub canvas: ui::Canvas,
    pub width: i32,
    pub height: i32,
    /// Percent, 100 to 300.
    pub scale: u32,
    pixels: Vec<u32>,
}

impl Board {
    /// Fills what the docked bars leave. Add it after them.
    pub fn new(parent: &ui::Container) -> Self {
        libfont_client::init();
        let canvas = ui::Canvas::new(100, 100);
        canvas.set_dock(ui::DOCK_FILL);
        canvas.set_interactive(true);
        parent.add(&canvas);
        Self { canvas, width: 0, height: 0, scale: 100, pixels: Vec::new() }
    }

    /// Take over the size of the window. True if it is a new one.
    pub fn fit(&mut self) -> bool {
        let scale = ui::theme::get_scale_factor().clamp(100, 300);
        let (w, h) = self.canvas.get_size();
        let size = (ui::dpi::edge(w as i32, scale), ui::dpi::edge(h as i32, scale));
        if size == (self.width, self.height) && scale == self.scale {
            return false;
        }
        // Without this the canvas has one pixel per unit and is stretched.
        if size.0 <= 0 || size.1 <= 0 || !self.canvas.set_pixel_size(size.0 as u32, size.1 as u32) {
            return false;
        }
        (self.width, self.height, self.scale) = (size.0, size.1, scale);
        self.pixels = vec![0; size.0 as usize * size.1 as usize];
        true
    }

    /// Pixels of the display for a length of the design.
    pub fn px(&self, length: i32) -> i32 {
        ui::dpi::edge(length, self.scale)
    }

    /// Where the pointer is, in pixels of the display.
    pub fn pointer(&self) -> (i32, i32) {
        let (x, y, _) = self.canvas.get_mouse();
        (self.px(x), self.px(y))
    }

    /// Paint inside `area` (left, top, right, bottom) and show it.
    pub fn paint(&mut self, area: [i32; 4], draw: impl FnOnce(&mut Surface)) {
        let area = [area[0].max(0), area[1].max(0), area[2].min(self.width), area[3].min(self.height)];
        if area[0] >= area[2] || area[1] >= area[3] {
            return;
        }
        let mut surface = Surface::new(&mut self.pixels, self.width);
        surface.clip = area;
        draw(&mut surface);
        let part = [area[0], area[1], area[2] - area[0], area[3] - area[1]].map(|n| n as u32);
        self.canvas.update_rect(&self.pixels, part);
    }

    pub fn whole(&self) -> [i32; 4] {
        [0, 0, self.width, self.height]
    }
}

pub const REGULAR: u32 = 0;
pub const BOLD: u32 = 1;

pub fn text_size(text: &str, font: u32, size: i32) -> (i32, i32) {
    let (w, h) = libfont_client::measure(font, size.clamp(1, 400) as u16, text);
    (w as i32, h as i32)
}

/// Text in one colour without coloured edges, so that it can also be turned.
pub fn text(surface: &mut Surface, x: i32, y: i32, color: u32, font: u32, size: i32, text: &str) {
    let (w, h) = text_size(text, font, size);
    let (w, h) = (w + 4, h + 4);
    let clip = surface.clip;
    if w > 4000 || h > 1000 || x + w < clip[0] || y + h < clip[1] || x > clip[2] || y > clip[3] {
        return;
    }
    let mut ink = vec![0xff00_0000u32; (w * h) as usize];
    libfont_client::draw_string_buf(ink.as_mut_ptr(), w as u32, h as u32, 1, 1, 0xffff_ffff, font, size.clamp(1, 400) as u16, text);
    for line in 0..h {
        for column in 0..w {
            let pixel = ink[(line * w + column) as usize];
            let part = ((pixel >> 16 & 255) + (pixel >> 8 & 255) + (pixel & 255)) / 3;
            let (px, py) = (x + column - 1, y + line - 1);
            if part > 0 && px >= clip[0] && py >= clip[1] && px < clip[2] && py < clip[3] {
                let at = (py * surface.width + px) as usize;
                surface.pixels[at] = over(surface.pixels[at], color, (part * 64 + 127) / 255);
            }
        }
    }
}

/// Text around the middle of a rectangle.
pub fn text_centered(surface: &mut Surface, area: [i32; 4], color: u32, font: u32, size: i32, shown: &str) {
    let (w, h) = text_size(shown, font, size);
    text(surface, area[0] + (area[2] - w) / 2, area[1] + (area[3] - h) / 2, color, font, size, shown);
}

/// Between two colours, `part` of 256.
pub fn mix(a: u32, b: u32, part: u32) -> u32 {
    let channel = |shift: u32| (((a >> shift & 255) * (256 - part) + (b >> shift & 255) * part) / 256) << shift;
    0xff00_0000 | channel(16) | channel(8) | channel(0)
}
