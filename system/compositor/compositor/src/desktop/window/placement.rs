//! Where windows lie: maximized, at an edge, tiled, minimized, and after the
//! screen or its scale changed.

use alloc::vec::Vec;

use crate::compositor::Rect;
use crate::desktop::Desktop;
use crate::desktop::resizing::self;
use crate::desktop::theme::*;
use crate::desktop::window::{
    EVENT_RESIZE, EVENT_WINDOW_MAXIMIZED, EVENT_WINDOW_MOVED, WIN_FLAG_BORDERLESS,
    WIN_FLAG_NOT_RESIZABLE, WIN_FLAG_NO_ACTIVATE, WIN_FLAG_SHADOW, WindowInfo, menubar_height,
    title_bar_height,
};

impl Desktop {
    /// The window's owner learns about the state before its new size.
    pub(crate) fn set_maximized(&mut self, idx: usize, maximized: bool) {
        let win = &mut self.windows[idx];
        if win.maximized != maximized {
            win.maximized = maximized;
            let id = win.id;
            self.push_event(id, [EVENT_WINDOW_MAXIMIZED, maximized as u32, 0, 0, 0]);
        }
        self.set_snapped(idx, false);
    }

    /// Draws nothing. The caller renders the window with its new corners.
    pub(crate) fn set_snapped(&mut self, idx: usize, snapped: bool) {
        let win = &mut self.windows[idx];
        win.snapped = snapped;
        let rounded = !win.is_borderless() && !win.maximized && !snapped;
        if let Some(layer) = self.compositor.get_layer_mut(win.layer_id) {
            if layer.rounded_frame != rounded {
                layer.rounded_frame = rounded;
                layer.shadow_cache = None;
            }
        }
    }

    /// A maximized or snapped window that is dragged away gets the size it had
    /// before. The pointer stays at the same part of the title bar. Returns
    /// the new horizontal distance of the pointer to the window.
    pub(crate) fn release_from_edge(&mut self, idx: usize, grip: i32) -> Option<i32> {
        let win = &self.windows[idx];
        if !win.maximized && !win.snapped {
            return None;
        }
        let (_, _, width, height) = win.saved_bounds?;
        let grip = (grip.max(0) as i64 * width as i64 / win.content_width.max(1) as i64) as i32;
        let (id, layer) = (win.id, win.layer_id);
        self.set_maximized(idx, false);
        let win = &mut self.windows[idx];
        win.saved_bounds = None;
        win.content_width = width;
        win.content_height = height;
        let full_h = win.full_height();
        self.compositor.resize_layer(layer, width, full_h);
        self.render_window(id);
        self.push_event(id, [EVENT_RESIZE, width, height, 0, 0]);
        self.compositor.damage_all();
        Some(grip)
    }

