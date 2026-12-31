//! Tabs that work on something show a small turning ring in place of their
//! icon. Only the place of the rings is painted again.

use alloc::vec::Vec;
use core::cell::Cell;

use super::super::ring;
use crate::motion;

/// Logical size of the ring.
const SIZE: u32 = 14;
const TURN_MS: u32 = 960;
/// Thirty pictures a second look smooth at this size.
const FRAME_MS: u32 = 32;

type Rect = (i32, i32, u32, u32);

#[derive(Default)]
pub struct Busy {
    tabs: Vec<bool>,
    phase: u32,
    /// Where the last picture has its rings, in the bar.
    area: Cell<Option<Rect>>,
    turned: bool,
}

impl Busy {
    pub fn any(&self) -> bool {
        self.tabs.contains(&true)
    }

    pub fn is(&self, tab: usize) -> bool {
        self.tabs.get(tab) == Some(&true)
    }

    /// Returns whether this is news.
    pub fn set(&mut self, tab: usize, busy: bool) -> bool {
        if self.is(tab) == busy {
            return false;
        }
        if self.tabs.len() <= tab {
            self.tabs.resize(tab + 1, false);
        }
        self.tabs[tab] = busy;
        true
    }

    pub fn truncate(&mut self, tabs: usize) {
        self.tabs.truncate(tabs);
    }

    pub fn advance(&mut self, now: u32) -> motion::Step {
        let active = self.any() && motion::enabled();
        let phase = if active { now % TURN_MS / FRAME_MS * (1000 * FRAME_MS / TURN_MS) } else { 0 };
        self.turned |= self.phase != phase && self.area.get().is_some();
        self.phase = phase;
        motion::Step { changed: false, active }
    }

    /// The part to paint again since the last picture.
    pub fn changed_part(&self) -> Option<Rect> {
        self.area.get().filter(|_| self.turned)
    }

    pub fn painted(&mut self) {
        self.turned = false;
    }

    pub fn begin_picture(&self) {
        self.area.set(None);
    }

    /// Paints the ring of a tab in the middle of its height. `at` is the place
    /// from the corner of the bar. Returns the width it took.
    pub fn draw(&self, surface: &crate::draw::Surface, bar: (i32, i32), at: (i32, i32), tab_h: u32, color: u32) -> i32 {
        let size = crate::theme::scale(SIZE);
        let (x, y) = (at.0, at.1 + (tab_h as i32 - size as i32) / 2);
        ring::draw(surface, bar.0 + x, bar.1 + y, size, color, self.phase, 690);
        let scale = crate::theme::scale_factor() as i32;
        let (left, top) = (x * 100 / scale - 1, y * 100 / scale - 1);
        let (right, bottom) = (left + SIZE as i32 + 3, top + SIZE as i32 + 3);
        let (x0, y0, x1, y1) = self.area.get().map_or((left, top, right, bottom), |(x, y, w, h)|
            (left.min(x), top.min(y), right.max(x + w as i32), bottom.max(y + h as i32)));
        self.area.set(Some((x0, y0, (x1 - x0) as u32, (y1 - y0) as u32)));
        size as i32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rests_without_work_and_repaints_only_its_ring() {
        let mut busy = Busy::default();
        assert!(!busy.advance(500).active && busy.changed_part().is_none());
        assert!(!busy.set(2, false) && busy.set(2, true) && !busy.set(2, true));
        assert!(busy.advance(500).active);
        // It was never painted, for example in a tab that is scrolled away.
        assert!(busy.changed_part().is_none());
        busy.area.set(Some((10, 4, 17, 17)));
        busy.advance(501);
        assert!(busy.changed_part().is_none());
        busy.advance(533);
        assert_eq!(busy.changed_part(), Some((10, 4, 17, 17)));
        busy.painted();
        assert!(busy.changed_part().is_none());
        busy.truncate(2);
        assert!(!busy.any() && !busy.advance(600).active);
    }
}
