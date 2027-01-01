//! Opening and closing windows, also when a program ended without closing them.

use alloc::collections::VecDeque;
use alloc::string::String;
use alloc::vec::Vec;
use anyos_std::println;

use crate::compositor::Rect;
use crate::desktop::Desktop;
use crate::desktop::theme::*;
use crate::desktop::window::{
    WIN_FLAG_BORDERLESS, WIN_FLAG_SHADOW, WindowInfo, menubar_height, title_bar_height,
};

impl Desktop {
    pub(in crate::desktop) fn clear_menu_focus(&mut self) {
        if self.menu_bar.on_focus_change(None, false) {
            self.draw_menubar();
            self.compositor.add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
        }
    }

    /// Create a new window.
    pub fn create_window(
        &mut self,
        title: &str,
        x: i32,
        y: i32,
        content_w: u32,
        content_h: u32,
        flags: u32,
        owner_tid: u32,
    ) -> u32 {
        let id = self.next_window_id;
        self.next_window_id += 1;

        let borderless = flags & WIN_FLAG_BORDERLESS != 0;
        let full_h = if borderless {
            content_h
        } else {
            content_h + title_bar_height()
        };

        let force_shadow = flags & WIN_FLAG_SHADOW != 0;
        // Client windows are never assumed opaque — borderless windows (dock, overlays)
        // may have transparent pixels, and the compositor cannot know at creation time.
        // Only compositor-internal layers (background, menubar) should be explicitly opaque.
        let layer_id = self.compositor.add_layer(x, y, content_w, full_h, false);

        if !borderless || force_shadow {
            if let Some(layer) = self.compositor.get_layer_mut(layer_id) {
                layer.rounded_frame = !borderless;
                layer.has_shadow = true;
            }
        }

        let win = WindowInfo {
            id,
            layer_id,
            pending_title: Vec::new(),
            commands: Vec::new(),
            command_generation: 0,
            startup_resize: None,
            title: String::from(title),
            x,
            y,
            content_width: content_w,
            content_height: content_h,
            flags,
            owner_tid,
            events: VecDeque::with_capacity(32),
            focused: false,
            minimized_at: None,
            saved_bounds: None,
            least: (0, 0),
            maximized: false,
            shm_id: 0,
            shm_ptr: core::ptr::null_mut(),
            shm_width: 0,
            shm_height: 0,
            needs_frame_ack: false,
            modal_owner: 0,
            owner_usable: false,
            disabled: false,
            embedded: None,
            surface: None,
            fullscreen: false,
            fullscreen_capable: false,
            keeps_escape: false,
            saved_bounds_fs: None,
            snapped: false,
            home: None,
            saved_flags_fs: 0,
            shortcut_slot: 0,
        };

        self.windows.push(win);
        self.assign_fkey_slot(id);
        self.focus_window(id);

        id
    }

    /// Destroy a window.
    pub fn destroy_window(&mut self, id: u32) {
        if self.fullscreen_window == Some(id) {
            self.exit_fullscreen();
        }
        self.cancel_title_action(id);
        if self.btn_hover.is_some_and(|(wid, _)| wid == id) {
            self.btn_hover = None;
        }
        for btn in 0..3 {
            self.btn_anims.remove(button_anim_id(id, btn));
        }
        self.release_fkey_slot(id);
        // Cancel any drag rooted at this window before tearing it down.
        self.drag_cancel_for_window(id);
        if self.dragging.as_ref().is_some_and(|drag| drag.window_id == id) {
            self.dragging = None;
        }
        if let Some(idx) = self.windows.iter().position(|w| w.id == id) {
            // A window inside this one cannot keep the focus. One that ends
            // itself returns it to the window that contains it.
            let focused = self.focused_window.filter(|f| self.containers(*f).contains(&id));
            if let Some(inner) = focused.filter(|f| *f != id) {
                self.blur(inner, Some(id));
            }
            let around = self.windows[idx].embedded.map(|e| e.parent);
            // Clear modal_owner on any windows that reference the destroyed window.
            for w in &mut self.windows {
                if w.modal_owner == id {
                    w.modal_owner = 0;
                }
            }
            self.hidden_apps.closed(self.windows[idx].owner_tid, id);
            self.close_layer(idx);
            // Leaving full screen above still reads the surface. Release it
            // only now, also for the windows of a process that has ended.
            let shm_id = self.windows.remove(idx).shm_id;
            if shm_id != 0 && !self.windows.iter().any(|w| w.shm_id == shm_id) {
                anyos_std::ipc::shm_unmap(shm_id);
            }
            if self.dock_area.is_some_and(|(dock_id, _, _)| dock_id == id) {
                self.dock_area = None;
                self.publish_work_area();
            }

            self.menu_bar.remove_menu(id);

            if self.popup_parent == Some(id) {
                self.popup_parent = None;
            }
            if focused.is_some() {
                self.focused_window = None;
                self.app_cursor = None;
                if matches!(self.current_cursor, crate::desktop::cursors::CursorShape::Hidden | crate::desktop::cursors::CursorShape::Transparent) {
                    self.set_cursor_shape(crate::desktop::cursors::CursorShape::Arrow);
                }
                self.compositor.set_focused_layer(None);
                // A menu or dialog gives the focus back to the window it belongs to.
                let around = around.or(self.popup_parent)
                    .filter(|p| self.windows.iter().any(|w| w.id == *p && w.minimized_at.is_none()));
                if let Some(next_id) = around.or_else(|| self.next_in_focus(id)).or(self.windows.last().map(|w| w.id)) {
                    self.focus_window(next_id);
                } else {
                    self.clear_menu_focus();
                }
            }
            // Refresh shortcut overlay if it's open
            if self.shortcut_overlay_visible {
                self.render_shortcut_overlay();
            }
        }
    }

