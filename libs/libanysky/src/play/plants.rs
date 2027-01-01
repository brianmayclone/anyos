//! The list of all buildings: which of them are shown, and what can be done
//! from there.

use alloc::vec::Vec;

use super::act::{Tool, Window, GROUPS};
use super::session::Session;
use crate::rules::mood::Lack;
use crate::rules::world::Building;
use crate::rules::land::high;
use crate::rules::{goals, Command, Kind, World};
use crate::view::camera::Camera;
use crate::view::plates::{GREEN, INK};

/// Rows in the window at once.
pub const ROWS: usize = 8;
/// What can be shown: all, those with trouble, those that are off, and then
/// the groups of the tools.
pub const ALL: usize = 0;
pub const TROUBLE: usize = 1;
pub const OFF: usize = 2;
pub const FILTERS: usize = 3 + GROUPS.len();

pub fn filter_name(filter: usize) -> &'static str {
    match filter {
        ALL => "Alle",
        TROUBLE => "Störungen",
        OFF => "Aus",
        n => GROUPS[(n - 3) % GROUPS.len()].name,
    }
}

/// Where a kind stands among the tools, so that the list has their order.
fn rank(kind: Kind) -> (usize, usize) {
    GROUPS.iter().enumerate().find_map(|(g, group)| Some((g, group.tools.iter().position(|t| *t == Tool::Build(kind))?))).unwrap_or((GROUPS.len(), 0))
}

/// How high above a house its sign hangs.
pub(super) const SIGN: f32 = 2.6;

/// The middle of a building on the ground.
pub(super) fn middle(world: &World, b: &Building) -> [f32; 3] {
    let [w, h] = b.size();
    [b.x as f32 + w as f32 / 2.0, high(world.floor(b)), b.y as f32 + h as f32 / 2.0]
}

impl Session {
    /// The buildings of this isle that pass the filter, kinds side by side.
    pub fn listed(&self, filter: usize) -> Vec<u16> {
        let w = &self.world;
        let mut list: Vec<_> = w.all().map(|(n, b)| (rank(b.kind), n, b.on)).filter(|&((group, _), n, on)| match filter {
            ALL => true,
            TROUBLE => (on || w.fusion_locked(n)) && goals::trouble(w, n).is_some(),
            OFF => !on,
            f => group == f - 3,
        }).collect();
        list.sort_unstable();
        list.into_iter().map(|t| t.1).collect()
    }

    /// Whether all in the list may be switched together. Not where it would
    /// stop the whole isle.
    pub fn together(&self) -> bool {
        self.filter >= OFF
    }

    /// The first row shown. The list may have become shorter meanwhile.
    pub fn first_row(&self, count: usize) -> usize {
        self.row_at.min(count.saturating_sub(ROWS))
    }

    pub(super) fn show_filter(&mut self, filter: usize) {
        (self.filter, self.row_at) = (filter % FILTERS, 0);
    }

    pub(super) fn scroll(&mut self, by: i32) {
        let count = self.listed(self.filter).len();
        let at = self.first_row(count).saturating_add_signed(by as isize);
        self.row_at = at;
        self.row_at = self.first_row(count);
    }

    /// Whether the wheel belongs to the list and not to the camera.
    pub(super) fn scrolls(&self) -> bool {
        self.window == Some(Window::Plants) && self.spots.iter().any(|s| s.0.has(self.mouse))
    }

    /// Close the window and look at this building.
    pub(super) fn go_to(&mut self, n: u16) {
        let Some(b) = self.world.building(n) else { return };
        self.cam.goal.0 = middle(&self.world, b);
        self.cam.goal.3 = self.cam.goal.3.min(22.0);
        (self.chosen, self.window, self.tool) = (Some(n), None, None);
    }

    /// Close the window, mark the houses that go without this and show them all.
    pub(super) fn seek(&mut self, lack: Option<Lack>) {
        self.sought = lack;
        let Some(lack) = lack else { return };
        (self.chosen, self.window, self.tool) = (None, None, None);
        let spots: Vec<_> = self.world.lacking(lack).into_iter().filter_map(|n| self.world.building(n)).map(|b| middle(&self.world, b)).collect();
        let Some(first) = spots.first() else { return };
        let (lo, hi) = spots.iter().fold((*first, *first), |(lo, hi), p| ([0, 1, 2].map(|i| lo[i].min(p[i])), [0, 1, 2].map(|i| hi[i].max(p[i]))));
        let mut cam = Camera::new();
        (cam.at, cam.turn, cam.tilt, cam.far, cam.size) = ([0, 1, 2].map(|i| (lo[i] + hi[i]) / 2.0), self.cam.goal.1, self.cam.goal.2, 22.0, self.cam.size);
        let (mid, k, [w, h]) = (cam.at, self.scale, cam.size);
        // What the stock, the plate above and the tools leave free.
        let (left, right, top, low) = (205.0 * k, w - 20.0 * k, 225.0 * k, h - 170.0 * k);
        // Back until the signs above all of them lie in there.
        loop {
            cam.at = mid;
            if let Some(at) = cam.screen(mid).and_then(|[x, y]| cam.plane(mid[1], x + (w - left - right) / 2.0, y + (h - top - low) / 2.0)) {
                cam.at = [at[0], mid[1], at[1]];
            }
            let fits = spots.iter().all(|p| cam.screen([p[0], p[1] + SIGN, p[2]]).is_some_and(|[x, y]| x > left && x < right && y > top && y < low));
            if fits || cam.far > 90.0 {
                break;
            }
            cam.far *= 1.08;
        }
        (self.cam.goal.0, self.cam.goal.3) = (cam.at, cam.far);
    }

    /// Switch everything in the list on or off.
    pub(super) fn switch_listed(&mut self, on: bool) {
        if !self.together() {
            return;
        }
        let mut count = 0;
        for building in self.listed(self.filter) {
            if self.world.building(building).is_some_and(|b| b.kind.switched() && b.on != on) {
                count += u32::from(self.world.run(Command::Switch { building }).is_ok());
            }
        }
        if count > 0 {
            self.toast(say!("{} Gebäude {}", count, if on { "angeschaltet" } else { "angehalten" }), if on { GREEN } else { INK });
        }
    }
}
