//! Which window has the focus, what lies on top, and the dialogs that keep a
//! window from taking input.

use alloc::vec::Vec;

use crate::compositor::Rect;
use crate::desktop::Desktop;
use crate::desktop::window::{
    EVENT_FOCUS_GAINED, EVENT_FULLSCREEN_EXIT, WIN_FLAG_DESKTOP, WIN_FLAG_NO_ACTIVATE, WindowInfo,
    menubar_height,
};

impl Desktop {
    fn leave_fullscreen_on_switch(&mut self, target: u32) {
        if let Some(active) = self.fullscreen_window {
            if !self.in_fullscreen(target) && self.windows.iter().any(|w| w.id == target) {
                self.push_event(active, [EVENT_FULLSCREEN_EXIT, 0, 0, 0, 0]);
                self.exit_fullscreen();
            }
        }
    }

    /// The window that keeps its look while a menu or list of its program, a
    /// window without a frame, has the focus.
    fn popup_parent_for(&self, id: u32) -> Option<u32> {
        let popup = self.windows.iter().find(|w| w.id == id)?;
        if !popup.is_borderless() || popup.owner_tid == 0 || popup.modal_owner != 0 {
            return None;
        }
        let parent = self.popup_parent.or(self.focused_window.map(|f| self.outermost(f)))?;
        self.windows
            .iter()
            .any(|w| w.id == parent && w.id != id && w.owner_tid == popup.owner_tid)
            .then_some(parent)
    }

    pub(crate) fn set_popup_parent(&mut self, parent: Option<u32>) {
        let old = core::mem::replace(&mut self.popup_parent, parent);
        if let Some(old) = old.filter(|_| old != parent) {
            self.render_titlebar(old);
        }
    }

    /// Show the menus of the focused window. Menus, lists and dialogs have
    /// none of their own; the menu bar then stays with their program.
    pub(crate) fn update_menu_window(&mut self, id: u32) {
        let mut shown = id;
        let mut dialog = false;
        if let Some(window) = self.windows.iter().find(|w| w.id == id && w.owner_tid != 0) {
            let owner_tid = window.owner_tid;
            let program_window = !window.is_borderless()
                && window.modal_owner == 0
                && window.listed_in_dock();
            if !self.menu_bar.has_menu(id) {
                let of_program = |w: &&WindowInfo| w.owner_tid == owner_tid && self.menu_bar.has_menu(w.id);
                let related = self
                    .windows
                    .iter()
                    .filter(of_program)
                    .find(|w| Some(w.id) == self.menu_bar.active_window_id)
                    .or_else(|| self.windows.iter().rev().find(of_program))
                    .map(|w| w.id);
                if let Some(related) = related {
                    dialog = self.popup_parent != Some(related);
                    shown = related;
                } else if program_window {
                    if let Some(program) = self.program_names.of_owner(owner_tid) {
                        self.menu_bar.set_plain_menu(id, program);
                    }
                }
            }
        }
        if self.menu_bar.on_focus_change(Some(shown), dialog) {
            self.draw_menubar();
            self.compositor
                .add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
        }
    }

    fn mark_window_focused(&mut self, idx: usize) {
        let id = self.windows[idx].id;
        self.activate_containers(id);
        self.windows[idx].focused = true;
        // A program may create its window hidden and without the focus. Once
        // it is in use it takes over the focus like any other window.
        if self.windows[idx].flags & WIN_FLAG_DESKTOP == 0 && self.windows[idx].embedded.is_none() {
            self.windows[idx].flags &= !WIN_FLAG_NO_ACTIVATE;
        }
        if self.focused_window != Some(id) {
            self.focused_window = Some(id);
            // The shell notification goes to a different channel. Preserve
            // ordering with key and pointer events on this window's queue.
            self.push_event(id, [EVENT_FOCUS_GAINED, 0, 0, 0, 0]);
            self.hand_keys_to_quick_search(idx);
        }
    }

    /// A modal dialog of this window takes the input instead of it.
    pub(crate) fn blocked_by_dialog(&self, id: u32) -> bool {
        self.dialog_of(&[id]).is_some()
    }

