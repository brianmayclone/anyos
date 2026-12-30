//! Input handling — mouse, keyboard, scroll, drag, and resize interaction.

use crate::compositor::Rect;
use crate::keys::{
    encode_scancode, KEY_DELETE, KEY_DOWN, KEY_ENTER, KEY_ESCAPE, KEY_F1, KEY_F10, KEY_F11,
    KEY_F12, KEY_F2, KEY_F3, KEY_F4, KEY_F5, KEY_F6, KEY_F7, KEY_F8, KEY_F9, KEY_LEFT,
    KEY_LEFT_SUPER, KEY_RIGHT, KEY_RIGHT_SUPER, KEY_TAB, KEY_UP, KEY_VOLUME_DOWN, KEY_VOLUME_MUTE,
    KEY_VOLUME_UP,
};
use crate::menu::MenuBarHit;

use super::cursors::CursorShape;
use super::theme::*;
use super::window::*;
use super::Desktop;

// ── Input Constants ────────────────────────────────────────────────────────

const INPUT_KEY_DOWN: u32 = 1;
const INPUT_KEY_UP: u32 = 2;
const INPUT_MOUSE_MOVE: u32 = 3;
const INPUT_MOUSE_BUTTON: u32 = 4;
const INPUT_MOUSE_SCROLL: u32 = 5;
const INPUT_MOUSE_MOVE_ABSOLUTE: u32 = 6;
const INPUT_POWER: u32 = 7;

/// Map a hardware-pixel mouse coordinate (origin top-left of the panel
/// in its native landscape orientation) into the compositor's logical
/// coordinate space (post-rotation). `logical_w` / `logical_h` are the
/// output's logical extents — the values stored on `Output.fb_width` /
/// `fb_height` *after* `refresh_outputs` swaps them for portrait modes.
///
/// Inverse of the transform used by `copy_rotated_to_fb` so a click on
/// any pixel hits the same window the user sees there.
fn rotate_hw_to_logical(
    hw_x: i32,
    hw_y: i32,
    logical_w: u32,
    logical_h: u32,
    rotation: u8,
) -> (i32, i32) {
    let lw = logical_w as i32;
    let lh = logical_h as i32;
    match rotation & 0b11 {
        0 => (hw_x, hw_y),
        // 90° CCW: logical = (hw_y, lh - 1 - hw_x). The hw grid is
        // (lh × lw) — width and height swapped relative to logical.
        1 => (hw_y, (lh - 1).saturating_sub(hw_x)),
        // 180°: simple flip on both axes; hw grid is (lw × lh).
        2 => ((lw - 1).saturating_sub(hw_x), (lh - 1).saturating_sub(hw_y)),
        // 270° CCW: logical = (lw - 1 - hw_y, hw_x). The hw grid is
        // (lh × lw) again.
        3 => ((lw - 1).saturating_sub(hw_y), hw_x),
        _ => (hw_x, hw_y),
    }
}

// ── Desktop Input Methods ──────────────────────────────────────────────────

impl Desktop {
    fn move_desktop_cursor(&mut self) {
        // Update HW cursor position
        // Multi-monitor HW cursor routing: locate the output whose
        // virtual rect currently contains the cursor, send a per-
        // scanout MOVE_CURSOR with the local coordinates, and hide /
        // show the cursor on the others as needed. Single-output
        // setups skip the routing and go through the legacy path.
        if self.compositor.outputs.len() >= 2 {
            // Find the output the cursor is on. output_at falls back
            // to the primary if the cursor is in a gap, which is
            // what we want.
            let (target_id, lx, ly) = {
                let o = self.compositor.output_at(self.mouse_x, self.mouse_y);
                let lx = (self.mouse_x - o.virtual_x).max(0);
                let ly = (self.mouse_y - o.virtual_y).max(0);
                (o.id, lx, ly)
            };
            // If the cursor crossed an output boundary since the
            // last move, position the cursor on the new output BEFORE
            // making it visible there — virtio-gpu's show_cursor uses
            // the driver's last-known cursor (x, y), which still
            // points to the previous output's coordinate space and
            // typically lands off-screen on a smaller secondary
            // output. Move first, hide-old + show-new second.
            let prev = self.last_cursor_output.replace(target_id);
            if prev != Some(target_id) {
                anyos_std::println!(
                    "[cursor] output transition: {} -> {} virt=({},{}) local=({},{})",
                    match prev {
                        Some(p) => alloc::format!("M{}", p),
                        None => alloc::string::String::from("(initial)"),
                    },
                    target_id,
                    self.mouse_x,
                    self.mouse_y,
                    lx,
                    ly
                );
                self.compositor.move_hw_cursor_on_output(target_id, lx, ly);
                if let Some(p) = prev {
                    if p != target_id {
                        self.compositor.set_hw_cursor_visible_on_output(p, false);
                    }
                }
                self.compositor
                    .set_hw_cursor_visible_on_output(target_id, true);
            } else {
                self.compositor.move_hw_cursor_on_output(target_id, lx, ly);
            }
        } else {
            // Single-output: legacy path. Clamp inside the primary's
            // bounds so the HW cursor never lands on a garbage offscreen
            // address.
            let pw = self.compositor.width() as i32;
            let ph = self.compositor.height() as i32;
            let hw_x = self.mouse_x.clamp(0, pw - 1);
            let hw_y = self.mouse_y.clamp(0, ph - 1);
            self.compositor.move_hw_cursor(hw_x, hw_y);
        }
    }

    fn pointer_locked_window(&self) -> Option<u32> {
        if self.approval.is_some() || self.locked() || self.current_cursor != CursorShape::Hidden {
            return None;
        }
        if let Some(fs_win_id) = self.fullscreen_window {
            return Some(fs_win_id);
        }
        self.focused_window
    }

    fn topmost_hit_in_group<F>(
        &self,
        mx: i32,
        my: i32,
        ipc_only: bool,
        predicate: F,
    ) -> Option<(u32, HitTest)>
    where
        F: Fn(&WindowInfo) -> bool,
    {
        for win in self.windows.iter().rev() {
            if win.minimized_at.is_some() || !self.in_fullscreen(win.id) {
                continue;
            }
            if (ipc_only && win.owner_tid == 0) || !self.window_allowed(win.owner_tid) {
                continue;
            }
            if !predicate(win) || win.embedded.is_some_and(|e| !e.input || !e.clip.contains(mx, my)) {
                continue;
            }
            let hit = win.hit_test(mx, my);
            if hit == HitTest::None {
                continue;
            }
            if hit == HitTest::TitleBar && (!win.commands.is_empty() || self.compositor.outputs.len() >= 2) {
                let x = mx - win.x;
                let y = my - win.y;
                let outputs = self.other_outputs_for_window(win.id);
                if (monitor_btn_y()..monitor_btn_y() + monitor_btn_h() as i32).contains(&y) {
                    for (slot, &target) in outputs.iter().enumerate() {
                        let bx = monitor_btn_x_at(win.content_width, slot as u32);
                        if (bx..bx + monitor_btn_w() as i32).contains(&x) {
                            return Some((win.id, HitTest::MonitorButton(target)));
                        }
                    }
                }
                if let Some(slot) = win.command_strip(outputs.len()).hit(x) {
                    return Some((win.id, HitTest::TitleAction(win.commands[slot].action.id)));
                }
            }
            return Some((win.id, hit));
        }
        None
    }

    pub(crate) fn topmost_window_hit(
        &self,
        mx: i32,
        my: i32,
        ipc_only: bool,
    ) -> Option<(u32, HitTest)> {
        self.topmost_hit_in_group(mx, my, ipc_only, |w| w.is_always_on_top())
            .or_else(|| {
                self.topmost_hit_in_group(mx, my, ipc_only, |w| !w.is_always_on_top())
            })
    }

    pub(super) fn cancel_title_action(&mut self, win: u32) {
        if self.action_hover.is_some_and(|(id, _)| id == win) {
            self.action_hover = None;
        }
        if self.action_press.is_some_and(|(id, _)| id == win) {
            // Still swallow the matching release, even if the command has gone.
            self.action_press = Some((win, 0));
        }
    }

    fn hover_action(&mut self, hit: Option<(u32, HitTest)>) {
        let next = match hit {
            Some((win, HitTest::TitleAction(command))) => Some((win, command)),
            _ => None,
        };
        let old = core::mem::replace(&mut self.action_hover, next);
        if old == next { return; }
        if let Some((id, _)) = old { self.render_titlebar(id); }
        if let Some((id, _)) = next {
            if old.map(|t| t.0) != Some(id) { self.render_titlebar(id); }
        }
    }