    /// Destroy all windows owned by a given thread (process exit cleanup).
    pub fn on_process_exit(&mut self, tid: u32) {
        // If the exiting process owns the fullscreen window, exit fullscreen first
        if let Some(fs_id) = self.fullscreen_window {
            if self
                .windows
                .iter()
                .any(|w| w.id == fs_id && w.owner_tid == tid)
            {
                self.exit_fullscreen();
            }
        }
        // Tear down any drag whose source belongs to the exiting process,
        // so the target doesn't keep dangling DRAG_ENTER state.
        self.drag_cancel_for_tid(tid);

        let window_ids: Vec<u32> = self
            .windows
            .iter()
            .filter(|w| w.owner_tid == tid)
            .map(|w| w.id)
            .collect();
        if let Some(id) = self.focused_window.filter(|id| window_ids.contains(id)) {
            self.typing.ended(id, anyos_std::sys::uptime_ms());
        }
        for id in window_ids {
            self.destroy_window(id);
        }
        // A windowless owner can exit without sending REMOVE_STATUS_ICON.
        // Reclaim its slots as part of normal exit and crash recovery.
        let before = self.menu_bar.status_icons.len();
        self.menu_bar.status_icons.retain(|icon| icon.owner_tid != tid);
        if self.menu_bar.status_icons.len() != before {
            self.menu_bar.recompute_status_positions(self.screen_width);
            self.draw_menubar();
            self.compositor.add_damage(Rect::new(0, 0, self.screen_width, menubar_height() + 1));
        }
        self.clipboard_replies.remove(tid);
        self.app_subs.retain(|(t, _)| *t != tid);
        // A new program can get the same number.
        self.hidden_apps.show(tid);
    }

    /// Somebody has signed in or out.
    pub(crate) fn set_session(&mut self, session: bool) {
        #[cfg(all(feature = "desktop-proof", not(test)))]
        self.compositor.finish_photo(false);
        self.session = session;
        self.typing.restart(session);
    }

    /// Before a key goes to the window in front. The kernel reports the end of a
    /// program later than it ends, and until then its window would take the key.
    /// Several programs can end together, so the next window is checked as well.
    pub(crate) fn may_type(&mut self, key: u32, chr: u32, mods: u32, down: bool) -> bool {
        for _ in 0..if self.session { self.windows.len() } else { 0 } {
            let front = self.focused_window.and_then(|id| self.windows.iter().find(|w| w.id == id));
            let Some(tid) = front.map(|w| w.owner_tid).filter(|&tid| tid != 0 && has_ended(tid)) else { break };
            self.on_process_exit(tid);
            self.ended_early.push(tid);
        }
        if down {
            self.typing.passes(key, chr, mods, anyos_std::sys::uptime_ms())
        } else {
            self.typing.released(key)
        }
    }

    /// Safety net for crashed apps: remove windows/subscriptions whose owner TID no longer exists.
    pub fn reap_exited_processes(&mut self) -> Vec<u32> {
        self.clipboard_replies.expire();
        let mut candidate_tids: Vec<u32> = Vec::new();
        for win in &self.windows {
            if win.owner_tid != 0 && !candidate_tids.contains(&win.owner_tid) {
                candidate_tids.push(win.owner_tid);
            }
        }
        for tid in self.app_subs.iter().map(|(tid, _)| *tid).chain(self.hidden_apps.owners()) {
            if tid != 0 && !candidate_tids.contains(&tid) {
                candidate_tids.push(tid);
            }
        }

        let mut exited_tids: Vec<u32> = core::mem::take(&mut self.ended_early);
        for tid in candidate_tids {
            if has_ended(tid) {
                exited_tids.push(tid);
            }
        }

        for &tid in &exited_tids {
            println!("compositor: reaping dead app tid={}", tid);
            self.on_process_exit(tid);
        }

        exited_tids
    }
}

/// try_waitpid reserves a live process's exit status and consumes a dead one's.
/// Only the launcher should own that status.
fn has_ended(tid: u32) -> bool {
    let mut info = anyos_std::debug::ThreadInfoEx::default();
    !anyos_std::debug::thread_info_ex(tid, &mut info) || info.state == 3
}
