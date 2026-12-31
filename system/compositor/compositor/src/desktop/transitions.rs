//! Window lifetime stays independent of visual transitions. Only the
//! compositor's own pixels may outlive a closed client's IPC mapping.
use super::motion::{fade, funnel, CLOSE_MS, DURATION_MS, MENU_MS, OPEN_MS};
use super::window::WIN_FLAG_SHADOW;
use super::Desktop;
use crate::compositor::Rect;
use anyos_std::sys;

#[derive(Clone, Copy, PartialEq)]
enum Action {
    Open,
    Hide,
    Close,
}

#[derive(Clone, Copy)]
pub(super) struct Transition {
    layer: u32,
    bounds: Rect,
    damage: Rect,
    target: [f32; 2],
    start: u32,
    action: Action,
}

/// Opening and closing need no shader, so every machine gets them.
#[derive(Clone, Copy)]
pub(super) struct Fade {
    layer: u32,
    x: i32,
    /// Resting place; the layer itself may be a few pixels lower.
    y: i32,
    drawn_y: i32,
    shift: i32,
    start: u32,
    duration: u32,
    action: Action,
}

/// Menus come down from where they were opened.
const MENU_SHIFT: i32 = -5;
const MAX_FADES: usize = 4;

impl Desktop {
    /// Bring every layer to the place where its animation would end.
    pub(super) fn finish_motion(&mut self) {
        self.finish_transition();
        self.finish_flights();
        self.drop_preview();
        while let Some(f) = self.fades.pop() {
            self.end_fade(f);
        }
    }

    fn finish_fade_of(&mut self, layer: u32) {
        if let Some(i) = self.fades.iter().position(|f| f.layer == layer) {
            let f = self.fades.remove(i);
            self.end_fade(f);
        }
    }

    /// Where the window of an opening layer belongs by now. A program may have
    /// moved it since the animation began, even to where it is drawn just now.
    fn resting_place(&self, f: &Fade) -> (i32, i32) {
        self.windows.iter().find(|w| f.action == Action::Open && w.layer_id == f.layer)
            .map_or((f.x, f.y), |w| (w.x, w.y))
    }

    fn end_fade(&mut self, f: Fade) {
        let (x, y) = self.resting_place(&f);
        match f.action {
            Action::Close => return self.compositor.remove_layer(f.layer),
            Action::Hide => self.compositor.move_layer(f.layer, -10000, -10000),
            Action::Open => self.compositor.move_layer(f.layer, x, y),
        }
        self.compositor.set_layer_opacity(f.layer, 255);
    }

    fn start_fade(&mut self, idx: usize, action: Action, shift: i32) -> bool {
        let win = &self.windows[idx];
        let id = win.layer_id;
        // The menus and lists of programs. The Dock and other surfaces are
        // borderless too, but have no shadow.
        let menu = win.is_borderless() && win.flags & WIN_FLAG_SHADOW != 0 && action == Action::Open;
        let plain = (menu || !win.is_borderless()) && !win.fullscreen && win.owner_tid != 0;
        self.finish_fade_of(id);
        if !plain || self.fullscreen_window.is_some() {
            return false;
        }
        let duration = match action {
            _ if menu => MENU_MS,
            Action::Open => OPEN_MS,
            _ => CLOSE_MS,
        };
        self.fade_layer(id, action, if menu { MENU_SHIFT } else { shift }, duration)
    }

    fn fade_layer(&mut self, id: u32, action: Action, shift: i32, duration: u32) -> bool {
        if self.fades.len() >= MAX_FADES || !self.frame_budget.controls_enabled() {
            return false;
        }
        let Some(layer) = self.compositor.get_layer(id) else { return false };
        // A closed client takes its mapping with it. Frosted layers would
        // show their blurred background at once.
        if !layer.visible || layer.is_vram || !layer.shm_ptr.is_null() || layer.pixels.is_empty()
            || layer.blur_behind
            || layer.bounds().clip_to_screen(self.screen_width, self.screen_height).is_empty()
        {
            return false;
        }
        let f = Fade {
            layer: id, x: layer.x, y: layer.y, drawn_y: layer.y,
            shift: crate::desktop::theme::scale_i32(shift),
            start: sys::uptime_ms(), duration, action,
        };
        self.fades.push(f);
        self.step_fades();
        true
    }

    /// A layer without a window goes. Removes it now or after the fade.
    pub(super) fn fade_out_layer(&mut self, layer: u32) {
        if !self.fade_layer(layer, Action::Close, 0, CLOSE_MS) {
            self.compositor.remove_layer(layer);
        }
    }

    /// Returns true while any window is still moving.
    fn step_fades(&mut self) -> bool {
        let now = sys::uptime_ms();
        let enabled = self.frame_budget.controls_enabled();
        let mut i = 0;
        while i < self.fades.len() {
            let f = self.fades[i];
            let entering = f.action == Action::Open;
            let age = now.wrapping_sub(f.start);
            // The user may grab a window before it has settled.
            let moved = self.compositor.get_layer(f.layer)
                .is_none_or(|l| l.x != f.x || l.y != f.drawn_y)
                || self.resting_place(&f) != (f.x, f.y);
            if moved || !enabled || age >= f.duration {
                self.fades.remove(i);
                self.end_fade(f);
                continue;
            }
            let (opacity, away) = fade(age, f.duration, f.shift, entering);
            self.fades[i].drawn_y = f.y + away;
            if f.y + away != f.drawn_y {
                self.compositor.move_layer(f.layer, f.x, f.y + away);
            }
            self.compositor.set_layer_opacity(f.layer, opacity);
            i += 1;
        }
        !self.fades.is_empty()
    }