    /// Process a batch of raw input events. Returns true if a compose is needed.
    pub fn process_input(&mut self, events: &[[u32; 5]], count: usize) -> bool {
        let mut needs_compose = false;
        let mut cursor_moved = false;
        let mut last_dx: i32 = 0;
        let mut last_dy: i32 = 0;
        let mut absolute_move = false;
        // True when the absolute event already carries virtual-desktop
        // coords (per-output virtio-input). Skips the legacy
        // delta-derivation fallback that exists for vmmouse-scoped
        // events on multi-monitor.
        let mut absolute_translated = false;
        let mut abs_x: i32 = 0;
        let mut abs_y: i32 = 0;

        if events[..count].iter().any(|e| e[0] != INPUT_POWER) && self.note_input() {
            return true;
        }

        // Batch mouse moves — only process the final position
        for i in 0..count {
            let evt = events[i];
            match evt[0] {
                INPUT_MOUSE_MOVE => {
                    let dx = evt[1] as i32;
                    let dy = evt[2] as i32;
                    if absolute_move {
                        absolute_move = false;
                        last_dx = 0;
                        last_dy = 0;
                    }
                    last_dx = last_dx.saturating_add(dx);
                    last_dy = last_dy.saturating_add(dy);
                    cursor_moved = true;
                }
                INPUT_MOUSE_MOVE_ABSOLUTE => {
                    let raw_x = evt[1] as i32;
                    let raw_y = evt[2] as i32;
                    // arg3 = producing output id (multi-monitor), or
                    // 0xFF for legacy paths (vmmouse / VMMDev). When
                    // a per-output virtio-input device produced the
                    // event, raw_x/raw_y are in that output's local
                    // pixel coords — translate to virtual desktop
                    // coords via the output's virtual_x/y. Translated
                    // events are "real" absolute and bypass the
                    // multi-monitor delta-derivation safety net in
                    // apply_mouse_move_absolute.
                    let oid = evt[4] as u8;
                    if oid != 0xFF {
                        if let Some(o) = self.compositor.outputs.iter().find(|o| o.id as u8 == oid)
                        {
                            // raw_x/raw_y arrive in the panel's hardware
                            // (landscape) grid; the compositor's logical
                            // coord space is post-rotation. Map hw → logical
                            // before translating to virtual desktop.
                            let (lx, ly) = rotate_hw_to_logical(
                                raw_x,
                                raw_y,
                                o.fb_width,
                                o.fb_height,
                                o.rotation,
                            );
                            abs_x = o.virtual_x + lx;
                            abs_y = o.virtual_y + ly;
                        } else {
                            abs_x = raw_x;
                            abs_y = raw_y;
                        }
                        absolute_translated = true;
                    } else {
                        // vmmouse / VMMDev reports against scanout 0's
                        // hw pixel grid. Apply the same rotation transform
                        // for the primary output before downstream code
                        // treats this as a logical-coordinate position.
                        let (lx, ly) = if let Some(o) = self.compositor.outputs.first() {
                            rotate_hw_to_logical(raw_x, raw_y, o.fb_width, o.fb_height, o.rotation)
                        } else {
                            (raw_x, raw_y)
                        };
                        abs_x = lx;
                        abs_y = ly;
                        absolute_translated = false;
                    }
                    absolute_move = true;
                    cursor_moved = true;
                    last_dx = 0;
                    last_dy = 0;
                }
                INPUT_MOUSE_BUTTON | INPUT_MOUSE_SCROLL => {
                    if cursor_moved {
                        if absolute_move {
                            if absolute_translated {
                                // Coords are already in virtual desktop
                                // — skip the delta-derivation that the
                                // legacy multi-monitor branch does.
                                self.apply_mouse_move_absolute_virtual(abs_x, abs_y);
                            } else {
                                self.apply_mouse_move_absolute(abs_x, abs_y);
                            }
                            absolute_move = false;
                            absolute_translated = false;
                        } else {
                            self.apply_relative_move(last_dx, last_dy);
                        }
                        last_dx = 0;
                        last_dy = 0;
                        cursor_moved = false;
                        needs_compose = true;
                    }
                    if evt[0] == INPUT_MOUSE_SCROLL {
                        if self.approval.is_some() {
                            self.approval_scroll(evt[1] as i32);
                        } else {
                            self.handle_scroll(evt[1] as i32);
                        }
                        continue;
                    }
                    let dx = evt[3] as i32;
                    let dy = evt[4] as i32;
                    if dx != 0 || dy != 0 {
                        self.apply_relative_move(dx, dy);
                    }
                    let buttons = if crate::config::left_handed_enabled() {
                        (evt[1] & !3) | ((evt[1] & 1) << 1) | ((evt[1] & 2) >> 1)
                    } else {
                        evt[1]
                    };
                    let down = evt[2] != 0;
                    if self.approval.is_some() {
                        if down && buttons & 1 != 0 { self.approval_input(None); }
                    } else {
                        self.handle_mouse_button(buttons, down);
                    }
                    needs_compose = true;
                }
                INPUT_KEY_DOWN => {
                    if self.approval.is_some() {
                        self.approval_input(Some((evt[1], evt[2])));
                    } else {
                        self.handle_key(evt[1], evt[2], evt[3], true);
                    }
                }
                INPUT_KEY_UP => {
                    if self.approval.is_none() { self.handle_key(evt[1], evt[2], evt[3], false); }
                }
                INPUT_POWER => {
                    self.power_event(evt[1], evt[2]);
                    needs_compose = true;
                }
                _ => {}
            }
        }

        // Apply any remaining batched mouse move
        if cursor_moved {
            if absolute_move {
                if absolute_translated {
                    self.apply_mouse_move_absolute_virtual(abs_x, abs_y);
                } else {
                    self.apply_mouse_move_absolute(abs_x, abs_y);
                }
            } else {
                self.apply_relative_move(last_dx, last_dy);
            }
            needs_compose = true;
        }

        needs_compose
    }

    fn apply_relative_move(&mut self, dx: i32, dy: i32) {
        let speed = crate::config::pointer_speed_percent() as i64;
        if speed == 100 || self.pointer_locked_window().is_some() {
            self.mouse_remainder = [0; 2];
            return self.apply_mouse_move(dx, dy);
        }
        let scale = |delta: i32, remainder: &mut i32| {
            let scaled = delta as i64 * speed + *remainder as i64;
            *remainder = (scaled % 100) as i32;
            (scaled / 100).clamp(i32::MIN as i64, i32::MAX as i64) as i32
        };
        let dx = scale(dx, &mut self.mouse_remainder[0]);
        let dy = scale(dy, &mut self.mouse_remainder[1]);
        self.apply_mouse_move(dx, dy);
    }

    pub(crate) fn apply_mouse_move(&mut self, dx: i32, dy: i32) {
        // Pointer lock: when the focused app hides the cursor, skip clamping,
        // HW cursor movement, drag/resize/hover logic and forward raw deltas.
        if let Some(lock_win_id) = self.pointer_locked_window() {
            // Keep the desktop cursor parked. Deliver signed physical motion
            // independently of the content origin, DPI and hover target.
            self.push_event(lock_win_id, [
                EVENT_MOUSE_MOVE, dx as u32, dy as u32, crate::ipc_protocol::POINTER_LOCKED, 0,
            ]);
            return;
        }

        // Multi-monitor cursor clamping. The cursor lives in virtual desktop
        // coordinates; outputs ≥ 1 sit to the right of the primary, so the
        // legal x range is the bounding box of all output rects, not just
        // the primary's screen_width. y is clamped to the union as well.
        // For pure single-output setups virtual_desktop_bounds() returns
        // (0, 0, screen_width, screen_height) so the behaviour is identical.
        let (vmin_x, vmin_y, vmax_x, vmax_y) = self.compositor.virtual_desktop_bounds();
        let new_x = self.mouse_x.saturating_add(dx).clamp(vmin_x, vmax_x - 1);
        let new_y = self.mouse_y.saturating_add(dy).clamp(vmin_y, vmax_y - 1);
        self.mouse_x = new_x;

        // Per-output Y-clamp: with mismatched output sizes the
        // bounding-box clamp leaves a dead band where no output is
        // visible. Once we know which output the cursor is heading to
        // (by its X), clamp Y to that output's Y range so the cursor
        // never falls into a gap. This implements the standard "edge
        // crossing" feel: dragging horizontally between a tall and a
        // short output makes the cursor hop to the destination's
        // visible Y range instead of disappearing into the gap.
        if self.compositor.outputs.len() >= 2 {
            let target = self
                .compositor
                .outputs
                .iter()
                .find(|o| new_x >= o.virtual_x && new_x < o.virtual_x + o.fb_width as i32);
            self.mouse_y = if let Some(o) = target {
                new_y.clamp(o.virtual_y, o.virtual_y + o.fb_height as i32 - 1)
            } else {
                new_y
            };
        } else {
            self.mouse_y = new_y;
        }
        self.compositor.glass.pointer = (self.mouse_x, self.mouse_y);

        if self.approval.is_some() {
            self.move_desktop_cursor();
            self.set_cursor_shape(CursorShape::Arrow);
            return;
        }

        // Handle window drag — clamp Y so windows can never go under the menubar.
        let min_drag_y = self.menubar_reserved_height() as i32;
        self.drag_from_edge();
        if let Some(ref mut drag) = self.dragging {
            let win_id = drag.window_id;
            let new_x = self.mouse_x - drag.offset_x;
            let new_y = (self.mouse_y - drag.offset_y).max(min_drag_y);
            let movable = |w: &WindowInfo| w.id == win_id && !w.maximized && !w.snapped;
            if let Some(idx) = self.windows.iter().position(movable) {
                drag.moved = true;
                let layer_id = self.windows[idx].layer_id;
                self.windows[idx].x = new_x;
                self.windows[idx].y = new_y;
                self.compositor.move_layer(layer_id, new_x, new_y);
            }
        }

        // Handle resize (show outline)
        if let Some(ref resize) = self.resizing {
            let rdx = self.mouse_x - resize.start_mouse_x;
            let rdy = self.mouse_y - resize.start_mouse_y;
            let (ox, oy, ow, oh) = compute_resize(resize, rdx, rdy);
            let old_outline = self.compositor.resize_outline;
            self.compositor.resize_outline = Some(Rect::new(ox, oy, ow, oh));
            if let Some(old) = old_outline {
                self.compositor.add_damage(old.expand(2));
            }
            self.compositor
                .add_damage(Rect::new(ox, oy, ow, oh).expand(2));
        }

        // Update dropdown hover state and menu-slide
        if self.menu_bar.is_dropdown_open() && self.menubar_effective_visible() {
            if self.menu_bar.system_menu_open {
                // System menu hover update
                self.menu_bar.update_hover(self.mouse_x, self.mouse_y, &mut self.compositor);
                // Slide from system menu to app menus
                if self.mouse_y < menubar_height() as i32 {
                    if let MenuBarHit::MenuTitle { menu_idx } =
                        self.menu_bar.hit_test_menubar(self.mouse_x, self.mouse_y)
                    {
                        let owner_wid = self.menu_bar.active_window_id.unwrap_or(0);
                        self.menu_bar
                            .close_dropdown_with_compositor(&mut self.compositor);
                        self.menu_bar
                            .open_menu(menu_idx, owner_wid, &mut self.compositor);
                        self.draw_menubar();
                        self.compositor.add_damage(Rect::new(
                            0,
                            0,
                            self.screen_width,
                            menubar_height() + 1,
                        ));
                    }
                }
            } else {
                // App menu hover update
                self.menu_bar.update_hover(self.mouse_x, self.mouse_y, &mut self.compositor);
                // Slide between app menus or to system menu
                if self.mouse_y < menubar_height() as i32 {
                    match self.menu_bar.hit_test_menubar(self.mouse_x, self.mouse_y) {
                        MenuBarHit::SystemMenu => {
                            self.menu_bar
                                .close_dropdown_with_compositor(&mut self.compositor);
                            self.menu_bar.open_system_menu(&mut self.compositor);
                            self.draw_menubar();
                            self.compositor.add_damage(Rect::new(
                                0,
                                0,
                                self.screen_width,
                                menubar_height() + 1,
                            ));
                        }
                        MenuBarHit::MenuTitle { menu_idx } => {
                            let current_idx =
                                self.menu_bar.open_dropdown.as_ref().map(|d| d.menu_idx);
                            if current_idx != Some(menu_idx) {
                                let owner_wid = self.menu_bar.active_window_id.unwrap_or(0);
                                self.menu_bar
                                    .close_dropdown_with_compositor(&mut self.compositor);
                                self.menu_bar
                                    .open_menu(menu_idx, owner_wid, &mut self.compositor);
                                self.draw_menubar();
                                self.compositor.add_damage(Rect::new(
                                    0,
                                    0,
                                    self.screen_width,
                                    menubar_height() + 1,
                                ));
                            }
                        }
                        _ => {}
                    }
                }
            }
        }

        self.move_desktop_cursor();

        // Update cursor shape
        if self.dragging.is_some() {
            self.set_cursor_shape(CursorShape::Move);
        } else if self.resizing.is_some() {
            // Keep current resize cursor
        } else {
            let mx = self.mouse_x;
            let my = self.mouse_y;
            let hit = self.topmost_window_hit(mx, my, false);
            self.hover_action(hit);
            self.hover_caption(Self::caption_hit(hit));
            // Honour an app-requested cursor override while the pointer is
            // still on the focused window's content area. This lets an app
            // keep e.g. the Move cursor during its own drag operation
            // without us snapping it back to Arrow on the next motion event.
            let app_override = self.app_cursor.filter(|_| {
                matches!(
                    hit,
                    Some((win_id, HitTest::Content))
                        if Some(win_id) == self.focused_window
                )
            });
            let shape = app_override.unwrap_or_else(|| match hit {
                Some((_, h)) => self.cursor_for_hit(h),
                None => CursorShape::Arrow,
            });
            self.set_cursor_shape(shape);
        }

        // A system caption press owns the pointer through release.
        if self.btn_pressed.is_some() {
            return;
        }

        // Cross-window drag: route DRAG_OVER / DRAG_ENTER / DRAG_LEAVE.
        // While a global drag is active we suppress regular MOUSE_MOVE
        // forwarding; the target window receives motion via EVT_DRAG_OVER
        // and the source learns about target changes via EVT_DRAG_FEEDBACK.
        if self.global_drag.is_some() {
            self.drag_update_target(self.mouse_x, self.mouse_y);
            return;
        }

        // Forward mouse move to topmost IPC window under cursor
        if self.dragging.is_none() && self.resizing.is_none() {
            let next = self.topmost_window_hit(self.mouse_x, self.mouse_y, true).map(|(id,_)| id);
            if next != self.last_motion_window {
                // Disarm hover without disclosing pointer positions in other windows.
                if let Some(old) = self.last_motion_window {
                    self.push_event(old, [EVENT_MOUSE_MOVE, u32::MAX, u32::MAX, 0, 0]);
                }
                self.last_motion_window = next;
            }
            if let Some(win_id) = next {
                if let Some(win) = self.windows.iter().find(|w| w.id == win_id) {
                    let lx = self.mouse_x - win.x;
                    let mut ly = self.mouse_y - win.y;
                    if !win.is_borderless() {
                        ly -= title_bar_height() as i32;
                    }
                    self.push_event(win.id, [EVENT_MOUSE_MOVE, lx as u32, ly as u32, 0, 0]);
                }
            }
        }
    }