    /// The frontmost dialog that takes the input of one of these windows.
    fn dialog_of(&self, family: &[u32]) -> Option<u32> {
        let disabled = |id| self.windows.iter().any(|w| w.id == id && w.disabled);
        self.windows
            .iter()
            .rev()
            .filter(|w| w.modal_owner != 0 && family.contains(&w.modal_owner))
            .find(|w| !w.owner_usable || (w.minimized_at.is_none() && disabled(w.modal_owner)))
            .map(|w| w.id)
    }

    /// Relation between the only windows of two hosts, see CMD_SET_HOST_OWNER.
    pub(crate) fn set_host_owner(&mut self, tid: u32, owner_tid: u32, disabled: bool) {
        let only = |tid: u32| {
            let mut owned = self.windows.iter().enumerate().filter(|(_, w)| tid != 0 && w.owner_tid == tid);
            let first = owned.next().map(|(idx, w)| (idx, w.id));
            first.filter(|_| owned.next().is_none())
        };
        let Some((idx, id)) = only(tid) else { return };
        let owner = only(owner_tid).map_or(0, |(_, owner)| owner);
        self.windows[idx].disabled = disabled;
        if owner == id || self.windows[idx].modal_owner == owner {
            return;
        }
        self.windows[idx].modal_owner = owner;
        self.windows[idx].owner_usable = true;
        if owner != 0 {
            if self.windows[idx].shortcut_slot != 0 {
                self.release_fkey_slot(id);
                self.render_titlebar(id);
            }
            self.raise_with_dialogs(id);
            self.ensure_top_layers();
        }
    }

    /// Put a window over the middle of its owner, on the same screen.
    pub(crate) fn center_over(&mut self, idx: usize, owner: u32) {
        if self.windows[idx].minimized_at.is_some() {
            return;
        }
        let Some(below) = self.windows.iter().find(|w| w.id == owner && w.minimized_at.is_none()) else { return };
        let win = &self.windows[idx];
        let (w, h) = (win.content_width, win.full_height());
        let at = (
            below.x + (below.content_width as i32 - w as i32) / 2,
            below.y + (below.full_height() as i32 - h as i32) / 2,
        );
        let area = self.area_at(below.x + below.content_width as i32 / 2, below.y);
        let placed = crate::desktop::work_area::place(area, at, w, h, false);
        let layer = win.layer_id;
        self.windows[idx].x = placed.x;
        self.windows[idx].y = placed.y;
        self.compositor.move_layer(layer, placed.x, placed.y);
    }

    /// Focus a window (bring to front and set focused style).
    /// If the target window has a modal child, redirect focus to the modal instead.
    pub fn focus_window(&mut self, id: u32) {
        // Check if this window has a modal child — if so, redirect focus to the modal.
        // Walk the chain to find the topmost modal descendant.
        let mut target_id = id;
        for _ in 0..16 {
            // prevent infinite loops
            let family = self.containers(target_id);
            if let Some(modal_child_id) = self.dialog_of(&family) {
                target_id = modal_child_id;
            } else {
                break;
            }
        }

        if !self.focus_allowed(target_id) {
            return;
        }
        let shown = self.outermost(target_id);
        self.leave_fullscreen_on_switch(shown);
        let parent = self.popup_parent_for(shown);
        self.set_popup_parent(parent);
        if let Some(old_id) = self.focused_window {
            if old_id != target_id {
                self.blur(old_id, Some(target_id));
                // Drop the previous app's cursor override on focus change.
                self.app_cursor = None;
                if matches!(self.current_cursor, crate::desktop::cursors::CursorShape::Hidden | crate::desktop::cursors::CursorShape::Transparent) {
                    self.set_cursor_shape(crate::desktop::cursors::CursorShape::Arrow);
                }
            }
        }

        if let Some(idx) = self.windows.iter().position(|w| w.id == target_id) {
            self.mark_window_focused(idx);
            let owner_tid = self.windows[idx].owner_tid;
            let layer_id = self.windows[idx].layer_id;
            self.compositor.set_focused_layer(Some(layer_id));
            if self.windows[idx].flags & WIN_FLAG_DESKTOP == 0 {
                self.raise_with_dialogs(self.windows[idx].id);
            }

            self.ensure_top_layers();
            // Clients may be painting into SHM during focus changes. Only
            // their PRESENT messages publish content. Keep the last frame.
            if owner_tid != 0 {
                self.render_titlebar(target_id);
            } else {
                self.render_window(target_id);
            }

            self.update_menu_window(shown);

            // Broadcast focus change for Shell
            self.emit_focus_changed(self.owner_of(shown), shown);
        }
    }

