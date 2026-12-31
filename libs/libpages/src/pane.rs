//! A scrolled area with one canvas that always covers just what is seen.
//! Pages of any number and size need no more memory than the window.
use libanyui_client as ui;
use ui::Widget;

/// Width of the scroll bars.
const BAR: u32 = 12;

pub struct Pane {
    pub scroll: ui::ScrollView,
    pub extent: ui::View,
    pub canvas: ui::Canvas,
    /// Size of everything, and of the part that is seen, in points of the window.
    pub all: (u32, u32),
    pub seen: (u32, u32),
    place: (i32, i32),
    /// Percent of the display.
    scale: u32,
}

impl Pane {
    pub fn new() -> Self {
        let scroll = ui::ScrollView::new();
        let extent = ui::View::new();
        extent.set_position(0, 0);
        extent.set_size(10, 10);
        scroll.add(&extent);
        let canvas = ui::Canvas::new(10, 10);
        canvas.set_position(0, 0);
        canvas.set_interactive(true);
        extent.add(&canvas);
        Pane { scroll, extent, canvas, all: (0, 0), seen: (0, 0), place: (-1, -1), scale: 0 }
    }
    /// The room for pages of any height, next to a scroll bar.
    pub fn room(&self) -> (u32, u32) {
        let (w, h) = self.scroll.get_size();
        (w.saturating_sub(BAR), h)
    }
    /// Follows the window and the scroll bars. Says whether the canvas is another one.
    pub fn follow(&mut self, content: (u32, u32)) -> bool {
        let (w, h) = self.scroll.get_size();
        let (mut bars, mut seen) = ((false, false), (w, h));
        for _ in 0..3 {
            seen = (w.saturating_sub(if bars.1 { BAR } else { 0 }), h.saturating_sub(if bars.0 { BAR } else { 0 }));
            bars = (content.0 > seen.0, content.1 > seen.1);
        }
        let all = (content.0.max(seen.0), content.1.max(seen.1));
        let scale = ui::theme::get_scale_factor().max(100);
        let other = seen != self.seen || scale != self.scale;
        if all != self.all {
            self.all = all;
            self.extent.set_size(all.0, all.1);
        }
        if other {
            self.seen = seen;
            self.scale = scale;
            self.canvas.set_size(seen.0, seen.1);
            // Sharp on a fine display too.
            self.canvas.set_pixel_size(seen.0 * scale / 100, seen.1 * scale / 100);
        }
        self.stick() || other
    }
    /// Keeps the canvas in the part that is seen.
    pub fn stick(&mut self) -> bool {
        let (x, y) = self.offset();
        let moved = (x, y) != self.place;
        if moved {
            self.place = (x, y);
            self.canvas.set_position(x, y);
        }
        moved
    }
    pub fn offset(&self) -> (i32, i32) {
        let (x, y) = self.scroll.scroll_offsets();
        (x.clamp(0, (self.all.0 - self.seen.0) as i32), y.clamp(0, (self.all.1 - self.seen.1) as i32))
    }
    pub fn scroll_to(&mut self, x: i32, y: i32) {
        let x = x.clamp(0, (self.all.0 - self.seen.0) as i32);
        let y = y.clamp(0, (self.all.1 - self.seen.1) as i32);
        self.scroll.set_scroll_offsets(x, y);
        self.stick();
    }
    /// Pixels of the canvas.
    pub fn pixels(&self) -> (usize, usize) {
        (self.canvas.get_stride() as usize, self.canvas.get_height() as usize)
    }
}
