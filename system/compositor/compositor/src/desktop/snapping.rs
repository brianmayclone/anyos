//! While a window is dragged to an edge, a pane shows the place it will get.
use super::motion::settle;
use super::snap_zones::{between, paint, place, zone, Reach, Zone};
use super::{theme, Desktop};
use crate::compositor::{corners, Rect};
use anyos_std::sys;

const GROW_MS: u32 = 170;

pub(super) struct Preview {
    layer: u32,
    zone: Zone,
    from: Rect,
    to: Rect,
    /// None once it has its final size
    start: Option<u32>,
}

impl Desktop {
    /// The zone in which the dragged window would land now.
    pub(crate) fn drop_zone(&self) -> Option<Zone> {
        let drag = self.dragging.as_ref().filter(|drag| drag.moved)?;
        let win = self.windows.iter().find(|w| w.id == drag.window_id)?;
        if !win.is_resizable() || win.maximized || win.snapped {
            return None;
        }
        let bounds = |o: &crate::compositor::Output| Rect::new(o.virtual_x, o.virtual_y, o.fb_width, o.fb_height);
        let screen = bounds(self.compositor.output_at(self.mouse_x, self.mouse_y));
        let others = self.compositor.outputs.iter().filter(|o| o.mirror_of.is_none())
            .map(bounds).filter(|o| (o.x, o.y) != (screen.x, screen.y));
        let reach = Reach { side: 20, top: theme::scale_i32(6), corner: theme::scale_i32(56) };
        let zone = zone(screen, others, (self.mouse_x, self.mouse_y), reach)?;
        (zone != Zone::Full || win.can_maximize()).then_some(zone)
    }

    /// Follow the pointer of a drag.
    pub(crate) fn preview_drop(&mut self) {
        let zone = self.drop_zone();
        if self.snap_preview.as_ref().map(|p| p.zone) == zone {
            return;
        }
        let shown = self.snap_preview.as_ref().and_then(|p| self.compositor.get_layer(p.layer)).map(|l| l.bounds());
        let Some(zone) = zone else { return self.dismiss_preview() };
        let Some(win) = self.dragging.as_ref()
            .and_then(|drag| self.windows.iter().find(|w| w.id == drag.window_id)) else { return };
        let window = win.layer_id;
        let whole = Rect::new(win.x, win.y, win.content_width, win.full_height());
        let gap = theme::scale_i32(6);
        let mut to = place(self.area_at(self.mouse_x, self.mouse_y), zone);
        to = Rect::new(to.x + gap, to.y + gap, to.width.saturating_sub(2 * gap as u32).max(1),
            to.height.saturating_sub(2 * gap as u32).max(1));
        let from = shown.unwrap_or(whole);
        let layer = match &self.snap_preview {
            Some(p) => p.layer,
            None => {
                let layer = self.compositor.add_layer(from.x, from.y, from.width, from.height, false);
                self.compositor.place_below(layer, window);
                layer
            }
        };
        let start = self.frame_budget.controls_enabled().then(sys::uptime_ms);
        self.snap_preview = Some(Preview { layer, zone, from, to, start });
        self.draw_preview(layer, if start.is_some() { from } else { to });
    }

    fn draw_preview(&mut self, layer: u32, at: Rect) {
        self.compositor.move_layer(layer, at.x, at.y);
        self.compositor.resize_layer(layer, at.width, at.height);
        // Quiet and visible on light and dark windows alike
        let (fill, line) = if theme::is_light() { (0x4D8A_94A6, 0xD9FF_FFFF) } else { (0x40C8_CCD4, 0xA6E4_E6EA) };
        let edge = theme::scale_i32(2).max(1) as u32;
        if let Some(pixels) = self.compositor.layer_pixels(layer) {
            paint(pixels, (at.width, at.height), corners::radius(), edge, fill, line);
        }
        self.compositor.mark_layer_dirty(layer);
        self.compositor.add_layer_damage(layer, at);
    }

    /// True while the pane still grows. Also ends it when the drag was
    /// cancelled, its window is gone or a question covers the screen.
    pub(super) fn step_preview(&mut self) -> bool {
        let Some(p) = &self.snap_preview else { return false };
        if self.approval.is_some() || self.drop_zone().is_none() {
            self.dismiss_preview();
            return true;
        }
        let Some(start) = p.start else { return false };
        let (layer, from, to) = (p.layer, p.from, p.to);
        let age = sys::uptime_ms().wrapping_sub(start);
        let done = age >= GROW_MS || !self.frame_budget.controls_enabled();
        self.draw_preview(layer, if done { to } else { between(from, to, settle(age as f32 / GROW_MS as f32)) });
        if let Some(p) = self.snap_preview.as_mut().filter(|_| done) {
            p.start = None;
        }
        !done
    }

    pub(crate) fn dismiss_preview(&mut self) {
        if let Some(p) = self.snap_preview.take() {
            self.fade_out_layer(p.layer);
        }
    }

    /// Without a fade, for a screen that changes as a whole.
    pub(super) fn drop_preview(&mut self) {
        if let Some(p) = self.snap_preview.take() {
            self.compositor.remove_layer(p.layer);
        }
    }

    /// The dragged window was released. True if it has a new place.
    pub(crate) fn drop_at_edge(&mut self, win_id: u32) -> bool {
        let zone = self.drop_zone();
        self.dismiss_preview();
        match zone {
            Some(Zone::Full) => {
                let Some(idx) = self.windows.iter().position(|w| w.id == win_id) else { return false };
                // The screen of the preview, not the one with most of the window
                self.maximize_in(idx, self.area_at(self.mouse_x, self.mouse_y));
            }
            Some(zone) => self.snap_window(win_id, zone),
            None => return false,
        }
        true
    }
}
