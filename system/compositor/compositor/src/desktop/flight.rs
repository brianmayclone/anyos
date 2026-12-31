//! Minimizing without a shader: a picture of the window shrinks on its way to
//! the program's icon in the Dock and grows back from there.
use super::motion::{ease, settle};
use super::snap_zones::{between, shrink};
use super::{theme, Desktop};
use crate::compositor::Rect;
use alloc::vec::Vec;
use anyos_std::sys;

const FLIGHT_MS: u32 = 220;
/// Size at the Dock in logical pixels. The picture is almost invisible there.
const LANDED: u32 = 40;
const MAX_FLIGHTS: usize = 3;

pub(super) struct Flight {
    /// The window's own layer. It is invisible while the picture flies back.
    window: u32,
    picture: u32,
    pixels: Vec<u32>,
    home: Rect,
    dock: Rect,
    start: u32,
    leaving: bool,
}

/// How visible the picture is, `away` from 0 at home to 1 at the Dock.
fn opacity(away: f32) -> u8 {
    let gone = ((away - 0.35) / 0.65).clamp(0.0, 1.0);
    (255.0 * (1.0 - gone * gone)) as u8
}

impl Desktop {
    /// The Dock reports the places of its icons along its edge.
    /// Without a program it starts a new list.
    pub(super) fn set_dock_slot(&mut self, owner: u32, along: u32) {
        if owner == 0 {
            self.dock_slots.clear();
        } else if self.dock_slots.len() < 256 {
            self.dock_slots.push((owner, theme::scale_i32(along.min(16384) as i32)));
        }
    }

    /// The point at the Dock's edge that belongs to a program.
    pub(super) fn dock_point(&self, owner: u32) -> (i32, i32) {
        let (width, height) = (self.screen_width as i32, self.screen_height as i32);
        let along = self.dock_slots.iter().find(|slot| slot.0 == owner).map(|slot| slot.1);
        let inset = |size: u32| theme::scale_i32(size as i32) / 2;
        match self.dock_area {
            Some((_, 1, size)) => (inset(size), along.unwrap_or(height / 2).min(height - 1)),
            Some((_, 2, size)) => (width - inset(size), along.unwrap_or(height / 2).min(height - 1)),
            Some((_, _, size)) => (along.unwrap_or(width / 2).min(width - 1), height - inset(size)),
            None => (along.unwrap_or(width / 2).min(width - 1), height - 3),
        }
    }

    pub(super) fn start_flight(&mut self, idx: usize, leaving: bool) -> bool {
        self.finish_flight_of(self.windows[idx].layer_id);
        let win = &self.windows[idx];
        let (window, owner) = (win.layer_id, win.owner_tid);
        if win.is_borderless() || win.fullscreen || owner == 0 || self.fullscreen_window.is_some()
            || self.flights.len() >= MAX_FLIGHTS || !self.frame_budget.controls_enabled()
        {
            return false;
        }
        let Some(layer) = self.compositor.get_layer(window) else { return false };
        let home = layer.bounds();
        if !layer.visible || layer.is_vram || !layer.shm_ptr.is_null()
            || layer.pixels.len() != home.width as usize * home.height as usize || home.is_empty()
        {
            return false;
        }
        let mut pixels = Vec::new();
        if pixels.try_reserve_exact(layer.pixels.len()).is_err() {
            return false;
        }
        pixels.extend_from_slice(&layer.pixels);
        let (x, y) = self.dock_point(owner);
        let long = theme::scale(LANDED).max(1);
        let (w, h) = if home.width >= home.height {
            (long, (long * home.height / home.width).max(1))
        } else {
            ((long * home.width / home.height).max(1), long)
        };
        let dock = Rect::new(x - w as i32 / 2, y - h as i32 / 2, w, h);
        let first = if leaving { home } else { dock };
        let picture = self.compositor.add_layer(first.x, first.y, first.width, first.height, false);
        self.compositor.place_below(picture, window);
        if let Some(layer) = self.compositor.get_layer_mut(picture) {
            layer.has_shadow = true;
        }
        if !leaving {
            self.compositor.set_layer_opacity(window, 0);
        }
        let start = sys::uptime_ms();
        let flight = Flight { window, picture, pixels, home, dock, start, leaving };
        self.draw_flight(&flight, if leaving { 0.0 } else { 1.0 });
        self.flights.push(flight);
        true
    }

    fn draw_flight(&mut self, f: &Flight, away: f32) {
        let at = between(f.home, f.dock, away);
        self.compositor.move_layer(f.picture, at.x, at.y);
        self.compositor.resize_layer(f.picture, at.width, at.height);
        if let Some(pixels) = self.compositor.layer_pixels(f.picture) {
            shrink(&f.pixels, (f.home.width, f.home.height), pixels, (at.width, at.height));
        }
        self.compositor.set_layer_opacity(f.picture, opacity(away));
        self.compositor.mark_layer_dirty(f.picture);
    }

    pub(super) fn step_flights(&mut self) -> bool {
        let now = sys::uptime_ms();
        let flights = core::mem::take(&mut self.flights);
        for f in flights {
            let age = now.wrapping_sub(f.start);
            // Moved or closed meanwhile: the real window counts.
            let stays = f.leaving || self.compositor.get_layer(f.window).is_some_and(|l| l.bounds() == f.home);
            if age >= FLIGHT_MS || !stays || !self.frame_budget.controls_enabled() {
                self.end_flight(f);
                continue;
            }
            let t = age as f32 / FLIGHT_MS as f32;
            self.draw_flight(&f, if f.leaving { ease(t) } else { 1.0 - settle(t) });
            self.flights.push(f);
        }
        !self.flights.is_empty()
    }

    fn end_flight(&mut self, f: Flight) {
        self.compositor.remove_layer(f.picture);
        if !f.leaving {
            self.compositor.set_layer_opacity(f.window, 255);
        }
    }

    pub(super) fn finish_flight_of(&mut self, window: u32) {
        while let Some(i) = self.flights.iter().position(|f| f.window == window) {
            let f = self.flights.remove(i);
            self.end_flight(f);
        }
    }

    pub(super) fn finish_flights(&mut self) {
        while let Some(f) = self.flights.pop() {
            self.end_flight(f);
        }
    }
}
