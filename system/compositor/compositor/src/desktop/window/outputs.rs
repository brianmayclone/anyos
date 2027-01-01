//! Windows on several screens.

use crate::desktop::Desktop;
use crate::desktop::window::{EVENT_RESIZE, EVENT_WINDOW_MOVED, menubar_height, title_bar_height};

impl Desktop {
    /// Toggle window maximize/restore.
    /// Refresh the kernel-reported output set and reflow any windows
    /// that were on outputs which just disappeared.
    ///
    /// Called from the management thread on display events
    /// (HotplugChanged / LayoutApplied / PreferredModeChanged). For
    /// every window currently sitting on a vanished output we move
    /// it onto the primary, preserving its inset relative to its old
    /// output's top-left so the user finds it roughly where it was —
    /// just on a different physical screen. Same clamp/shrink rules
    /// as the manual "send to monitor" button path so a window from
    /// a 4K secondary that got unplugged still fits on the primary.
    pub(crate) fn refresh_outputs_and_reflow(&mut self) {
        let before: alloc::vec::Vec<u32> = self.compositor.outputs.iter().map(|o| o.id).collect();
        let vanished = self.compositor.refresh_outputs();
        if !self.compositor.outputs.iter().map(|o| o.id).eq(before) {
            // Every title bar offers the other displays as buttons.
            let ids: alloc::vec::Vec<u32> = self.windows.iter().map(|w| w.id).collect();
            for id in ids {
                self.render_window(id);
            }
        }
        if vanished.is_empty() {
            return;
        }
        // Snapshot the windows that need to move (by id) before
        // mutating, so the iteration doesn't see a Vec mid-edit.
        let mut targets: alloc::vec::Vec<u32> = alloc::vec::Vec::new();
        for w in &self.windows {
            // For a vanished output we know the old virtual_x /
            // virtual_y was somewhere in that output's old rect —
            // but we don't keep the old rects after refresh_outputs
            // removed them. Use a "any window outside the union of
            // current outputs" heuristic: those are the ones that
            // need rescuing.
            let cx = w.x + (w.content_width as i32 / 2);
            let cy = w.y;
            let on_an_output = self.compositor.outputs.iter().any(|o| {
                cx >= o.virtual_x
                    && cy >= o.virtual_y
                    && cx < o.virtual_x + o.fb_width as i32
                    && cy < o.virtual_y + o.fb_height as i32
            });
            if !on_an_output {
                targets.push(w.id);
            }
        }
        if targets.is_empty() {
            return;
        }
        let primary_id = self.compositor.outputs[0].id as u8;
        for win_id in targets {
            self.move_window_to_output(win_id, primary_id);
        }
        let _ = vanished;
    }

    /// Output ids that should appear as "send to monitor" buttons in
    /// the title bar of `window_id`. The window's current output is
    /// excluded; remaining outputs are returned in id order, capped to
    /// 8 entries (we only have rendering room for that many buttons).
    pub(crate) fn other_outputs_for_window(&self, window_id: u32) -> alloc::vec::Vec<u8> {
        let mut out: alloc::vec::Vec<u8> = alloc::vec::Vec::new();
        if self.compositor.outputs.len() < 2 {
            return out;
        }
        let win_idx = match self.windows.iter().position(|w| w.id == window_id) {
            Some(i) => i,
            None => return out,
        };
        let w = &self.windows[win_idx];
        // Use the same titlebar-centre heuristic the maximize path uses
        // so the "current output" matches what the user perceives.
        let cx = w.x + (w.content_width as i32 / 2);
        let cy = w.y;
        let current_id = self.compositor.output_at(cx, cy).id;
        for o in &self.compositor.outputs {
            if o.id == current_id {
                continue;
            }
            if out.len() >= 8 {
                break;
            }
            out.push(o.id as u8);
        }
        out
    }

