// Copyright (c) 2024-2026 Christian Moeller
// SPDX-License-Identifier: MIT

//! Opens the quick search. On a busy computer it takes a moment until its
//! window is there. What the user types until then belongs to the search and
//! not to the window that still has the focus.

use alloc::vec::Vec;

use super::window::{EVENT_KEY_DOWN, EVENT_WINDOW_CLOSE};
use super::Desktop;

/// Longer than this no window is expected any more.
const START_LIMIT_MS: u32 = 5000;
const MAX_KEYS: usize = 200;
const KEY_R: u32 = 0x13;

#[derive(Default)]
pub(crate) struct QuickSearch {
    /// Thread of the search opened last, 0 if there was none or if it is
    /// still on its way from the disk.
    tid: u32,
    opened: u32,
    /// The search has no window yet.
    starting: bool,
    /// The window with the focus when the search was opened.
    before: Option<u32>,
    /// R of the shortcut is still down, so it repeats.
    repeats: bool,
    keys: Vec<[u32; 5]>,
}

impl Desktop {
    /// Open the quick search, or close the one that is open.
    pub(super) fn toggle_quick_search(&mut self) {
        let tid = self.quick_search.tid;
        if tid != 0 {
            if let Some(id) = self.windows.iter().find(|w| w.owner_tid == tid).map(|w| w.id) {
                self.push_event(id, [EVENT_WINDOW_CLOSE, 0, 0, 0, 0]);
                return;
            }
        }
        // For example while the keys repeat.
        if self.quick_search_starting() {
            return;
        }
        crate::app::disk::open_search();
        self.quick_search = QuickSearch {
            tid: 0,
            opened: anyos_std::sys::uptime_ms(),
            starting: true,
            before: self.focused_window,
            repeats: true,
            keys: Vec::new(),
        };
    }

    /// The search runs now, or it could not start: `u32::MAX`.
    pub(crate) fn quick_search_started(&mut self, tid: u32) {
        if tid == u32::MAX {
            self.quick_search.starting = false;
            self.quick_search.keys.clear();
            return;
        }
        self.quick_search.tid = tid;
        // Its window can be faster than this message.
        if let Some(idx) = self.windows.iter().position(|w| w.focused && w.owner_tid == tid) {
            self.hand_keys_to_quick_search(idx);
        }
    }

    /// False as soon as the user chose another window or it takes too long.
    fn quick_search_starting(&mut self) -> bool {
        // Its window can have the focus before anybody heard of its start.
        if self.quick_search.starting && self.quick_search.tid == 0 {
            if let Some(tid) = crate::app::disk::search() {
                self.quick_search_started(tid);
            }
        }
        let search = &mut self.quick_search;
        if search.starting
            && (search.before != self.focused_window
                || anyos_std::sys::uptime_ms().wrapping_sub(search.opened) > START_LIMIT_MS)
        {
            search.starting = false;
            search.keys.clear();
        }
        search.starting
    }

    /// Keep a key for the search that is still starting. The release of a key
    /// that was pressed before goes to the window that saw it go down.
    pub(super) fn keep_for_quick_search(&mut self, event: [u32; 5]) -> bool {
        let down = event[0] == EVENT_KEY_DOWN;
        if event[1] == KEY_R && self.quick_search.repeats {
            self.quick_search.repeats = down;
            return down;
        }
        if !self.quick_search_starting() {
            return false;
        }
        let keys = &mut self.quick_search.keys;
        if !down && !keys.iter().any(|key| key[1] == event[1]) {
            return false;
        }
        if keys.len() < MAX_KEYS {
            keys.push(event);
        }
        true
    }

    /// The window at `idx` just got the focus.
    pub(super) fn hand_keys_to_quick_search(&mut self, idx: usize) {
        let (id, owner) = (self.windows[idx].id, self.windows[idx].owner_tid);
        // Windows without a program have the owner 0.
        if self.quick_search.starting && owner != 0 && owner == self.quick_search.tid {
            self.quick_search.starting = false;
            for key in core::mem::take(&mut self.quick_search.keys) {
                self.push_event(id, key);
            }
        }
    }
}
