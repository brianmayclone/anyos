//! Device-pixel backing for the desktop's raw status panels.
//!
//! Keep the layout, font measurements and hit targets in logical units.
//! Each window owns the scale used to allocate its buffer, even if a mode
//! change arrives between an input event and the next paint.

use core::marker::PhantomData;
use core::ops::Deref;
use libcompositor_client::{TrayClient, WindowHandle};
use librender_client::Surface as Raster;

#[path = "../../../../libs/libanyui/src/dpi.rs"]
mod dpi;

/// Status icons are drawn for a slot of 16 logical pixels, but with three times
/// the resolution. The menu bar reduces them to the scale of the display.
pub const ICON_SCALE: u32 = 300;
pub type Icon = [u32; 48 * 48];

/// The 16 pixel version of a status icon, for notifications.
#[allow(dead_code)]
pub fn small_icon(icon: &Icon) -> [u32; 256] {
    core::array::from_fn(|i| {
        let (x, y) = (i % 16 * 3, i / 16 * 3);
        let mut sum = [0u32; 4];
        for p in (0..9).map(|n| icon[(y + n / 3) * 48 + x + n % 3]) {
            let alpha = p >> 24;
            for (part, shift) in sum.iter_mut().zip([16, 8, 0]) {
                *part += (p >> shift & 255) * alpha;
            }
            sum[3] += alpha;
        }
        if sum[3] == 0 {
            return 0;
        }
        let [r, g, b] = [sum[0], sum[1], sum[2]].map(|c| c / sum[3]);
        sum[3] / 9 << 24 | r << 16 | g << 8 | b
    })
}

/// Borderless, fixed size, above normal windows, shadow, no title drag,
/// click-through outside the rounded panel.
const FLAGS: u32 = 0x01 | 0x02 | 0x04 | 0x40 | 0x100 | 0x800;

pub struct Popup {
    window: WindowHandle,
    scale: u32,
    /// Scale of the display when the window was made
    display: u32,
    pub width: u32,
    pub height: u32,
}

impl Deref for Popup {
    type Target = WindowHandle;
    fn deref(&self) -> &WindowHandle {
        &self.window
    }
}

impl Popup {
    pub fn open(client: &TrayClient, width: u32, height: u32) -> Option<Self> {
        let screen = client.screen_size();
        let preferred = anyos_std::display::primary_scale_percent();
        let w = dpi::logical_size(screen.0, preferred);
        let h = dpi::logical_size(screen.1, preferred);
        let (_, _, free_w, free_h) =
            anyos_std::display::primary_work_area(w, h).unwrap_or((0, 25, w, h.saturating_sub(25)));
        // A long device list can exceed a small high-DPI work area. Fit it
        // as a unit, keeping native-size text as the lower bound.
        let scale = preferred
            .min(free_w.saturating_sub(16) * preferred / width)
            .min(free_h.saturating_sub(6) * preferred / height)
            .max(100);
        let px_w = dpi::scale_size(width, scale);
        let px_h = dpi::scale_size(height, scale);
        let (x, y) = anyos_std::display::tray_popup_origin(screen, px_w);
        let window = client.create_window(x, y, px_w, px_h, FLAGS)?;
        Some(Self {
            window,
            scale,
            display: preferred,
            width,
            height,
        })
    }

    /// After a change of the display scale, opens the window again in its new
    /// size and place. `true` if it has to be drawn.
    pub fn rescale(&mut self, client: &TrayClient) -> bool {
        if anyos_std::display::primary_scale_percent() == self.display {
            return false;
        }
        let Some(new) = Self::open(client, self.width, self.height) else {
            return false;
        };
        let old = core::mem::replace(self, new);
        client.destroy_window(&old);
        true
    }

    pub fn logical(&self, coordinate: u32) -> i32 {
        dpi::pixel(coordinate as i32, self.scale)
    }

    pub fn canvas(&self) -> Surface<'_> {
        let w = &self.window;
        Surface {
            pixels: unsafe { Raster::from_raw(w.surface(), w.width, w.height) },
            scale: self.scale,
            owner: PhantomData,
        }
    }

    /// The empty panel that all menus share
    pub fn panel(&self, light: bool) -> Surface<'_> {
        let (bg, edge) = if light { (0xfff4f4f7, 0xffdadbe0) } else { (0xff292a2e, 0xff494a50) };
        let mut s = self.canvas();
        s.fill(0);
        s.fill_rounded_rect_aa(0, 0, self.width, self.height, 14, edge);
        s.fill_rounded_rect_aa(1, 1, self.width - 2, self.height - 2, 13, bg);
        s
    }
}

pub struct Surface<'a> {
    pixels: Raster,
    scale: u32,
    owner: PhantomData<&'a [u32]>,
}