    /// Move the window onto a different output, preserving its relative
    /// position inside the source output's rect when possible.
    /// Falls back to clamping into the target output's bounds when the
    /// translated rectangle would go off-screen on the new output (e.g.
    /// the source was a 4K monitor and the target is a 1280×800 panel).
    /// No-op when the window is already on the target output, or when
    /// the target id doesn't match any active output.
    pub(crate) fn move_window_to_output(&mut self, window_id: u32, target_output_id: u8) {
        // Resolve the target output rect.
        let target = match self
            .compositor
            .outputs
            .iter()
            .find(|o| o.id as u8 == target_output_id)
        {
            Some(o) => (o.virtual_x, o.virtual_y, o.fb_width, o.fb_height),
            None => return,
        };
        let (tx, ty, tw, th) = target;

        let win_idx = match self.windows.iter().position(|w| w.id == window_id) {
            Some(i) => i,
            None => return,
        };
        let win_x = self.windows[win_idx].x;
        let win_y = self.windows[win_idx].y;
        let cw = self.windows[win_idx].content_width as i32;
        let full_h = self.windows[win_idx].full_height() as i32;
        let layer_id = self.windows[win_idx].layer_id;

        // Source output (the one whose rect contains the titlebar centre).
        let cx = win_x + cw / 2;
        let cy = win_y;
        let (sx, sy, sw, sh) = {
            let so = self.compositor.output_at(cx, cy);
            (so.virtual_x, so.virtual_y, so.fb_width, so.fb_height)
        };
        if (sx, sy) == (tx, ty) {
            return; // already on target
        }

        // Local position inside the source output, then translate into
        // target output. Clamp so the window stays at least mostly
        // visible on the target if the target is smaller than the source.
        let local_x = win_x - sx;
        let local_y = win_y - sy;
        let mut new_x = tx + local_x;
        let mut new_y = ty + local_y;

        // Clamp X: keep the window's right edge inside target right edge
        // and the left edge non-negative-relative-to-target.
        let right_edge = tx + tw as i32;
        let bottom_edge = ty + th as i32;
        if new_x + cw > right_edge {
            new_x = right_edge - cw;
        }
        if new_x < tx {
            new_x = tx;
        }
        if new_y + full_h > bottom_edge {
            new_y = bottom_edge - full_h;
        }
        // Keep the title bar visible (don't move it under the menubar
        // on the primary; on secondaries there is no menubar so we
        // just clamp to the output top).
        let min_y = if tx == 0 && ty == 0 {
            menubar_height() as i32 + 1
        } else {
            ty
        };
        if new_y < min_y {
            new_y = min_y;
        }

        // If the window is wider/taller than the target output, shrink
        // it to fit (preserve content aspect approximately by capping
        // each dimension). This keeps the visible-after-move invariant
        // even on extreme size deltas.
        let mut new_cw = cw as u32;
        let mut new_ch = self.windows[win_idx].content_height;
        let max_w = tw;
        let max_h = th.saturating_sub(if tx == 0 && ty == 0 {
            menubar_height() + title_bar_height() + 1
        } else {
            title_bar_height()
        });
        let resized = new_cw > max_w || new_ch > max_h;
        if new_cw > max_w {
            new_cw = max_w;
        }
        if new_ch > max_h {
            new_ch = max_h;
        }

        // If the window was maximized, leave that state intact but
        // re-apply the maximize against the new output's bounds. The
        // simplest path is to drop the maximize flag; users can hit
        // the maximize button again on the new monitor if they want.
        if self.windows[win_idx].maximized {
            self.set_maximized(win_idx, false);
            self.windows[win_idx].saved_bounds = None;
        }

        self.windows[win_idx].x = new_x;
        self.windows[win_idx].y = new_y;
        self.windows[win_idx].content_width = new_cw;
        self.windows[win_idx].content_height = new_ch;

        let new_full_h = self.windows[win_idx].full_height();
        self.compositor.move_layer(layer_id, new_x, new_y);
        if resized {
            self.compositor.resize_layer(layer_id, new_cw, new_full_h);
            self.push_event(window_id, [EVENT_RESIZE, new_cw, new_ch, 0, 0]);
        }
        // Notify the app so libanyui can refresh its cached window-frame
        // position (otherwise Window::get_position keeps returning the
        // initial spawn coords forever after a cross-monitor move).
        self.push_event(
            window_id,
            [EVENT_WINDOW_MOVED, new_x as u32, new_y as u32, 0, 0],
        );
        self.render_window(window_id);
    }
}