    /// Multi-monitor absolute event whose `(x, y)` are already in
    /// virtual-desktop coordinates (translated by the kernel-side
    /// per-output virtio-input path). Bypasses the delta-derivation
    /// safety net that exists for legacy vmmouse-scoped absolute
    /// events. Just clamps to the virtual desktop bounds and sets
    /// the cursor straight to the requested point.
    fn apply_mouse_move_absolute_virtual(&mut self, x: i32, y: i32) {
        let (vmin_x, vmin_y, vmax_x, vmax_y) = self.compositor.virtual_desktop_bounds();
        let target_x = x.clamp(vmin_x, vmax_x - 1);
        let target_y = y.clamp(vmin_y, vmax_y - 1);
        if self.pointer_locked_window().is_some() {
            self.locked_absolute(target_x, target_y);
            return;
        }
        self.last_absolute_mouse_x = Some(target_x);
        self.last_absolute_mouse_y = Some(target_y);
        let dx = target_x - self.mouse_x;
        let dy = target_y - self.mouse_y;
        if dx != 0 || dy != 0 {
            // Re-enter the relative path so window-drag / resize /
            // hover state stays consistent — same approach the legacy
            // absolute path uses on single-output.
            self.apply_mouse_move(dx, dy);
        }
    }

    fn locked_absolute(&mut self, x: i32, y: i32) {
        let prev_x = self.last_absolute_mouse_x.replace(x);
        let prev_y = self.last_absolute_mouse_y.replace(y);
        if let (Some(px), Some(py)) = (prev_x, prev_y) {
            if x != px || y != py {
                self.apply_mouse_move(x - px, y - py);
            }
        }
    }

    /// Apply an absolute mouse position (from VMMDev / vmmouse).
    ///
    /// vmmouse reports coords scoped to scanout 0's pixel grid. On
    /// multi-monitor we use direct placement only while the cursor is
    /// on output 0; once it crosses onto a secondary output (via PS/2
    /// relative motion through virtual_desktop_bounds) we ignore
    /// vmmouse events that would snap it back. The user can then
    /// freely interact with the secondary output via PS/2 and return
    /// to output 0 by pushing the cursor back across the boundary.
    fn apply_mouse_move_absolute(&mut self, x: i32, y: i32) {
        let (vmin_x, _vmin_y, vmax_x, _vmax_y) = self.compositor.virtual_desktop_bounds();
        let target_x = x.clamp(vmin_x, vmax_x - 1);
        let (_vmin_x2, vmin_y, _vmax_x2, vmax_y) = self.compositor.virtual_desktop_bounds();
        let target_y = y.clamp(vmin_y, vmax_y - 1);

        // Multi-monitor edge guard: if the cursor is currently sitting
        // on a non-primary output (by virtual_x), suppress STALE
        // vmmouse events that would yank it back into output 0's
        // region. "Stale" = same absolute coords as the last sample
        // — this is what QEMU emits while the host pointer is outside
        // the primary SDL window. Fresh vmmouse events (abs coords
        // changed) DO get applied even when they target output 0,
        // because the user is actively moving in the primary window
        // and that's the signal that they want to come back.
        //
        // Without this distinction, the user got stuck on output 1
        // forever: any motion in the primary window would have been
        // treated as a "snap back" attempt and ignored, leaving the
        // cursor on the secondary output even when the user wanted
        // it on the primary.
        if self.compositor.outputs.len() >= 2 {
            let primary_w = self
                .compositor
                .outputs
                .first()
                .map(|o| o.fb_width as i32)
                .unwrap_or(0);
            let cursor_on_primary = self.mouse_x < primary_w;
            let target_on_primary = target_x < primary_w;
            let stale = self.last_absolute_mouse_x == Some(target_x)
                && self.last_absolute_mouse_y == Some(target_y);
            if !cursor_on_primary && target_on_primary && stale {
                return;
            }
        }

        if self.pointer_locked_window().is_some() {
            self.locked_absolute(target_x, target_y);
            return;
        }

        self.last_absolute_mouse_x = Some(target_x);
        self.last_absolute_mouse_y = Some(target_y);

        let dx = target_x - self.mouse_x;
        let dy = target_y - self.mouse_y;
        if dx == 0 && dy == 0 {
            return;
        }
        self.apply_mouse_move(dx, dy);
    }

    fn caption_hit(hit: Option<(u32, HitTest)>) -> Option<(u32, u8)> {
        let (id, part) = hit?;
        Some((id, match part {
            HitTest::CloseButton => 0,
            HitTest::MinButton => 1,
            HitTest::MaxButton => 2,
            _ => return None,
        }))
    }

    fn hover_caption(&mut self, next: Option<(u32, u8)>) {
        let old = self.btn_hover;
        if old == next { return; }
        self.btn_hover = next;
        let now = anyos_std::sys::uptime();
        for (wid, btn) in [old, next].into_iter().flatten() {
            let aid = button_anim_id(wid, btn);
            let entering = next == Some((wid, btn));
            if self.frame_budget.controls_enabled() && self.btn_pressed.is_none() {
                let to = if entering { 1000 } else { 0 };
                let from = self.btn_anims.value_or(aid, now, 1000 - to);
                self.btn_anims.start(aid, from, to, if entering { 84 } else { 112 },
                    anyos_std::anim::Easing::EaseOut);
            } else {
                self.btn_anims.remove(aid);
            }
            self.render_titlebar(wid);
        }
    }

    /// Tick active animations. Returns true if any animation was active.
    pub fn tick_animations(&mut self) -> bool {
        let now = anyos_std::sys::uptime();

        // Always tick overlays (independent of button animations)
        let hud_active = self.volume_hud.tick(&mut self.compositor);

        if self.btn_anims.len() == 0 {
            return hud_active;
        }
        // Paint the final sample too, including unfocused windows.
        for idx in 0..self.windows.len() {
            let wid = self.windows[idx].id;
            if (0..3).any(|btn| self.btn_anims.value(button_anim_id(wid, btn), now).is_some()) {
                self.render_titlebar(wid);
            }
        }
        self.btn_anims.remove_done(now);
        true
    }