// Each panel uses a different subset of the drawing primitives.
#[allow(dead_code)]
impl<'a> Surface<'a> {
    pub fn icon(data: &'a mut Icon) -> Self {
        Self {
            pixels: unsafe { Raster::from_raw(data.as_mut_ptr(), 48, 48) },
            scale: ICON_SCALE,
            owner: PhantomData,
        }
    }

    /// The part from this height on, with its own origin
    pub fn below(&self, y: i32) -> Surface<'_> {
        let p = &self.pixels;
        let y = (self.px(y).max(0) as u32).min(p.height);
        let start = unsafe { p.pixels.add((y * p.width) as usize) };
        Surface {
            pixels: unsafe { Raster::from_raw(start, p.width, p.height - y) },
            scale: self.scale,
            owner: PhantomData,
        }
    }

    fn px(&self, x: i32) -> i32 {
        dpi::edge(x, self.scale)
    }

    fn font_size(&self, size: u16) -> u16 {
        dpi::scale_size(size as u32, self.scale) as u16
    }

    pub fn text_width(&self, font: u32, size: u16, text: &str) -> u32 {
        let (w, _) = libfont_client::measure(font, self.font_size(size), text);
        dpi::logical_size(w, self.scale)
    }

    pub fn line_height(&self, font: u32, size: u16) -> i32 {
        let h = libfont_client::line_height(font, self.font_size(size));
        dpi::logical_size(h as u32, self.scale) as i32
    }

    pub fn text(&self, x: i32, y: i32, color: u32, font: u32, size: u16, text: &str) {
        let p = &self.pixels;
        libfont_client::draw_string_buf(
            p.pixels,
            p.width,
            p.height,
            self.px(x),
            self.px(y),
            color,
            font,
            self.font_size(size),
            text,
        );
    }

    pub fn fill(&mut self, color: u32) {
        self.pixels.fill(color);
    }

    pub fn put_pixel(&mut self, x: i32, y: i32, color: u32) {
        self.fill_rect(x, y, 1, 1, color);
    }

    /// Fill a shape with smooth edges at the resolution of the display.
    /// `inside` gets positions from (x, y) in sixteenths of a logical pixel,
    /// and is asked up to `reach` logical pixels around that point.
    pub fn shape(&mut self, x: i32, y: i32, reach: i32, c: u32, inside: impl Fn(i32, i32) -> bool) {
        const SAMPLES: i32 = 6;
        let scale = self.scale as i32;
        // Sample positions in sixteenths of a logical pixel
        let at = |p: i32, i: i32, origin: i32| {
            ((p * 2 * SAMPLES + 2 * i + 1) * 800 / (SAMPLES * scale)) - origin * 16
        };
        for py in self.px(y - reach)..=self.px(y + reach) {
            for px in self.px(x - reach)..=self.px(x + reach) {
                let mut hits = 0;
                for sy in 0..SAMPLES {
                    for sx in 0..SAMPLES {
                        hits += inside(at(px, sx, x), at(py, sy, y)) as u32;
                    }
                }
                if hits != 0 {
                    let all = (SAMPLES * SAMPLES) as u32;
                    let alpha = ((c >> 24) * hits + all / 2) / all;
                    self.pixels.put_pixel(px, py, alpha << 24 | c & 0xff_ffff);
                }
            }
        }
    }

    fn rect(&self, x: i32, y: i32, w: u32, h: u32) -> (i32, i32, u32, u32) {
        let (x, w) = dpi::span(x, w, self.scale);
        let (y, h) = dpi::span(y, h, self.scale);
        (x, y, w, h)
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, w: u32, h: u32, color: u32) {
        let (x, y, w, h) = self.rect(x, y, w, h);
        self.pixels.fill_rect(x, y, w, h, color);
    }

    pub fn fill_rounded_rect_aa(&mut self, x: i32, y: i32, w: u32, h: u32, r: i32, c: u32) {
        let (x, y, w, h) = self.rect(x, y, w, h);
        self.pixels.fill_rounded_rect_aa(x, y, w, h, self.px(r), c);
    }

    pub fn draw_rounded_rect_aa(&mut self, x: i32, y: i32, w: u32, h: u32, r: i32, c: u32) {
        let (x, y, w, h) = self.rect(x, y, w, h);
        self.pixels.draw_rounded_rect_aa(x, y, w, h, self.px(r), c);
    }

    pub fn fill_circle_aa(&mut self, x: i32, y: i32, r: i32, c: u32) {
        self.pixels
            .fill_circle_aa(self.px(x), self.px(y), self.px(r), c);
    }

    pub fn draw_circle_aa(&mut self, x: i32, y: i32, r: i32, c: u32) {
        self.pixels
            .draw_circle_aa(self.px(x), self.px(y), self.px(r), c);
    }
}