    pub(crate) fn transforming(&self) -> bool {
        self.transition.is_some()
    }

    pub(super) fn finish_transition(&mut self) {
        let Some(t) = self.transition.take() else {
            return;
        };
        self.compositor.set_layer_mesh(t.layer, &[]);
        self.compositor.add_damage(t.damage);
        match t.action {
            Action::Open => {}
            Action::Hide => self.compositor.move_layer(t.layer, -10000, -10000),
            Action::Close => self.compositor.remove_layer(t.layer),
        }
    }

    fn start_transition(&mut self, idx: usize, action: Action) -> bool {
        let id = self.windows[idx].layer_id;
        // A single mesh bounds the cost of closing a whole window group.
        if self.transition.is_some_and(|t| t.layer == id) {
            self.finish_transition();
        }
        let win = &self.windows[idx];
        if self.fullscreen_window.is_some() || win.is_borderless()
            || win.fullscreen
            || win.owner_tid == 0
            || !self.frame_budget.enabled()
            || !self.compositor.gpu_available()
            || self.compositor.outputs.len() != 1
        {
            return false;
        }
        let Some(layer) = self.compositor.get_layer(id) else {
            return false;
        };
        if !layer.visible || layer.is_vram || !layer.shm_ptr.is_null() || layer.pixels.is_empty() {
            return false;
        }
        let b = layer.bounds();
        if b.width < 64
            || b.height < 48
            || b.clip_to_screen(self.screen_width, self.screen_height)
                .is_empty()
        {
            return false;
        }
        let (tx, ty) = self.dock_point(self.windows[idx].owner_tid);
        let damage = layer
            .damage_bounds()
            .union(&Rect::new(tx - 2, ty, 4, 1))
            .expand(1)
            .clip_to_screen(self.screen_width, self.screen_height);
        self.finish_transition();
        self.transition = Some(Transition {
            layer: id,
            bounds: b,
            damage,
            target: [tx as f32, ty as f32],
            start: sys::uptime_ms(),
            action,
        });
        self.compositor.add_damage(damage);
        true
    }

    pub(crate) fn tick_transition(&mut self) -> bool {
        if let Some(menu) = self.menu_bar.opened.take() {
            self.fade_layer(menu, Action::Open, MENU_SHIFT, MENU_MS);
        }
        self.step_preview() | self.step_flights() | self.step_fades() | self.step_transition()
    }

    fn step_transition(&mut self) -> bool {
        let Some(t) = self.transition else {
            return false;
        };
        let age = sys::uptime_ms().wrapping_sub(t.start);
        let b = t.bounds;
        let stable = self.compositor.get_layer(t.layer).is_some_and(|l| {
            l.visible && l.x == b.x && l.y == b.y && l.width == b.width && l.height == b.height
        });
        if !stable
            || !self.frame_budget.enabled()
            || !self.compositor.gpu_available()
            || self.compositor.outputs.len() != 1
            || age >= DURATION_MS
        {
            self.finish_transition();
            return false;
        }
        let time = age as f32 / DURATION_MS as f32;
        let progress = if t.action == Action::Open {
            1.0 - time
        } else {
            time
        };
        let rows = funnel(
            [b.x as f32, b.y as f32, b.width as f32, b.height as f32],
            t.target,
            progress,
        );
        self.compositor.set_layer_mesh(t.layer, &rows);
        self.compositor.add_damage(t.damage);
        true
    }

    pub(super) fn open_layer(&mut self, idx: usize) {
        self.start_fade(idx, Action::Open, 10);
    }

    pub(super) fn close_layer(&mut self, idx: usize) {
        // It may still be on its way to the Dock.
        let id = self.windows[idx].layer_id;
        if self.transition.is_some_and(|t| t.layer == id) {
            self.finish_transition();
        }
        self.finish_flight_of(id);
        if !self.start_fade(idx, Action::Close, 6) {
            self.compositor.remove_layer(self.windows[idx].layer_id);
        }
    }

    pub(super) fn hide_window(&mut self, idx: usize) {
        if self.windows[idx].minimized_at.is_some() {
            return;
        }
        self.finish_fade_of(self.windows[idx].layer_id);
        // The picture takes over at once, the window itself is gone.
        if !self.start_transition(idx, Action::Hide)
            && (self.start_flight(idx, true) || !self.start_fade(idx, Action::Hide, 28))
        {
            self.compositor
                .move_layer(self.windows[idx].layer_id, -10000, -10000);
        }
        let win = &mut self.windows[idx];
        win.minimized_at = Some((win.x, win.y));
        win.x = -10000;
        win.y = -10000;
    }

    pub(super) fn restore_window(&mut self, idx: usize) {
        if let Some((x, y)) = self.windows[idx].minimized_at.take() {
            let layer = self.windows[idx].layer_id;
            if self.transition.is_some_and(|t| t.layer == layer) {
                self.finish_transition();
            }
            self.finish_fade_of(layer);
            self.finish_flight_of(layer);
            self.windows[idx].x = x;
            self.windows[idx].y = y;
            self.compositor.move_layer(layer, x, y);
            if !self.start_transition(idx, Action::Open) && !self.start_flight(idx, false) {
                self.start_fade(idx, Action::Open, 28);
            }
        }
    }
}