    pub(crate) fn handle_mouse_button(&mut self, buttons: u32, down: bool) {
        let previous_buttons = self.mouse_buttons;

        if let Some(id) = self.pointer_locked_window() {
            let changed = if down { buttons & !previous_buttons } else { previous_buttons & !buttons };
            self.mouse_buttons = buttons;
            if changed != 0 {
                if let Some(win) = self.windows.iter().find(|w| w.id == id) {
                    let event = if down { EVENT_MOUSE_DOWN } else { EVENT_MOUSE_UP };
                    let flags = changed | (self.current_modifiers << 8) | crate::ipc_protocol::POINTER_LOCKED;
                    self.push_event(id, [event, win.content_width / 2, win.content_height / 2, flags, 0]);
                }
            }
            return;
        }

        if down {
            if buttons == previous_buttons || (buttons & !previous_buttons) == 0 {
                return;
            }
            self.mouse_buttons = buttons;

            // Check if clicking within the shortcut overlay
            if self.shortcut_overlay_visible {
                let is_inside = self.is_point_in_shortcut_overlay(self.mouse_x, self.mouse_y);
                let newly_pressed = buttons & !previous_buttons;
                let right_click = (newly_pressed & 2) != 0;
                if is_inside {
                    // Right-click on an occupied card cycles the window
                    // to the next output (multi-monitor convenience).
                    // Stays inside the overlay so the user can chain the
                    // gesture for cards on still-other monitors.
                    if right_click {
                        if let Some(slot) =
                            self.hit_test_shortcut_overlay(self.mouse_x, self.mouse_y)
                        {
                            let win_id = self.fkey_slots[slot];
                            if win_id != 0 && self.compositor.outputs.len() >= 2 {
                                let others = self.other_outputs_for_window(win_id);
                                if let Some(&first_other) = others.first() {
                                    self.move_window_to_output(win_id, first_other);
                                    self.render_shortcut_overlay();
                                    self.compositor.damage_all();
                                }
                            }
                            return;
                        }
                    }
                    // Check close button (X) first
                    if let Some(slot) =
                        self.hit_test_shortcut_overlay_close(self.mouse_x, self.mouse_y)
                    {
                        let win_id = self.fkey_slots[slot];
                        if win_id != 0 {
                            // Send close event to the window
                            self.push_event(win_id, [EVENT_WINDOW_CLOSE, 0, 0, 0, 0]);
                        }
                        // Re-render overlay after a short delay (window will be removed by app)
                        // For now, just re-render — the slot will update on next open
                        return;
                    }
                    if let Some(slot) = self.hit_test_shortcut_overlay(self.mouse_x, self.mouse_y) {
                        // Clicked on a slot card — focus that window
                        let win_id = self.fkey_slots[slot];
                        self.close_shortcut_overlay();
                        if win_id != 0 {
                            // Un-minimize if needed
                            if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                                self.restore_window(idx);
                            }
                            self.focus_window(win_id);
                        }
                    }
                    // Clicked inside overlay but not on a card — absorb click
                    return;
                } else {
                    // Clicked outside overlay — close it
                    self.close_shortcut_overlay();
                    return;
                }
            }

            // Check if clicking within open dropdown
            if self.menu_bar.is_dropdown_open() && self.menubar_effective_visible() {
                if self.menu_bar.is_in_dropdown(self.mouse_x, self.mouse_y) {
                    if self.menu_bar.is_on_submenu(self.mouse_x, self.mouse_y) {
                        return;
                    }
                    if self.menu_bar.system_menu_open {
                        // System menu dropdown click
                        if let Some(item_id) = self
                            .menu_bar
                            .hit_test_dropdown(self.mouse_x, self.mouse_y)
                        {
                            self.handle_system_menu_action(item_id);
                        }
                    } else if let Some(item_id) =
                        self.menu_bar.hit_test_dropdown(self.mouse_x, self.mouse_y)
                    {
                        // App menu dropdown click
                        if let Some(win_id) = self.menu_bar.active_window_id {
                            match item_id {
                                crate::menu::APP_MENU_QUIT => {
                                    self.push_event(win_id, [EVENT_WINDOW_CLOSE, 0, 0, 0, 0]);
                                }
                                crate::menu::APP_MENU_HIDE => {
                                    if let Some(idx) =
                                        self.windows.iter().position(|w| w.id == win_id)
                                    {
                                        self.hide_window(idx);
                                    }
                                    let next = self
                                        .windows
                                        .iter()
                                        .rev()
                                        .find(|w| w.id != win_id && w.x >= 0)
                                        .map(|w| w.id);
                                    if let Some(nid) = next {
                                        self.focus_window(nid);
                                    }
                                }
                                _ => {
                                    let menu_idx = self
                                        .menu_bar
                                        .open_dropdown
                                        .as_ref()
                                        .map(|d| d.menu_idx as u32)
                                        .unwrap_or(0);
                                    self.push_event(
                                        win_id,
                                        [EVENT_MENU_ITEM, menu_idx, item_id, 0, 0],
                                    );
                                }
                            }
                        }
                    }
                    self.menu_bar
                        .close_dropdown_with_compositor(&mut self.compositor);
                    self.draw_menubar();
                    self.compositor.add_damage(Rect::new(
                        0,
                        0,
                        self.screen_width,
                        menubar_height() + 1,
                    ));
                    return;
                }

                if self.menubar_effective_visible() && self.mouse_y < menubar_height() as i32 {
                    self.handle_menubar_click(buttons & !previous_buttons & 2 != 0);
                    return;
                }
                self.menu_bar
                    .close_dropdown_with_compositor(&mut self.compositor);
                self.draw_menubar();
                self.compositor.add_damage(Rect::new(
                    0,
                    0,
                    self.screen_width,
                    menubar_height() + 1,
                ));
            }

            // Check menubar click (skip in fullscreen — menubar is hidden)
            if self.menubar_effective_visible() && self.mouse_y < menubar_height() as i32 {
                self.handle_menubar_click(buttons & !previous_buttons & 2 != 0);
                return;
            }

            // Check window hits
            let mx = self.mouse_x;
            let my = self.mouse_y;

            if let Some((win_id, hit_test)) = self.topmost_window_hit(mx, my, false) {
                // If the clicked window has a modal child, block the click and
                // redirect focus to the modal child instead.
                if self.blocked_by_dialog(win_id) {
                    // focus_window will walk the chain to the topmost modal
                    self.focus_window(win_id);
                    return;
                }

                // Popup menus must receive the complete click without
                // blurring their owner before the release can be delivered.
                if self.focused_window != Some(win_id)
                    && !self.windows.iter().any(|w| {
                        w.id == win_id && w.flags & WIN_FLAG_NO_FOCUS_ON_CLICK != 0
                    })
                {
                    self.focus_window(win_id);
                }

                match hit_test {
                    HitTest::CloseButton | HitTest::MinButton | HitTest::MaxButton => {
                        if previous_buttons == 0 && buttons == 1 {
                            self.btn_pressed = Self::caption_hit(Some((win_id, hit_test)));
                            self.hover_caption(self.btn_pressed);
                            self.render_titlebar(win_id);
                        }
                    }
                    HitTest::TitleBar => {
                        let now = anyos_std::sys::uptime_ms();
                        let near = crate::desktop::theme::scale_i32(4);
                        let twice = self.last_title == win_id
                            && now.wrapping_sub(self.last_click_time) < 400
                            && (mx - self.last_click_x).abs() <= near
                            && (my - self.last_click_y).abs() <= near;
                        // A third click starts over.
                        self.last_title = if twice { 0 } else { win_id };
                        self.last_click_time = now;
                        self.last_click_x = mx;
                        self.last_click_y = my;
                        if twice && self.windows.iter().any(|w| {
                            w.id == win_id && w.is_resizable()
                                && w.flags & (WIN_FLAG_NO_MAXIMIZE | WIN_FLAG_NO_MOVE) == 0
                        }) {
                            self.toggle_maximize(win_id);
                            return;
                        }
                        if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                            if self.windows[idx].flags & WIN_FLAG_NO_MOVE != 0 {
                                // Not movable
                            } else {
                                self.dragging = Some(DragState {
                                    window_id: win_id,
                                    offset_x: mx - self.windows[idx].x,
                                    offset_y: my - self.windows[idx].y,
                                    moved: false,
                                });
                            }
                        }
                    }
                    HitTest::TitleAction(command) => {
                        if previous_buttons == 0 && buttons == 1 {
                            self.action_press = Some((win_id, command));
                            self.hover_action(Some((win_id, hit_test)));
                            self.render_titlebar(win_id);
                        }
                    }
                    HitTest::ShortcutButton => {
                        self.toggle_shortcut_overlay();
                    }
                    HitTest::MonitorButton(target_id) => {
                        // Multi-monitor "send window to monitor N" button.
                        // Move the window to the target output, preserving
                        // the position-relative-to-source-output where it
                        // fits and clamping into the target rect otherwise.
                        self.move_window_to_output(win_id, target_id);
                    }
                    HitTest::Content => {
                        if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                            let lx = mx - self.windows[idx].x;
                            let ly = my - self.windows[idx].y;
                            let mut content_ly = ly;
                            if !self.windows[idx].is_borderless() {
                                content_ly -= title_bar_height() as i32;
                            }
                            // Remember which window owns the in-progress
                            // press. Subsequent MOUSE_UP gets routed back
                            // here instead of to the (possibly newly
                            // focused) window — so click handlers that
                            // open dialogs don't strand the source widget
                            // with a stale pressed_button.
                            self.mouse_down_capture = Some(win_id);
                            self.push_event(
                                win_id,
                                [
                                    EVENT_MOUSE_DOWN,
                                    lx as u32,
                                    content_ly as u32,
                                    buttons | (self.current_modifiers << 8),
                                    0,
                                ],
                            );
                        }
                    }
                    ht if is_resize_edge(ht) => {
                        if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                            if self.windows[idx].is_resizable() {
                                let least = self.least_size(&self.windows[idx]);
                                self.resizing = Some(ResizeState {
                                    least,
                                    window_id: win_id,
                                    start_mouse_x: mx,
                                    start_mouse_y: my,
                                    start_x: self.windows[idx].x,
                                    start_y: self.windows[idx].y,
                                    start_w: self.windows[idx].content_width,
                                    start_h: self.windows[idx].full_height(),
                                    edge: ht,
                                });
                            }
                        }
                    }
                    _ => {}
                }
            } else {
                // Clicked on empty desktop — defocus window
                if let Some(old_id) = self.focused_window {
                    self.blur(old_id, None);
                    self.focused_window = None;
                    self.set_popup_parent(None);
                    self.app_cursor = None;
                    self.compositor.set_focused_layer(None);
                    self.emit_focus_changed(0, 0);
                }
            }
        } else {
            // Mouse up
            if previous_buttons == buttons || previous_buttons == 0 {
                return;
            }
            let released_buttons = previous_buttons & !buttons;
            if released_buttons == 0 {
                self.mouse_buttons = buttons;
                return;
            }
            self.mouse_buttons = buttons;

            if released_buttons & 1 != 0 {
                if let Some((id, action)) = self.action_press.take() {
                    let hit = self.topmost_window_hit(self.mouse_x, self.mouse_y, false);
                    self.render_titlebar(id);
                    if action != 0 && hit == Some((id, HitTest::TitleAction(action)))
                        && self.focused_window == Some(id)
                        && !self.blocked_by_dialog(id)
                    {
                        if let Some(win) = self.windows.iter().find(|w| w.id == id) {
                            if win.commands.iter().any(|b| b.action.id == action && b.action.is_enabled()) {
                                self.push_event(id, [EVENT_TITLE_ACTION, action, win.command_generation, 0, 0]);
                            }
                        }
                    }
                    return;
                }
            }

            if released_buttons & 1 != 0 {
                if let Some((wid, btn)) = self.btn_pressed.take() {
                    let hit = self.topmost_window_hit(self.mouse_x, self.mouse_y, false);
                    self.hover_caption(Self::caption_hit(hit));
                    self.render_titlebar(wid);
                    if self.btn_hover == Some((wid, btn))
                        && !self.blocked_by_dialog(wid)
                    {
                        self.hover_caption(None);
                        match btn {
                            0 => self.push_event(wid, [EVENT_WINDOW_CLOSE, 0, 0, 0, 0]),
                            1 => self.minimize_window(wid),
                            _ => self.toggle_maximize(wid),
                        }
                    }
                    return;
                }
            }

            // End drag, with edge snapping
            if let Some(ref drag) = self.dragging {
                let win_id = drag.window_id;
                // Edge snapping: snap to half-screen when dragged to screen edge.
                // Only activate if the mouse actually moved during the drag —
                // otherwise a simple click on the title bar near a screen edge
                // would trigger an unwanted snap (e.g. after "Fenster anordnen").
                if drag.moved {
                    let snap_margin = 20i32;
                    let mx = self.mouse_x;
                    let sw = self.screen_width as i32;
                    if mx <= snap_margin {
                        self.snap_window_to_half(win_id, 0); // left half
                    } else if mx >= sw - snap_margin - 1 {
                        self.snap_window_to_half(win_id, 1); // right half
                    }
                    // Notify the app of the final window-frame position so
                    // its cached x/y (used by Window::get_position) reflects
                    // the drag. snap_window_to_half above also moves the
                    // window — read the post-snap coords back out so the
                    // event carries the truth either way.
                    if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                        let fx = self.windows[idx].x;
                        let fy = self.windows[idx].y;
                        self.push_event(win_id, [EVENT_WINDOW_MOVED, fx as u32, fy as u32, 0, 0]);
                    }
                }
                self.set_cursor_shape(CursorShape::Arrow);
            }
            self.dragging = None;

            // End resize — apply final size
            if let Some(resize) = self.resizing.take() {
                let rdx = self.mouse_x - resize.start_mouse_x;
                let rdy = self.mouse_y - resize.start_mouse_y;
                let (nx, ny, nw, nh) = compute_resize(&resize, rdx, rdy);

                self.set_cursor_shape(CursorShape::Arrow);
                if let Some(outline) = self.compositor.resize_outline.take() {
                    self.compositor.add_damage(outline.expand(2));
                }

                if let Some(idx) = self.windows.iter().position(|w| w.id == resize.window_id) {
                    let borderless = self.windows[idx].is_borderless();
                    let content_h = if borderless {
                        nh
                    } else {
                        nh.saturating_sub(title_bar_height())
                    };
                    let win_id = resize.window_id;

                    if self.windows[idx].snapped {
                        self.set_snapped(idx, false);
                        self.render_window(win_id);
                    }
                    self.windows[idx].x = nx;
                    self.windows[idx].y = ny;
                    let layer_id = self.windows[idx].layer_id;
                    self.compositor.move_layer(layer_id, nx, ny);

                    // Releasing on the resize border without changing the
                    // dimensions must not force a new client surface.
                    if (nw, content_h) != (self.windows[idx].content_width, self.windows[idx].content_height) {
                        self.windows[idx].content_width = nw;
                        self.windows[idx].content_height = content_h;
                        let full_h = self.windows[idx].full_height();
                        self.compositor.resize_layer(layer_id, nw, full_h);
                        self.render_window(win_id);
                        self.push_event(win_id, [EVENT_RESIZE, nw, content_h, 0, 0]);
                    }
                }
            }

            // Cross-window drag: finish the drag (drop or cancel) instead
            // of forwarding a regular MOUSE_UP. EVT_DROP / EVT_DRAG_END are
            // dispatched to the target / source by drag_finish_on_release.
            if self.global_drag.is_some() {
                self.drag_finish_on_release(self.mouse_x, self.mouse_y);
                return;
            }

            // Forward mouse up to whichever window started this press
            // (implicit mouse capture). Falls back to the focused window
            // if no capture was registered (e.g. press happened on a
            // non-content hit area).
            let target = self.mouse_down_capture.take().or(self.focused_window);
            if let Some(win_id) = target {
                if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                    let lx = self.mouse_x - self.windows[idx].x;
                    let mut ly = self.mouse_y - self.windows[idx].y;
                    if !self.windows[idx].is_borderless() {
                        ly -= title_bar_height() as i32;
                    }
                    self.push_event(
                        win_id,
                        [
                            EVENT_MOUSE_UP,
                            lx as u32,
                            ly as u32,
                            self.current_modifiers << 8,
                            0,
                        ],
                    );
                }
            }
        }
    }

    fn wheel_position(&self, id: u32) -> Option<u32> {
        let (x, y) = (self.mouse_x, self.mouse_y);
        if self.global_drag.is_some() || self.dragging.is_some() || self.resizing.is_some()
            || self.btn_pressed.is_some() || self.action_press.is_some()
            || (self.shortcut_overlay_visible && self.is_point_in_shortcut_overlay(x, y))
            || self.topmost_window_hit(x, y, false) != Some((id, HitTest::Content))
        {
            return None;
        }
        let win = self.windows.iter().find(|win| win.id == id)?;
        let title = if win.is_borderless() { 0 } else { title_bar_height() as i32 };
        Some(libdesktop::wheel::encode(x - win.x, y - win.y - title))
    }

    fn handle_scroll(&mut self, dz: i32) {
        if self.menu_bar.is_dropdown_open()
            && self.menu_bar.scroll_dropdown(self.mouse_x, self.mouse_y, dz, &mut self.compositor)
        {
            return;
        }
        if let Some(win_id) = self.focused_window {
            // MouseEvent uses positive-down like PS/2 and the remote input
            // edges below. AnyUI and captured-wheel callbacks use positive-up.
            let dz = if crate::config::natural_scroll_enabled() {
                dz
            } else {
                dz.saturating_neg()
            };
            let mode = if self.pointer_locked_window() == Some(win_id) {
                crate::ipc_protocol::POINTER_LOCKED
            } else if let Some(position) = self.wheel_position(win_id) {
                position
            } else {
                // A covered window may still remember a previous hover target.
                return;
            };
            self.push_event(
                win_id,
                [EVENT_MOUSE_SCROLL, dz as u32, self.current_modifiers, mode, 0],
            );
        }
    }

    fn handle_key(&mut self, scancode: u32, chr: u32, mods: u32, down: bool) {
        if self.locked() {
            return self.locked_key(scancode, chr, mods, down);
        }
        self.current_modifiers = mods;
        let key_code = encode_scancode(scancode);
        let ctrl = mods & 2 != 0;
        let alt = mods & 4 != 0;

        // Debug: log Escape key events
        if key_code == KEY_ESCAPE && down {
            anyos_std::println!(
                "[compositor] ESC down: scancode=0x{:x} mods=0x{:x} ctrl={} alt={}",
                scancode,
                mods,
                ctrl,
                alt
            );
        }

        // ESC cancels an active cross-window drag, regardless of focus.
        // Apps that wanted to use ESC for their own UI still get the key
        // event; we just additionally tear the drag down.
        if key_code == KEY_ESCAPE && down && self.global_drag.is_some() {
            if let Some(d) = self.global_drag.as_ref() {
                let tid = d.source_tid;
                let wid = d.source_window_id;
                self.drag_cancel(tid, wid);
            }
        }

        // ESC also cancels an active window-drag (titlebar drag) or
        // resize, and forces all mouse buttons to "released". This is
        // the escape hatch from VM stuck-button situations: when the
        // host pointer leaves the QEMU SDL window with a button held,
        // the guest never sees the corresponding ButtonUp from the
        // host's release outside the window, so self.dragging stays
        // set forever and subsequent clicks are processed as "still
        // mid-drag". Hitting ESC clears the state.
        if key_code == KEY_ESCAPE
            && down
            && (self.dragging.is_some() || self.resizing.is_some() || self.mouse_buttons != 0)
        {
            if let Some((id, _)) = self.btn_pressed.take() {
                // Consume Escape here so the app cannot also treat it as Close.
                self.mouse_buttons &= !1;
                self.render_titlebar(id);
                return;
            }
            // End drag/resize cleanly, restoring shadows and fixing focus.
            if self.dragging.is_some() {
                self.dragging = None;
                self.compositor.damage_all();
            }
            if self.resizing.is_some() {
                self.resizing = None;
                self.compositor.resize_outline = None;
                self.compositor.damage_all();
            }
            // Synthesize a release of every pressed button so app-level
            // state stays consistent (apps that track press/release pairs
            // would otherwise stay "stuck pressed" too).
            if self.mouse_buttons != 0 {
                let prev = self.mouse_buttons;
                self.mouse_buttons = 0;
                anyos_std::println!(
                    "[compositor] ESC: force-released stuck buttons 0x{:x}",
                    prev
                );
            }
        }

        // ── Super key tap detection ─────────────────────────────────────────
        if key_code == KEY_LEFT_SUPER || key_code == KEY_RIGHT_SUPER {
            self.super_held = down;
            if down {
                self.super_key_solo = true;
            } else if self.super_key_solo {
                // Released without any other key: the app launcher of the Dock.
                self.super_key_solo = false;
                if self.menubar_effective_visible() {
                    if self.menu_bar.is_dropdown_open() {
                        self.menu_bar
                            .close_dropdown_with_compositor(&mut self.compositor);
                    }
                    if let Some(dock_id) = self.find_dock_window() {
                        self.push_event(dock_id, [EVENT_KEY_DOWN, KEY_LEFT_SUPER, 0, 0, 0]);
                    }
                    self.draw_menubar();
                    self.compositor.add_damage(Rect::new(
                        0,
                        0,
                        self.screen_width,
                        menubar_height() + 1,
                    ));
                }
                // Also broadcast for apps that want to react
                if self.tray_ipc_events.len() < 256 {
                    self.tray_ipc_events
                        .push((None, [crate::ipc_protocol::EVT_SUPER_KEY, 0, 0, 0, 0]));
                }
            }
            return;
        }
        // Any other key pressed while Super is held cancels the solo-tap
        if down {
            self.super_key_solo = false;
        }

        // ── System hotkeys (intercepted before apps) ──────────────────────

        if down {
            // Ctrl+Alt+Delete: System escape — exit fullscreen + show system dialog
            if ctrl && alt && key_code == KEY_DELETE {
                if let Some(fs_win) = self.fullscreen_window {
                    // Notify the fullscreen app that fullscreen is ending
                    self.push_event(fs_win, [EVENT_FULLSCREEN_EXIT, 0, 0, 0, 0]);
                    self.exit_fullscreen();
                }
                // TODO: Phase 8 — show system dialog (force-quit, task manager, logout, shutdown)
                return;
            }

            // Alt+Enter: Fullscreen toggle
            if alt && key_code == KEY_ENTER {
                if let Some(fs_win) = self.fullscreen_window {
                    // Exit fullscreen — notify app
                    self.push_event(fs_win, [EVENT_FULLSCREEN_EXIT, 0, 0, 0, 0]);
                    self.exit_fullscreen();
                } else if let Some(focused) = self.focused_window {
                    // Enter fullscreen — only if the app registered as fullscreen-capable
                    let is_capable = self
                        .windows
                        .iter()
                        .find(|w| w.id == focused)
                        .map(|w| w.fullscreen_capable)
                        .unwrap_or(false);
                    if is_capable {
                        if let Some(resp) = self.enter_fullscreen(focused, false) {
                            // resp = [RESP_FULLSCREEN_ENTERED, win_id, (sw<<16)|sh, stride, fb_ptr]
                            self.push_event(
                                focused,
                                [
                                    EVENT_FULLSCREEN_ENTER,
                                    resp[2], // (sw<<16)|sh
                                    resp[3], // stride
                                    resp[4], // fb_ptr (direct FB if granted, 0 otherwise)
                                    0,
                                ],
                            );
                        }
                    }
                }
                return;
            }

            // Alt+F4: Close focused window
            if alt && key_code == KEY_F4 {
                if let Some(fs_win) = self.fullscreen_window {
                    // In fullscreen: exit fullscreen first, then close
                    self.push_event(fs_win, [EVENT_FULLSCREEN_EXIT, 0, 0, 0, 0]);
                    self.exit_fullscreen();
                    self.push_event(fs_win, [EVENT_WINDOW_CLOSE, 0, 0, 0, 0]);
                } else if let Some(win_id) = self.focused_window {
                    // A click also focuses the Dock and the desktop. They
                    // belong to the session and must outlive this shortcut.
                    let fixed = super::window::WIN_FLAG_NO_CLOSE | super::window::WIN_FLAG_DESKTOP;
                    if self.windows.iter().any(|w| w.id == win_id && w.flags & fixed == 0) {
                        self.push_event(win_id, [EVENT_WINDOW_CLOSE, 0, 0, 0, 0]);
                    }
                }
                return;
            }

            // Alt+Tab / Alt+Shift+Tab: Cycle windows (MRU order)
            if alt && key_code == KEY_TAB {
                if self.shortcut_overlay_visible {
                    self.close_shortcut_overlay();
                }
                let shift = mods & 1 != 0;
                self.cycle_window_focus(shift);
                return;
            }

            // Super+L: Lock
            if self.super_held && !alt && !ctrl && key_code == 0x26 {
                self.lock_session(false);
                return;
            }

            // Alt+R: Open the quick search, or close the one that is open
            // The desktop is not there yet while devices are being set up.
            if alt && !ctrl && key_code == 0x13 && self.menubar_visible {
                self.toggle_quick_search();
                return;
            }

            // Ctrl+F1..F12: Focus window assigned to that shortcut slot.
            // With Shift the keys belong to the program, and so does a key
            // that would not lead to another window.
            if ctrl && !alt && mods & 1 == 0 {
                let fkey_table: [u32; 12] = [
                    KEY_F1, KEY_F2, KEY_F3, KEY_F4, KEY_F5, KEY_F6, KEY_F7, KEY_F8, KEY_F9,
                    KEY_F10, KEY_F11, KEY_F12,
                ];
                let slot = fkey_table.iter().position(|&fk| key_code == fk);
                let target = slot.map(|slot| self.fkey_slots[slot]).filter(|&id| {
                    id != 0
                        && (self.focused_window != Some(id)
                            || self.windows.iter().any(|w| w.id == id && w.minimized_at.is_some()))
                });
                if slot.is_some() && self.shortcut_overlay_visible {
                    self.close_shortcut_overlay();
                    if target.is_none() {
                        return;
                    }
                }
                if let Some(win_id) = target {
                    // Un-minimize if needed
                    if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                        self.restore_window(idx);
                    }
                    self.focus_window(win_id);
                    return;
                }
            }

            // Ctrl+Escape: Toggle shortcut overlay
            if ctrl && key_code == KEY_ESCAPE {
                anyos_std::println!(
                    "[compositor] Ctrl+Esc: toggle shortcut overlay (visible={})",
                    self.shortcut_overlay_visible
                );
                self.toggle_shortcut_overlay();
                return;
            }

            // Keyboard navigation in shortcut overlay
            if self.shortcut_overlay_visible {
                match key_code {
                    KEY_TAB | KEY_RIGHT => {
                        let shift = mods & 1 != 0;
                        if shift {
                            self.shortcut_overlay_select_prev();
                        } else {
                            self.shortcut_overlay_select_next();
                        }
                        return;
                    }
                    KEY_LEFT => {
                        self.shortcut_overlay_select_prev();
                        return;
                    }
                    KEY_DOWN => {
                        // Move down one row (4 columns)
                        let sel = self.shortcut_overlay_selection;
                        let next = sel + 4;
                        if next < 12 {
                            self.shortcut_overlay_selection = next;
                            self.render_shortcut_overlay();
                        }
                        return;
                    }
                    KEY_UP => {
                        // Move up one row (4 columns)
                        let sel = self.shortcut_overlay_selection;
                        let next = sel - 4;
                        if next >= 0 {
                            self.shortcut_overlay_selection = next;
                            self.render_shortcut_overlay();
                        }
                        return;
                    }
                    // 'X' key (scancode 0x2D) — close selected window
                    0x2D => {
                        let sel = self.shortcut_overlay_selection;
                        if sel >= 0 && sel < 12 {
                            let win_id = self.fkey_slots[sel as usize];
                            if win_id != 0 {
                                self.push_event(win_id, [EVENT_WINDOW_CLOSE, 0, 0, 0, 0]);
                            }
                        }
                        return;
                    }
                    KEY_ENTER => {
                        let sel = self.shortcut_overlay_selection;
                        if sel >= 0 && sel < 12 {
                            let win_id = self.fkey_slots[sel as usize];
                            self.close_shortcut_overlay();
                            if win_id != 0 {
                                // Un-minimize if needed
                                if let Some(idx) = self.windows.iter().position(|w| w.id == win_id)
                                {
                                    self.restore_window(idx);
                                }
                                self.focus_window(win_id);
                            }
                        }
                        return;
                    }
                    _ => {}
                }
            }

            // Escape: Close shortcut overlay, exit fullscreen, close open menus
            if key_code == KEY_ESCAPE {
                if self.shortcut_overlay_visible {
                    self.close_shortcut_overlay();
                    return;
                }
                if let Some(fs_win) = self.fullscreen_window.filter(|id| {
                    !self.windows.iter().any(|w| w.id == *id && w.keeps_escape)
                }) {
                    self.push_event(fs_win, [EVENT_FULLSCREEN_EXIT, 0, 0, 0, 0]);
                    self.exit_fullscreen();
                    return;
                }
                if self.menu_bar.is_dropdown_open() {
                    self.menu_bar
                        .close_dropdown_with_compositor(&mut self.compositor);
                    self.draw_menubar();
                    self.compositor.add_damage(Rect::new(
                        0,
                        0,
                        self.screen_width,
                        menubar_height() + 1,
                    ));
                    return;
                }
                // If the dock has focus, release focus on Escape
                if let Some(fid) = self.focused_window {
                    let is_dock = self
                        .windows
                        .iter()
                        .find(|w| w.id == fid)
                        .map(|w| w.is_always_on_top() && w.is_borderless() && w.title == "Dock")
                        .unwrap_or(false);
                    if is_dock {
                        // Send Escape to dock first (so it exits keyboard mode)
                        self.push_event(fid, [EVENT_KEY_DOWN, key_code, chr, mods, 0]);
                        // Then defocus the dock
                        if let Some(idx) = self.windows.iter().position(|w| w.id == fid) {
                            self.windows[idx].focused = false;
                            self.render_titlebar(fid);
                            self.push_event(fid, [EVENT_FOCUS_LOST, 0, 0, 0, 0]);
                        }
                        self.focused_window = None;
                        self.compositor.set_focused_layer(None);
                        self.emit_focus_changed(0, 0);
                        return;
                    }
                }
                // Forward Escape to focused app (for dialog/popup dismiss)
            }

            // F10: Activate menubar keyboard navigation. A program that uses F10
            // itself keeps it, by a menu item or for the window. Alt+F10 is left.
            if key_code == KEY_F10
                && !ctrl
                && self.menubar_effective_visible()
                && alt == (self.menu_bar.names_keys("F10") || self.focused_window_keeps_f10())
            {
                self.activate_menubar_keyboard();
                return;
            }

            // Alt and the underlined letter of a menu open it. Only programs
            // that ask for it have such letters, the others keep the keys.
            if alt && !ctrl && self.menubar_effective_visible() {
                let menu = char::from_u32(chr).and_then(|c| self.menu_bar.menu_of_letter(c));
                if let Some(menu) = menu {
                    self.open_menu_with_keys(menu);
                    return;
                }
            }

            // Keyboard navigation for open dropdown menus
            if self.menu_bar.is_dropdown_open() {
                match key_code {
                    KEY_DOWN => {
                        self.menu_navigate_down();
                        return;
                    }
                    KEY_UP => {
                        self.menu_navigate_up();
                        return;
                    }
                    KEY_LEFT => {
                        self.menu_navigate_left();
                        return;
                    }
                    KEY_RIGHT => {
                        self.menu_navigate_right();
                        return;
                    }
                    KEY_ENTER => {
                        self.menu_activate_item();
                        return;
                    }
                    _ => {}
                }
            }
        }

        // Volume keys: intercept globally, don't forward to apps
        if down {
            match key_code {
                KEY_VOLUME_UP => {
                    let vol = anyos_std::audio::audio_get_volume();
                    let new_vol = (vol as u32 + 5).min(100) as u8;
                    anyos_std::audio::audio_set_volume(new_vol);
                    self.show_level(super::volume_hud::Symbol::Speaker, new_vol, false);
                    return;
                }
                KEY_VOLUME_DOWN => {
                    let vol = anyos_std::audio::audio_get_volume();
                    let new_vol = vol.saturating_sub(5);
                    anyos_std::audio::audio_set_volume(new_vol);
                    self.show_level(super::volume_hud::Symbol::Speaker, new_vol, false);
                    return;
                }
                KEY_VOLUME_MUTE => {
                    let vol = anyos_std::audio::audio_get_volume();
                    if vol > 0 {
                        self.volume_hud.saved_volume = vol;
                        anyos_std::audio::audio_set_volume(0);
                        self.show_level(super::volume_hud::Symbol::Speaker, 0, true);
                    } else {
                        let restore = if self.volume_hud.saved_volume > 0 {
                            self.volume_hud.saved_volume
                        } else {
                            50
                        };
                        anyos_std::audio::audio_set_volume(restore);
                        self.show_level(super::volume_hud::Symbol::Speaker, restore, false);
                    }
                    return;
                }
                _ => {}
            }
        }

        // ── Configurable shortcuts (from [shortcuts] in compositor.conf) ───
        if down {
            let shift = mods & 1 != 0;
            let super_held = self.super_held;
            // Build modifier mask matching the config format:
            // bit 0 = Shift, bit 1 = Ctrl, bit 2 = Alt, bit 3 = Super
            let effective_mods: u8 = (shift as u8)
                | ((ctrl as u8) << 1)
                | ((alt as u8) << 2)
                | ((super_held as u8) << 3);

            for i in 0..self.shortcuts.len() {
                if self.shortcuts[i].key_code == key_code
                    && self.shortcuts[i].modifiers == effective_mods
                {
                    match &self.shortcuts[i].action {
                        crate::config::ShortcutAction::Launch(path) => {
                            crate::app::disk::ask(path, "");
                        }
                        crate::config::ShortcutAction::ShowDesktop => {
                            self.toggle_show_desktop();
                        }
                        crate::config::ShortcutAction::TileWindows => {
                            self.tile_all_windows();
                        }
                        crate::config::ShortcutAction::LockScreen => {
                            self.lock_session(false);
                        }
                    }
                    return;
                }
            }
        }

        // Focus the dock via keyboard:
        // - Tab when no app window is focused (empty desktop or dock already focused)
        // - Ctrl+D likewise, programs use it themselves
        // - Super+D always
        if down {
            // 0x20 is the key D.
            let focus_dock = if (key_code == KEY_TAB || ctrl && key_code == 0x20) && !alt {
                // Any other window has a use for these keys itself, also one without
                // a frame, such as the question for the rights of an app.
                match self.focused_window {
                    None => true,
                    Some(_) if self.popup_parent.is_some() => false,
                    Some(id) => Some(id) == self.find_dock_window() || !self.windows.iter().any(|w| w.id == id),
                }
            } else {
                self.super_held && !alt && !ctrl && key_code == 0x20
            };
            if focus_dock {
                if let Some(dock_id) = self.find_dock_window() {
                    if self.focused_window != Some(dock_id) {
                        self.focus_window(dock_id);
                    }
                    self.push_event(dock_id, [EVENT_KEY_DOWN, KEY_TAB, chr, mods, 0]);
                    return;
                }
            }
        }

        let evt_type = if down { EVENT_KEY_DOWN } else { EVENT_KEY_UP };
        let event = [evt_type, key_code, chr, mods, 0];
        if self.keep_for_quick_search(event) {
            return;
        }
        if let Some(win_id) = self.focused_window {
            self.push_event(win_id, event);
        }
    }

    /// Dragging a maximized or snapped window away takes a few pixels, so a
    /// click on the title bar leaves it where it is.
    fn drag_from_edge(&mut self) {
        let Some(drag) = &self.dragging else { return };
        let (id, grip_x, grip_y) = (drag.window_id, drag.offset_x, drag.offset_y);
        let Some(idx) = self.windows.iter().position(|w| w.id == id) else { return };
        let away = (self.mouse_x - self.windows[idx].x - grip_x).abs()
            .max((self.mouse_y - self.windows[idx].y - grip_y).abs());
        if away < 8 {
            return;
        }
        if let Some(grip) = self.release_from_edge(idx, grip_x) {
            if let Some(drag) = &mut self.dragging {
                drag.offset_x = grip;
            }
        }
    }

    pub(crate) fn handle_menubar_click(&mut self, secondary: bool) {
        if !self.menubar_effective_visible() {
            return;
        }
        // An open menu or list of the program closes when it loses the focus.
        if let Some(parent) = self.popup_parent {
            self.focus_window(parent);
        }
        let mx = self.mouse_x;
        let my = self.mouse_y;
        match self.menu_bar.hit_test_menubar(mx, my) {
            MenuBarHit::SystemMenu => {
                let was_system = self.menu_bar.system_menu_open;
                if self.menu_bar.is_dropdown_open() {
                    self.menu_bar
                        .close_dropdown_with_compositor(&mut self.compositor);
                }
                if !was_system {
                    self.menu_bar.open_system_menu(&mut self.compositor);
                }
                self.draw_menubar();
                self.compositor.add_damage(Rect::new(
                    0,
                    0,
                    self.screen_width,
                    menubar_height() + 1,
                ));
            }
            MenuBarHit::MenuTitle { menu_idx } => {
                let same = self
                    .menu_bar
                    .open_dropdown
                    .as_ref()
                    .map(|d| d.menu_idx == menu_idx && !self.menu_bar.system_menu_open)
                    .unwrap_or(false);
                if self.menu_bar.is_dropdown_open() {
                    self.menu_bar
                        .close_dropdown_with_compositor(&mut self.compositor);
                }
                if !same {
                    let owner_wid = self.menu_bar.active_window_id.unwrap_or(0);
                    self.menu_bar
                        .open_menu(menu_idx, owner_wid, &mut self.compositor);
                }
                self.draw_menubar();
                self.compositor.add_damage(Rect::new(
                    0,
                    0,
                    self.screen_width,
                    menubar_height() + 1,
                ));
            }
            MenuBarHit::StatusIcon { owner_tid, icon_id } => {
                self.push_status_icon_event(owner_tid, icon_id, secondary);
            }
            MenuBarHit::None => {
                if self.menu_bar.is_dropdown_open() {
                    self.menu_bar
                        .close_dropdown_with_compositor(&mut self.compositor);
                    self.draw_menubar();
                    self.compositor.add_damage(Rect::new(
                        0,
                        0,
                        self.screen_width,
                        menubar_height() + 1,
                    ));
                }
            }
        }
    }

    /// Handle an action from the system menu dropdown (logo menu).
    fn handle_system_menu_action(&mut self, item_id: u32) {
        match item_id {
            crate::menu::SYS_MENU_LOGOUT => {
                self.logout_requested = true;
            }
            crate::menu::SYS_MENU_ABOUT => {
                crate::app::disk::ask("/Applications/About anyOS.app", "");
            }
            crate::menu::types::SYS_MENU_NOTIFICATIONS => {
                crate::app::disk::ask("/Applications/Notifications.app", "");
            }
            crate::menu::types::SYS_MENU_TILE_WINDOWS => {
                self.tile_all_windows();
            }
            crate::menu::SYS_MENU_SETTINGS => {
                crate::app::disk::ask("/Applications/Settings.app", "settings");
            }
            crate::menu::types::SYS_MENU_LOCK => self.lock_session(false),
            crate::menu::SYS_MENU_SLEEP => self.power_action(anyos_std::power::Action::Sleep),
            crate::menu::SYS_MENU_SHUTDOWN => {
                self.shutdown_mode = 1;
            }
            crate::menu::SYS_MENU_RESTART => {
                self.shutdown_mode = 2;
            }
            _ => {}
        }
    }

    /// The program gets a click for each button. An event before it tells a
    /// secondary click, which programs without a menu need not know.
    pub(crate) fn push_status_icon_event(&mut self, owner_tid: u32, icon_id: u32, secondary: bool) {
        let (x, y) = (self.mouse_x as u32, self.mouse_y as u32);
        if let Some(win) = self.windows.iter_mut().find(|w| w.owner_tid == owner_tid) {
            if win.events.len() < 255 {
                if secondary {
                    win.events.push_back([EVENT_STATUS_ICON_SECONDARY, icon_id, 0, 0, 0]);
                }
                win.events.push_back([EVENT_STATUS_ICON_CLICK, icon_id, x, y, 0]);
            }
            return;
        }
        let target_sub = self
            .app_subs
            .iter()
            .find(|(t, _)| *t == owner_tid)
            .map(|(_, s)| *s);
        if self.tray_ipc_events.len() < 255 {
            if secondary {
                self.tray_ipc_events.push((
                    target_sub, [crate::ipc_protocol::EVT_STATUS_ICON_SECONDARY, 0, icon_id, 0, 0],
                ));
            }
            self.tray_ipc_events.push((
                target_sub, [crate::ipc_protocol::EVT_STATUS_ICON_CLICK, 0, icon_id, x, y],
            ));
        }
    }

    // ── VNC Injection ──────────────────────────────────────────────────

    /// Synthesize a key event from a VNC client into the focused window.
    ///
    /// `keysym` follows the X11 / RFB KeySym convention; `vncd`'s `input.rs`
    /// maps RFB keysyms to `(scancode, char_val)` before calling this.
    /// `mods` uses the same modifier bit encoding as hardware key events.
    pub(crate) fn inject_key_event(&mut self, scancode: u32, char_val: u32, mods: u32, down: bool) {
        if self.approval.is_some() { return; }
        // Reuse the hardware path — volume-key intercept is intentionally skipped
        // for injected events so vncd cannot mute/unmute the system.
        self.current_modifiers = mods;
        if let Some(win_id) = self.focused_window {
            let key_code = encode_scancode(scancode);
            let evt_type = if down { EVENT_KEY_DOWN } else { EVENT_KEY_UP };
            self.push_event(win_id, [evt_type, key_code, char_val, mods, 0]);
        }
    }

    /// Synthesize an absolute pointer event whose `(x, y)` are already in
    /// virtual-desktop coordinates (e.g. SPICE vdagent multi-monitor path
    /// where the per-display offset has been pre-added). Bypasses the
    /// vmmouse / single-output edge-guard so clicks on a secondary
    /// SPICE display actually land on that output.
    pub(crate) fn inject_pointer_event_virtual(&mut self, x: i32, y: i32, buttons: u8) {
        if self.approval.is_some() { return; }
        self.apply_mouse_move_absolute_virtual(x, y);
        self.dispatch_injected_buttons(buttons);
    }

    /// Synthesize an absolute pointer event from a VNC client.
    ///
    /// Moves the compositor cursor to `(x, y)` and dispatches a button
    /// state change if any button bit differs from the previous state.
    /// `buttons` uses the RFB mask: bit 0 = left, bit 1 = middle, bit 2 = right.
    pub(crate) fn inject_pointer_event(&mut self, x: i32, y: i32, buttons: u8) {
        if self.approval.is_some() { return; }
        self.apply_mouse_move_absolute(x, y);
        self.dispatch_injected_buttons(buttons);
    }

    /// Press/release/scroll dispatch for an injected pointer event. The
    /// previous mask lives in `self.vnc_buttons` (also reused by vdagent
    /// SPICE injection — both paths share button-edge bookkeeping).
    fn dispatch_injected_buttons(&mut self, buttons: u8) {
        self.damage_cursor(); // The old place, as for the hardware. The pointer has moved already.
        // Track the previous mask so we can synthesise proper press/release
        // pairs. handle_mouse_button expects the *full* new button state, so
        // we forward the whole 0x07 mask once per transition direction.
        let prev = self.vnc_buttons;
        let prim = (buttons & 0x07) as u32;
        let prim_prev = (prev & 0x07) as u32;
        if prim != prim_prev {
            let new_presses = prim & !prim_prev;
            let new_releases = prim_prev & !prim;
            if new_presses != 0 {
                self.handle_mouse_button(prim, true);
            }
            // Issue the release in addition to the press so a single inject
            // that both presses *and* releases bits in the same frame still
            // fires a MOUSE_UP for the released bits. handle_mouse_button
            // updates self.mouse_buttons internally, so the second call sees
            // the correct previous_buttons state.
            if new_releases != 0 {
                self.handle_mouse_button(prim, false);
            }
        }

        // Wheel ticks: bit 3 = up, bit 4 = down (RFB / SPICE-shifted
        // convention shared by vncd and vdagent). Each rising edge is one
        // scroll notch — the same way RFB and SPICE encode mouse-wheel
        // events as transient button "taps".
        let wheel_up_edge = (buttons & 0x08) != 0 && (prev & 0x08) == 0;
        let wheel_down_edge = (buttons & 0x10) != 0 && (prev & 0x10) == 0;
        if wheel_up_edge {
            self.handle_scroll(-1);
        }
        if wheel_down_edge {
            self.handle_scroll(1);
        }

        self.vnc_buttons = buttons;
    }

    // ── Keyboard Accessibility ──────────────────────────────────────────

    /// Find the dock window (always-on-top borderless window named "Dock").
    pub(super) fn find_dock_window(&self) -> Option<u32> {
        self.windows
            .iter()
            .find(|w| {
                w.is_always_on_top() && w.is_borderless() && w.owner_tid != 0 && w.title == "Dock"
            })
            .map(|w| w.id)
    }

    /// Cycle window focus in MRU order.
    /// The `windows` vec is MRU-ordered: last element = currently focused.
    /// Alt+Tab focuses the second-to-last visible window.
    /// Alt+Shift+Tab goes in reverse (forward in the vec).
    fn cycle_window_focus(&mut self, reverse: bool) {
        // Collect visible (not minimized/hidden) windows with owner_tid != 0 (IPC windows only)
        let visible: alloc::vec::Vec<u32> = self
            .windows
            .iter()
            .filter(|w| w.owner_tid != 0 && w.x >= -9000)
            .map(|w| w.id)
            .collect();

        if visible.is_empty() {
            return;
        }

        if visible.len() == 1 {
            // Only one window (e.g. dock) — focus it
            self.focus_window(visible[0]);
            return;
        }

        let target = if reverse {
            // Alt+Shift+Tab: go forward (first visible window in MRU order)
            visible[0]
        } else {
            // Alt+Tab: second-to-last (previous window in MRU order)
            visible[visible.len() - 2]
        };

        self.focus_window(target);
    }

    /// Activate menubar keyboard navigation: open the first app menu.
    pub(super) fn activate_menubar_keyboard(&mut self) {
        if !self.menubar_effective_visible() {
            return;
        }
        if self.menu_bar.is_dropdown_open() {
            self.menu_bar
                .close_dropdown_with_compositor(&mut self.compositor);
            self.draw_menubar();
            self.compositor
                .add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
            return;
        }
        // Open the first menu (index 0 = app name menu)
        if !self.menu_bar.dialog && !self.menu_bar.title_layouts.is_empty() {
            let owner_wid = self.menu_bar.active_window_id.unwrap_or(0);
            self.menu_bar.open_menu(0, owner_wid, &mut self.compositor);
            // Set hover to first non-separator item
            self.menu_bar.select_item(Some(0), &mut self.compositor);
            self.draw_menubar();
            self.compositor
                .add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
        }
    }

    /// Open a menu and highlight its first item, or close it if it is open.
    pub(super) fn open_menu_with_keys(&mut self, menu_idx: usize) {
        // An open list of the program closes when it loses the focus.
        if let Some(parent) = self.popup_parent {
            self.focus_window(parent);
        }
        let open = self.menu_bar.open_dropdown.as_ref().is_some_and(|dd| dd.menu_idx == menu_idx);
        self.menu_bar.close_dropdown_with_compositor(&mut self.compositor);
        if !open {
            let owner = self.menu_bar.active_window_id.unwrap_or(0);
            self.menu_bar.open_menu(menu_idx, owner, &mut self.compositor);
            self.menu_bar.select_item(Some(0), &mut self.compositor);
        }
        self.draw_menubar();
        self.compositor
            .add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
    }

    /// Navigate down in the open dropdown menu.
    fn menu_navigate_down(&mut self) {
        let item_count = self.menu_dropdown_item_count();
        if item_count == 0 {
            return;
        }
        let cur = self
            .menu_bar
            .open_dropdown
            .as_ref()
            .and_then(|dd| dd.rows.iter().position(|r| Some(*r) == dd.hover_idx))
            .unwrap_or(item_count.wrapping_sub(1));
        let mut next = (cur + 1) % item_count;
        for _ in 0..item_count {
            if self.menu_item_available(next) {
                break;
            }
            next = (next + 1) % item_count;
        }
        self.menu_bar.select_item(self.menu_row(next), &mut self.compositor);
    }

    /// Navigate up in the open dropdown menu.
    fn menu_navigate_up(&mut self) {
        let item_count = self.menu_dropdown_item_count();
        if item_count == 0 {
            return;
        }
        let cur = self
            .menu_bar
            .open_dropdown
            .as_ref()
            .and_then(|dd| dd.rows.iter().position(|r| Some(*r) == dd.hover_idx))
            .unwrap_or(0);
        let mut prev = if cur == 0 { item_count - 1 } else { cur - 1 };
        for _ in 0..item_count {
            if self.menu_item_available(prev) {
                break;
            }
            prev = if prev == 0 { item_count - 1 } else { prev - 1 };
        }
        self.menu_bar.select_item(self.menu_row(prev), &mut self.compositor);
    }

    /// Navigate left to previous menu.
    fn menu_navigate_left(&mut self) {
        if self.menu_bar.close_submenu(&mut self.compositor) {
            return;
        }
        let menu_idx = match self.menu_bar.open_dropdown {
            Some(ref dd) => dd.menu_idx,
            None => return,
        };
        let menu_count = self.menu_bar.title_layouts.len();
        if menu_count == 0 {
            return;
        }
        let prev = if self.menu_bar.system_menu_open || menu_idx == 0 {
            menu_count - 1
        } else {
            menu_idx - 1
        };

        let owner_wid = self.menu_bar.active_window_id.unwrap_or(0);
        self.menu_bar
            .close_dropdown_with_compositor(&mut self.compositor);
        self.menu_bar
            .open_menu(prev, owner_wid, &mut self.compositor);
        self.menu_bar.select_item(Some(0), &mut self.compositor);
        self.draw_menubar();
        self.compositor
            .add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
    }

    /// Navigate right to next menu.
    fn menu_navigate_right(&mut self) {
        if self.menu_enter_submenu() {
            return;
        }
        let menu_idx = match self.menu_bar.open_dropdown {
            Some(ref dd) => dd.menu_idx,
            None => return,
        };
        let menu_count = self.menu_bar.title_layouts.len();
        if menu_count == 0 {
            return;
        }
        let next = if self.menu_bar.system_menu_open {
            0
        } else {
            (menu_idx + 1) % menu_count
        };

        let owner_wid = self.menu_bar.active_window_id.unwrap_or(0);
        self.menu_bar
            .close_dropdown_with_compositor(&mut self.compositor);
        self.menu_bar
            .open_menu(next, owner_wid, &mut self.compositor);
        self.menu_bar.select_item(Some(0), &mut self.compositor);
        self.draw_menubar();
        self.compositor
            .add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
    }

    /// Activate the currently hovered menu item.
    fn menu_activate_item(&mut self) {
        if self.menu_enter_submenu() {
            return;
        }
        let (hover_idx, menu_idx, is_system) = match self.menu_bar.open_dropdown {
            Some(ref dd) => (dd.hover_idx, dd.menu_idx, self.menu_bar.system_menu_open),
            None => return,
        };
        let hover_idx = match hover_idx {
            Some(i) => i,
            None => return,
        };

        if is_system {
            if let Some(item_id) = self.menu_bar.get_menu_item_id(menu_idx, hover_idx) {
                self.menu_bar
                    .close_dropdown_with_compositor(&mut self.compositor);
                self.draw_menubar();
                self.compositor.add_damage(Rect::new(
                    0,
                    0,
                    self.screen_width,
                    menubar_height() + 1,
                ));
                self.handle_system_menu_action(item_id);
            }
        } else if let Some(item_id) = self.menu_bar.get_menu_item_id(menu_idx, hover_idx) {
            if let Some(win_id) = self.menu_bar.active_window_id {
                match item_id {
                    crate::menu::APP_MENU_QUIT => {
                        self.push_event(win_id, [EVENT_WINDOW_CLOSE, 0, 0, 0, 0]);
                    }
                    crate::menu::APP_MENU_HIDE => {
                        if let Some(idx) = self.windows.iter().position(|w| w.id == win_id) {
                            self.hide_window(idx);
                        }
                        let next = self
                            .windows
                            .iter()
                            .rev()
                            .find(|w| w.id != win_id && w.x >= 0)
                            .map(|w| w.id);
                        if let Some(nid) = next {
                            self.focus_window(nid);
                        }
                    }
                    _ => {
                        self.push_event(win_id, [EVENT_MENU_ITEM, menu_idx as u32, item_id, 0, 0]);
                    }
                }
            }
            self.menu_bar
                .close_dropdown_with_compositor(&mut self.compositor);
            self.draw_menubar();
            self.compositor
                .add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
        }
    }

    /// Get the number of rows in the currently open dropdown.
    fn menu_dropdown_item_count(&self) -> usize {
        self.menu_bar.open_dropdown.as_ref().map_or(0, |dd| dd.rows.len())
    }

    /// The item in a row of the open dropdown.
    fn menu_row(&self, row: usize) -> Option<usize> {
        self.menu_bar.open_dropdown.as_ref()?.rows.get(row).copied()
    }

    fn menu_item_available(&self, row: usize) -> bool {
        self.menu_row(row)
            .and_then(|i| {
                let dd = self.menu_bar.open_dropdown.as_ref()?;
                self.menu_bar.menu_items(dd.menu_idx)?.get(i)
            })
            .is_some_and(|item| !item.is_separator() && !item.is_disabled())
    }

    /// Open the submenu of the highlighted item and highlight its first one.
    fn menu_enter_submenu(&mut self) -> bool {
        if !self.menu_bar.open_submenu(&mut self.compositor) {
            return false;
        }
        let first = (0..self.menu_dropdown_item_count()).find(|row| self.menu_item_available(*row));
        self.menu_bar.select_item(first.and_then(|row| self.menu_row(row)), &mut self.compositor);
        true
    }
}
