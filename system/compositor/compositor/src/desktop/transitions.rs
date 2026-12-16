//! Window lifetime stays independent of visual transitions. Only the
//! compositor's own pixels may outlive a closed client's IPC mapping.
use super::motion::{funnel, DURATION_MS};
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

impl Desktop {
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
        let cx = self.screen_width as i32 / 2;
        let cy = self.screen_height as i32 / 2;
        let (tx, ty) = match self.dock_area.map(|(_, edge, _)| edge) {
            Some(1) => (3, cy),
            Some(2) => (self.screen_width as i32 - 3, cy),
            _ => (cx, self.screen_height as i32 - 3),
        };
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
        self.start_transition(idx, Action::Open);
    }

    pub(super) fn close_layer(&mut self, idx: usize) {
        if !self.start_transition(idx, Action::Close) {
            self.compositor.remove_layer(self.windows[idx].layer_id);
        }
    }

    pub(super) fn hide_window(&mut self, idx: usize) {
        if self.windows[idx].minimized_at.is_some() {
            return;
        }
        if !self.start_transition(idx, Action::Hide) {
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
            self.windows[idx].x = x;
            self.windows[idx].y = y;
            self.compositor.move_layer(layer, x, y);
            self.open_layer(idx);
        }
    }
}