    /// Focus a window without re-rendering it (used when chrome was pre-rendered).
    pub(crate) fn focus_window_no_render(&mut self, id: u32) {
        if !self.focus_allowed(id) {
            return;
        }
        let shown = self.outermost(id);
        self.leave_fullscreen_on_switch(shown);
        let parent = self.popup_parent_for(shown);
        self.set_popup_parent(parent);
        if let Some(old_id) = self.focused_window {
            if old_id != id {
                self.blur(old_id, Some(id));
                self.app_cursor = None;
                if matches!(self.current_cursor, crate::desktop::cursors::CursorShape::Hidden | crate::desktop::cursors::CursorShape::Transparent) {
                    self.set_cursor_shape(crate::desktop::cursors::CursorShape::Arrow);
                }
            }
        }

        if let Some(idx) = self.windows.iter().position(|w| w.id == id) {
            self.mark_window_focused(idx);
            let owner_tid = self.windows[idx].owner_tid;
            let layer_id = self.windows[idx].layer_id;
            self.compositor.set_focused_layer(Some(layer_id));
            if self.windows[idx].flags & WIN_FLAG_DESKTOP == 0 {
                self.raise_with_dialogs(self.windows[idx].id);
            }

            self.ensure_top_layers();
            self.compositor.mark_layer_dirty(layer_id);

            self.update_menu_window(shown);

            self.emit_focus_changed(self.owner_of(shown), shown);
        }
    }

    /// Raise a window together with its owners and their dialogs.
    ///
    /// A dialog always sits directly above its owner, but it must not cover
    /// the windows of other programs that the user brings to the front.
    pub(crate) fn raise_with_dialogs(&mut self, id: u32) {
        let links: Vec<(u32, u32)> = self
            .windows
            .iter()
            .filter(|w| w.flags & WIN_FLAG_DESKTOP == 0)
            .map(|w| (w.id, w.embedded.map_or(w.modal_owner, |e| e.parent)))
            .collect();
        for member in crate::desktop::stacking::raise_order(&links, id) {
            if let Some(idx) = self.windows.iter().position(|w| w.id == member) {
                self.compositor.raise_layer(self.windows[idx].layer_id);
                let win = self.windows.remove(idx);
                self.windows.push(win);
            }
        }
    }

    /// Re-raise always-on-top windows and the menubar, so that dropdown and
    /// context menus appear above every other window.
    pub(crate) fn ensure_top_layers(&mut self) {
        // Raise always-on-top windows above the others (includes dropdown/context
        // menu popups which are borderless + always-on-top).
        for win in &self.windows {
            if win.is_always_on_top() {
                self.compositor.raise_layer(win.layer_id);
            }
        }
        self.compositor.raise_layer(self.menubar_layer_id);
    }

    /// Get a window's event queue.
    pub fn poll_event(&mut self, window_id: u32) -> Option<[u32; 5]> {
        self.windows
            .iter_mut()
            .find(|w| w.id == window_id)
            .and_then(|w| w.events.pop_front())
    }

    /// Push an event to a window's queue.
    pub(crate) fn push_event(&mut self, window_id: u32, event: [u32; 5]) {
        if let Some(win) = self.windows.iter_mut().find(|w| w.id == window_id) {
            if win.events.len() < 256 {
                win.events.push_back(event);
            }
        }
    }

    /// The topmost visible program window besides `id`. The Dock, panels and
    /// the desktop itself lie above or below and do not take over the focus.
    pub(crate) fn next_in_focus(&self, id: u32) -> Option<u32> {
        let shell = WIN_FLAG_DESKTOP | WIN_FLAG_NO_ACTIVATE;
        self.windows.iter().rev()
            .find(|w| w.id != id && w.flags & shell == 0 && self.focus_allowed(w.id)
                && !self.blocked_by_dialog(w.id)
                && (!w.is_borderless() || (w.listed_in_dock() && !w.is_always_on_top())))
            .map(|w| w.id)
    }
}
