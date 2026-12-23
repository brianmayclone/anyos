//! Windows of one program inside a window of another, as in a browser view.
//!
//! The kernel knows the relation and the place. The compositor follows the
//! containing window: same position, clipped to its area, directly above it.

use super::theme::scale_i32;
use super::window::{title_bar_height, WIN_FLAG_ALWAYS_ON_TOP};
use super::Desktop;
use crate::compositor::Rect;

#[derive(Clone, Copy, PartialEq)]
pub(super) struct Embedded {
    /// Containing window, 0 while it is unknown.
    pub parent: u32,
    /// Visible part in desktop coordinates. Empty while hidden.
    pub clip: Rect,
    /// False if the mouse reaches the window below.
    pub input: bool,
}

const HIDDEN: Rect = Rect { x: 0, y: 0, width: 0, height: 0 };

/// Program coordinates at its own scale to desktop pixels.
fn pixels(value: i32, scale: u32) -> i32 {
    let logical = i64::from(value) * 100;
    scale_i32(logical.div_euclid(i64::from(scale.max(100))) as i32)
}

impl Desktop {
    pub(super) fn set_embedded(&mut self, tid: u32, inside: bool) {
        let mut owned = self.windows.iter().enumerate().filter(|(_, w)| w.owner_tid == tid && tid != 0);
        let Some((idx, _)) = owned.next() else { return };
        if owned.next().is_some() || self.windows[idx].embedded.is_some() == inside {
            return;
        }
        let layer = self.windows[idx].layer_id;
        let clip = inside.then_some(HIDDEN);
        self.windows[idx].embedded = inside.then_some(Embedded { parent: 0, clip: HIDDEN, input: false });
        self.compositor.clip_layer(layer, clip);
        if let Some(i) = self.compositor.layer_index(layer) {
            self.compositor.layers[i].has_shadow = !inside;
        }
    }

    /// Bring embedded windows to the place their containing window gives them.
    pub(crate) fn follow_embedded(&mut self) {
        for idx in 0..self.windows.len() {
            if self.windows[idx].embedded.is_some() {
                self.follow(idx);
            }
        }
    }

    fn follow(&mut self, idx: usize) {
        let place = anyos_std::process::embedded_placement(self.windows[idx].owner_tid);
        let win = &self.windows[idx];
        let (id, old) = (win.id, win.embedded);
        let parent = place.and_then(|p| {
            self.windows.iter().find(|w| w.owner_tid == p.parent_host && w.id != id && p.parent_host != 0)
        });
        let (Some(place), Some(parent)) = (place, parent) else {
            return self.place_embedded(idx, Embedded { parent: 0, clip: HIDDEN, input: false }, None);
        };
        let above = parent.id;
        let bar = if parent.is_borderless() { 0 } else { title_bar_height() as i32 };
        let origin = (parent.x, parent.y + bar);
        let content = Rect::new(origin.0, origin.1, parent.content_width, parent.content_height);
        let [ax, ay, aw, ah] = place.area.map(|v| pixels(v, place.area_scale));
        let area = Rect::new(origin.0 + ax, origin.1 + ay, aw.max(0) as u32, ah.max(0) as u32);
        let clip = if parent.minimized_at.is_some() || self.windows[idx].minimized_at.is_some() {
            HIDDEN
        } else {
            let outer = parent.embedded.map_or(content, |e| e.clip.intersect(&content).unwrap_or(HIDDEN));
            area.intersect(&outer).unwrap_or(HIDDEN)
        };
        let [x, y] = place.at.map(|v| pixels(v, place.scale));
        self.place_embedded(idx, Embedded { parent: above, clip, input: place.input != 0 }, Some((area.x + x, area.y + y)));
        // Join the stack of the containing window without taking the focus.
        if old.is_some_and(|e| e.parent != above) {
            let top = self.windows.iter().rev()
                .find(|w| w.flags & WIN_FLAG_ALWAYS_ON_TOP == 0).map(|w| w.id);
            let front = self.focused_window.or(top).unwrap_or(above);
            self.raise_with_dialogs(above);
            self.raise_with_dialogs(front);
            self.ensure_top_layers();
        }
    }

    fn place_embedded(&mut self, idx: usize, state: Embedded, at: Option<(i32, i32)>) {
        let win = &mut self.windows[idx];
        let layer = win.layer_id;
        let moved = at.filter(|p| win.minimized_at.is_none() && *p != (win.x, win.y));
        if let Some((x, y)) = moved {
            (win.x, win.y) = (x, y);
        }
        let changed = win.embedded.map(|e| e.clip) != Some(state.clip);
        win.embedded = Some(state);
        if let Some((x, y)) = moved {
            self.compositor.move_layer(layer, x, y);
        }
        if changed {
            self.compositor.clip_layer(layer, Some(state.clip));
        }
    }
}
