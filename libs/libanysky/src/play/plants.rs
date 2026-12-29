//! The list of all buildings: which of them are shown, and what can be done
//! from there.

use alloc::format;
use alloc::vec::Vec;

use super::act::{Tool, Window, GROUPS};
use super::session::Session;
use crate::rules::{goals, Command, Kind};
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

impl Session {
    /// The buildings of this isle that pass the filter, kinds side by side.
    pub fn listed(&self, filter: usize) -> Vec<u16> {
        let w = &self.world;
        let mut list: Vec<_> = w.all().map(|(n, b)| (rank(b.kind), n, b.on)).filter(|&((group, _), n, on)| match filter {
            ALL => true,
            TROUBLE => on && goals::trouble(w, n).is_some(),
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
        let [w, h] = b.size();
        self.cam.goal.0 = [b.x as f32 + w as f32 / 2.0, 0.0, b.y as f32 + h as f32 / 2.0];
        self.cam.goal.3 = self.cam.goal.3.min(22.0);
        (self.chosen, self.window, self.tool) = (Some(n), None, None);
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
            self.toast(format!("{count} Gebäude {}", if on { "angeschaltet" } else { "angehalten" }), if on { GREEN } else { INK });
        }
    }
}