    pub(crate) fn toggle_maximize(&mut self, win_id: u32) {
        if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
            if self.windows[idx].maximized {
                if let Some((sx, sy, sw, sh)) = self.windows[idx].saved_bounds {
                    let layer_id = self.windows[idx].layer_id;
                    self.windows[idx].x = sx;
                    self.windows[idx].y = sy;
                    self.windows[idx].content_width = sw;
                    self.windows[idx].content_height = sh;
                    self.set_maximized(idx, false);

                    let full_h = self.windows[idx].full_height();
                    self.compositor.move_layer(layer_id, sx, sy);
                    self.compositor.resize_layer(layer_id, sw, full_h);
                    self.render_window(win_id);
                    self.push_event(win_id, [EVENT_RESIZE, sw, sh, 0, 0]);
                    self.push_event(win_id, [EVENT_WINDOW_MOVED, sx as u32, sy as u32, 0, 0]);
                }
            } else {
                let x = self.windows[idx].x;
                let y = self.windows[idx].y;
                let cw = self.windows[idx].content_width;
                let ch = self.windows[idx].content_height;
                // Half the screen is not the size to come back to.
                if !self.windows[idx].snapped || self.windows[idx].saved_bounds.is_none() {
                    self.windows[idx].saved_bounds = Some((x, y, cw, ch));
                }
                self.set_maximized(idx, true);

                self.fit_maximized(idx);
                // The corners change even if the size stays.
                self.render_window(win_id);
            }
        }
    }

    /// Give a maximized window the work area of the output it is on.
    pub(crate) fn fit_maximized(&mut self, idx: usize) {
        let (x, y, cw) = (self.windows[idx].x, self.windows[idx].y, self.windows[idx].content_width);
        // Multi-monitor: maximize on the output under the window's
        // titlebar centre (matching wlroots / Windows / macOS
        // semantics). For pure single-output setups output_at()
        // always returns the primary, so this collapses to the
        // legacy 0,0,screen_width,screen_height path.
        let titlebar_cx = x + (cw as i32 / 2);
        let titlebar_cy = y;
        let area = self.area_at(titlebar_cx, titlebar_cy);
        self.fit_window_to_area(idx, area);
    }

    /// Room for windows on the screen that shows this point.
    pub(crate) fn area_at(&self, x: i32, y: i32) -> Rect {
        let o = self.compositor.output_at(x, y);
        if o.virtual_x == 0 && o.virtual_y == 0 {
            self.work_area()
        } else {
            Rect::new(o.virtual_x, o.virtual_y, o.fb_width, o.fb_height)
        }
    }

    /// Keep client-owned SHM dimensions untouched until the client
    /// acknowledges the resize with a replacement backing store.
    fn fit_window_to_area(&mut self, idx: usize, area: Rect) {
        let win = &mut self.windows[idx];
        let (id, layer) = (win.id, win.layer_id);
        let bar = if win.is_borderless() { 0 } else { title_bar_height() };
        let height = area.height.saturating_sub(bar).max(1);
        let moved = (win.x, win.y) != (area.x, area.y);
        let resized = (win.content_width, win.content_height) != (area.width, height);
        if !moved && !resized {
            return;
        }
        win.x = area.x;
        win.y = area.y;
        win.content_width = area.width;
        win.content_height = height;
        if moved {
            self.compositor.move_layer(layer, area.x, area.y);
        }
        if resized {
            self.compositor.resize_layer(layer, area.width, win.full_height());
            self.push_event(id, [EVENT_RESIZE, area.width, height, 0, 0]);
        }
        if moved {
            self.push_event(id, [EVENT_WINDOW_MOVED, area.x as u32, area.y as u32, 0, 0]);
        }
        self.render_window(id);
    }

    /// Rescue normal windows that would become unreachable after switching
    /// to a smaller desktop. Never move a hidden app or another monitor's
    /// window onto the primary.
    pub(in crate::desktop) fn fit_after_shrink(&mut self, old_screen: Rect) {
        for idx in 0..self.windows.len() {
            let win = &self.windows[idx];
            if !win.maximized && win.minimized_at.is_none() {
                self.keep_on_screen(idx, old_screen);
            }
        }
    }

    fn keep_on_screen(&mut self, idx: usize, screen: Rect) {
        let win = &self.windows[idx];
        if win.is_borderless() || !screen.contains(win.x + (win.content_width / 2) as i32, win.y) {
            return;
        }
        let placed = crate::desktop::work_area::place(
            self.work_area(), (win.x, win.y), win.content_width, win.full_height(), win.is_resizable(),
        );
        if self.windows[idx].snapped {
            self.set_snapped(idx, false);
            self.render_window(self.windows[idx].id);
        }
        self.fit_window_to_area(idx, placed);
    }

    /// A question above all other windows. Banners and other surfaces that never
    /// take the focus place themselves.
    fn is_question(&self, idx: usize) -> bool {
        let win = &self.windows[idx];
        win.is_always_on_top()
            && !win.is_resizable()
            && win.flags & WIN_FLAG_NO_ACTIVATE == 0
            && !crate::desktop::work_area::parked(Rect::new(win.x, win.y, win.content_width, win.full_height()))
    }

    /// A frame or a shadow, unlike the Dock, the login and other surfaces.
    fn is_dialog(&self, idx: usize) -> bool {
        let win = &self.windows[idx];
        !win.is_resizable() && (!win.is_borderless() || win.flags & WIN_FLAG_SHADOW != 0)
    }

    fn move_dialog(&mut self, idx: usize, x: i32, y: i32) {
        let win = &mut self.windows[idx];
        (win.x, win.y) = (x, y);
        let (id, layer) = (win.id, win.layer_id);
        self.compositor.move_layer(layer, x, y);
        self.push_event(id, [EVENT_WINDOW_MOVED, x as u32, y as u32, 0, 0]);
    }

    fn center_dialog(&mut self, idx: usize) {
        let area = self.work_area();
        let win = &self.windows[idx];
        let (width, height) = (win.content_width as i32, win.full_height() as i32);
        self.move_dialog(idx, area.x + (area.width as i32 - width) / 2,
            area.y + (area.height as i32 - height).max(0) / 2);
    }

    /// Questions that opened just before a new resolution are in the middle of
    /// the old one.
    pub(in crate::desktop) fn center_questions(&mut self) {
        for idx in 0..self.windows.len() {
            if self.is_dialog(idx) && self.is_question(idx) {
                self.center_dialog(idx);
            }
        }
    }

    pub(in crate::desktop) fn fit_after_growth(&mut self, idx: usize, before: Rect) {
        if !self.is_dialog(idx) {
            return;
        }
        let win = &self.windows[idx];
        let (width, height) = (win.content_width, win.full_height());
        if let Some((x, y)) = crate::desktop::work_area::regrown(self.work_area(), before, width, height) {
            self.move_dialog(idx, x, y);
        }
    }

    /// Clients answer a new display scale with a new surface size. Without
    /// this a window would grow beyond the screen.
    pub(in crate::desktop) fn fit_after_scale(&mut self, idx: usize) {
        let elapsed = anyos_std::sys::uptime_ms().wrapping_sub(self.scale_changed_at);
        if self.scale_changed_at == 0 || elapsed > 3000 || self.windows[idx].fullscreen {
            return;
        }
        if self.windows[idx].maximized {
            self.fit_maximized(idx);
            return;
        }
        self.return_home(idx);
        // A dialog can open before its program knows the new scale.
        if !self.windows[idx].is_resizable()
            && (self.windows[idx].modal_owner != 0 || self.is_question(idx))
        {
            self.center_dialog(idx);
        }
        self.keep_on_screen(idx, Rect::new(0, 0, self.screen_width, self.screen_height));
        let win = &mut self.windows[idx];
        let now = win.content_rect();
        if let Some(home) = &mut win.home {
            home.fitted = now;
        }
    }

    /// Remember where the windows are before they follow a new scale.
    pub(in crate::desktop) fn remember_places(&mut self, scale: u32) {
        let screen = Rect::new(0, 0, self.screen_width, self.screen_height);
        for win in &mut self.windows {
            let stays = win.is_borderless() || !win.is_resizable() || win.maximized || win.snapped
                || win.fullscreen || !screen.contains(win.x + (win.content_width / 2) as i32, win.y);
            win.home = (!stays).then(|| crate::desktop::work_area::Home::before(win.home, win.content_rect(), scale));
        }
    }

    /// The program offers the size it has now, which may have been reduced for
    /// a larger scale. Only once, it may insist on another size.
    fn return_home(&mut self, idx: usize) {
        let win = &mut self.windows[idx];
        let Some(home) = win.home.as_mut().filter(|home| home.pending) else { return };
        home.pending = false;
        let at = home.at_scale(scale_factor());
        let bar = win.full_height() - win.content_height;
        let placed = crate::desktop::work_area::place(
            self.work_area(), (at.x, at.y), at.width, at.height + bar, true,
        );
        self.fit_window_to_area(idx, placed);
    }

    /// Tile all visible windows evenly across the desktop.
    pub(crate) fn tile_all_windows(&mut self) {
        // Collect IDs of visible, framed windows (not minimized, not borderless)
        // Borderless windows (dock, toolbar, notifications, overlays) are never rearranged.
        let mut visible_ids: Vec<u32> = Vec::new();
        for win in &self.windows {
            if win.x >= 0 && !win.is_borderless() {
                visible_ids.push(win.id);
            }
        }
        let count = visible_ids.len();
        if count == 0 {
            return;
        }

        let area = self.work_area();
        let (area_x, area_y, area_w, area_h) = (area.x, area.y, area.width, area.height);

        // Compute grid: cols x rows
        let cols = if count <= 1 {
            1u32
        } else if count <= 2 {
            2
        } else if count <= 4 {
            2
        } else if count <= 6 {
            3
        } else if count <= 9 {
            3
        } else {
            4
        };
        let rows = ((count as u32) + cols - 1) / cols;

        let cell_w = area_w / cols;
        let cell_h = area_h / rows;

        for (i, &win_id) in visible_ids.iter().enumerate() {
            let col = (i as u32) % cols;
            let row = (i as u32) / cols;

            let wx = area_x + (col * cell_w) as i32;
            let wy = area_y + (row * cell_h) as i32;

            if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                let borderless = self.windows[idx].is_borderless();
                let tb = if borderless { 0 } else { title_bar_height() };
                let (mut wx, mut wy) = (wx, wy);
                let (mut content_w, mut content_h) = (cell_w, cell_h.saturating_sub(tb));
                if !self.windows[idx].is_resizable() {
                    // A fixed size goes into the middle of its part.
                    content_w = self.windows[idx].content_width;
                    content_h = self.windows[idx].content_height;
                    wx += (cell_w.saturating_sub(content_w) / 2) as i32;
                    wy += (cell_h.saturating_sub(content_h + tb) / 2) as i32;
                }

                self.windows[idx].x = wx;
                self.windows[idx].y = wy;
                self.windows[idx].content_width = content_w;
                self.windows[idx].content_height = content_h;
                self.set_maximized(idx, false);
                self.windows[idx].saved_bounds = None;

                let layer_id = self.windows[idx].layer_id;
                let full_h = self.windows[idx].full_height();
                self.compositor.move_layer(layer_id, wx, wy);
                self.compositor.resize_layer(layer_id, content_w, full_h);
                // Re-render chrome and blit existing SHM content into new layer size
                self.render_window(win_id);
                // Notify app so it re-renders at the new size
                self.push_event(win_id, [EVENT_RESIZE, content_w, content_h, 0, 0]);
                self.push_event(win_id, [EVENT_WINDOW_MOVED, wx as u32, wy as u32, 0, 0]);
            }
        }
        // Mark entire screen dirty so old window positions are repainted
        self.compositor.damage_all();
    }

    /// Toggle "show desktop": minimize all windows, or restore them.
    pub(crate) fn toggle_show_desktop(&mut self) {
        // Check if any visible framed window exists
        let has_visible = self
            .windows
            .iter()
            .any(|w| w.x >= 0 && !w.is_borderless() && w.owner_tid != 0);

        if has_visible {
            // Minimize all visible framed windows
            let ids: Vec<u32> = self
                .windows
                .iter()
                .filter(|w| w.x >= 0 && !w.is_borderless() && w.owner_tid != 0)
                .map(|w| w.id)
                .collect();
            for id in ids {
                self.minimize_window(id);
            }
        } else {
            // Restore: un-minimize all windows that have saved bounds
            self.hidden_apps.clear();
            let ids: Vec<u32> = self
                .windows
                .iter()
                .filter(|w| w.minimized_at.is_some() && w.owner_tid != 0)
                .map(|w| w.id)
                .collect();
            for id in ids {
                if let Some(idx) = self.windows.iter().position(|w| w.id == id) {
                    if let Some((sx, sy)) = self.windows[idx].minimized_at {
                        self.restore_window(idx);
                        self.push_event(id, [EVENT_WINDOW_MOVED, sx as u32, sy as u32, 0, 0]);
                    }
                }
            }
            self.compositor.damage_all();
        }
    }

    /// Snap a window to the left or right half of the screen.
    /// `edge`: 0 = left, 1 = right, 2 = top (full width top half), 3 = bottom (full width bottom half).
    /// Windows of a fixed size stay where they were dropped.
    pub(crate) fn snap_window_to_half(&mut self, win_id: u32, edge: u32) {
        if let Some(idx) = self.windows.iter().position(|w| w.id == win_id && w.is_resizable()) {
            let area = self.work_area();
            let (area_x, area_y, area_w, area_h) = (area.x, area.y, area.width, area.height);

            // Save original bounds for restore
            let placed = self.windows[idx].maximized || self.windows[idx].snapped;
            if !placed || self.windows[idx].saved_bounds.is_none() {
                self.windows[idx].saved_bounds = Some((
                    self.windows[idx].x,
                    self.windows[idx].y,
                    self.windows[idx].content_width,
                    self.windows[idx].content_height,
                ));
            }

            let borderless = self.windows[idx].is_borderless();
            let tb = if borderless { 0 } else { title_bar_height() };

            let (wx, wy, cw, ch) = match edge {
                0 => (area_x, area_y, area_w / 2, area_h.saturating_sub(tb)), // left
                1 => (
                    area_x + (area_w / 2) as i32,
                    area_y,
                    area_w / 2,
                    area_h.saturating_sub(tb),
                ), // right
                2 => (area_x, area_y, area_w, (area_h / 2).saturating_sub(tb)), // top
                _ => (
                    area_x,
                    area_y + (area_h / 2) as i32,
                    area_w,
                    (area_h / 2).saturating_sub(tb),
                ), // bottom
            };

            self.windows[idx].x = wx;
            self.windows[idx].y = wy;
            self.windows[idx].content_width = cw;
            self.windows[idx].content_height = ch;
            self.set_maximized(idx, false);
            self.set_snapped(idx, true);

            let layer_id = self.windows[idx].layer_id;
            let full_h = self.windows[idx].full_height();
            self.compositor.move_layer(layer_id, wx, wy);
            self.compositor.resize_layer(layer_id, cw, full_h);
            // Re-render chrome and blit existing SHM content into new layer size
            self.render_window(win_id);
            // Notify app so it re-renders at the new size
            self.push_event(win_id, [EVENT_RESIZE, cw, ch, 0, 0]);
            self.push_event(win_id, [EVENT_WINDOW_MOVED, wx as u32, wy as u32, 0, 0]);
            // Mark entire screen dirty so old window position is repainted
            self.compositor.damage_all();
        }
    }

    /// The smallest size the mouse can give a window, with its title bar.
    pub(crate) fn least_size(&self, win: &WindowInfo) -> (u32, u32) {
        let area = self.work_area();
        let bar = win.full_height() - win.content_height;
        let least = |wanted, usual, room| resizing::least(scale(wanted), scale(usual), room);
        (
            least(win.least.0, resizing::LEAST.0, area.width),
            least(win.least.1, resizing::LEAST.1, area.height.saturating_sub(bar)) + bar,
        )
    }

    /// Minimize a window (move off-screen and save bounds for restore).
    pub(crate) fn minimize_window(&mut self, win_id: u32) {
        if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
            self.hide_window(idx);
            // Hiding a background window must preserve the current focus.
            if self.focused_window != Some(win_id) {
                return;
            }
            // Focus next visible window
            if let Some(next_id) = self.next_in_focus(win_id) {
                self.focus_window(next_id);
            }
        }
    }

    /// Publish the same rectangle we use for maximized windows. Insets
    /// stay in logical units across resolution changes and fit one shared
    /// word, so apps can query them without waiting for a compositor reply.
    pub(in crate::desktop) fn publish_work_area(&mut self) {
        let area = self.work_area();
        // Include the single device-pixel border even at 225–300% DPI.
        let top = (area.y as u32 * 100).div_ceil(scale_factor());
        anyos_std::display::publish_primary_insets(
            unscale(area.x) as u32,
            top,
            unscale(self.screen_width as i32 - area.right()) as u32,
            unscale(self.screen_height as i32 - area.bottom()) as u32,
        );
        // A maximized client follows live dock insets and DPI changes.
        // Leave saved_bounds intact for the subsequent Restore command.
        if self.fullscreen_window.is_none() {
            for idx in 0..self.windows.len() {
                let w = &self.windows[idx];
                if w.maximized && w.minimized_at.is_none()
                    && self.compositor.output_at(w.x, w.y).primary
                {
                    self.fit_window_to_area(idx, area);
                }
            }
        }
    }

    fn work_area(&self) -> Rect {
        let menu = self.menubar_reserved_height();
        let (edge, inset) = self
            .dock_area
            .filter(|(id, _, _)| self.windows.iter().any(|w| w.id == *id))
            .map_or((0, 0), |(_, edge, size)| (edge, scale(size)));
        crate::desktop::work_area::primary(self.screen_width, self.screen_height, menu, edge, inset)
    }

    /// Apply work-area limits to auto-placed, decorated windows. Explicitly
    /// placed windows (including hidden tools) retain their requested size.
    ///
    /// A window without a wish opens on the screen where its program is used.
    pub(crate) fn initial_window_bounds(
        &self,
        app_tid: u32,
        raw_x: u16,
        raw_y: u16,
        w: u32,
        h: u32,
        flags: u32,
    ) -> (i32, i32, Option<(u32, u32)>) {
        let decorated = flags & WIN_FLAG_BORDERLESS == 0;
        let centered = self.resolve_initial_window_position(raw_x, raw_y, w, h, decorated);
        // A dialog without a frame stays clear of the Dock like any other.
        let dialog = decorated || flags & WIN_FLAG_SHADOW != 0;
        if !dialog
            || raw_x != crate::ipc_protocol::CW_USEDEFAULT
            || raw_y != crate::ipc_protocol::CW_USEDEFAULT
        {
            return (centered.0, centered.1, None);
        }
        let resize = flags & WIN_FLAG_NOT_RESIZABLE == 0;
        let used = self.windows.iter()
            .find(|win| Some(win.id) == self.focused_window && win.owner_tid == app_tid)
            .map(|win| self.compositor.output_at(win.x + win.content_width as i32 / 2, win.y))
            .filter(|screen| !screen.primary);
        let (area, centered) = match used {
            Some(o) => {
                let middle = |start: i32, room: u32, size: u32| start + (room as i32 - size as i32) / 2;
                (
                    Rect::new(o.virtual_x, o.virtual_y, o.fb_width, o.fb_height),
                    (middle(o.virtual_x, o.fb_width, w), middle(o.virtual_y, o.fb_height, h)),
                )
            }
            None => (self.work_area(), centered),
        };
        let placed = crate::desktop::work_area::place(area, centered, w, h, resize);
        let size = (placed.width != w || placed.height != h).then_some((
            placed.width,
            placed.height.saturating_sub(if decorated { title_bar_height() } else { 0 }).max(1),
        ));
        (placed.x, placed.y, size)
    }

    /// Resolve the initial window position.
    /// Missing coordinates are centered on the usable desktop area per axis.
    pub(crate) fn resolve_initial_window_position(
        &self,
        raw_x: u16,
        raw_y: u16,
        win_w: u32,
        win_h: u32,
        clamp_explicit_y: bool,
    ) -> (i32, i32) {
        let min_y = menubar_height() as i32 + 1;
        let area_w = self.screen_width as i32;
        let area_h = (self.screen_height as i32 - min_y).max(0);

        let centered_x = ((area_w - win_w as i32) / 2).max(0);
        let centered_y = min_y + ((area_h - win_h as i32) / 2).max(0);

        let x = if raw_x == crate::ipc_protocol::CW_USEDEFAULT {
            centered_x
        } else {
            raw_x as i32
        };
        let y = if raw_y == crate::ipc_protocol::CW_USEDEFAULT {
            centered_y
        } else if clamp_explicit_y {
            (raw_y as i32).max(min_y)
        } else {
            raw_y as i32
        };

        (x, y)
    }
}
