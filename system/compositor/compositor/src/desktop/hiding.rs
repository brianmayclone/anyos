//! Hide and show all windows of a program at once.
use super::Desktop;
use crate::ipc_protocol as proto;
use alloc::vec::Vec;

/// Where hidden windows are
const AWAY: i32 = -10000;

impl Desktop {
    /// The user hides a program. It stays hidden, whatever it opens, until the
    /// user turns to it again.
    pub(super) fn hide_app(&mut self, tid: u32) {
        if tid == 0 {
            return;
        }
        if let Some(id) = self.fullscreen_window.filter(|id| self.owner_of(*id) == tid) {
            self.push_event(id, [super::window::EVENT_FULLSCREEN_EXIT, 0, 0, 0, 0]);
            self.exit_fullscreen();
        }
        let shown: Vec<u32> = self.windows.iter()
            .filter(|w| w.owner_tid == tid && w.minimized_at.is_none()).map(|w| w.id).collect();
        for id in &shown {
            if let Some(idx) = self.windows.iter().position(|w| w.id == *id) {
                self.hide_window(idx);
            }
        }
        self.hidden_apps.hide(tid, shown);
        // Hiding a program in the background must preserve the current focus.
        let focused = self.focused_window.filter(|id| self.owner_of(*id) == tid);
        if let Some(id) = focused {
            if let Some(next) = self.next_in_focus(id) {
                self.focus_window(next);
            }
            if self.focused_window == Some(id) {
                self.drop_focus();
                self.clear_menu_focus();
                self.emit_focus_changed(0, 0);
            }
        }
    }

    /// Bring back what `hide_app` hid. True if the program was hidden.
    pub(super) fn show_app(&mut self, tid: u32) -> bool {
        let Some(windows) = self.hidden_apps.show(tid) else { return false };
        for id in windows {
            if let Some(idx) = self.windows.iter().position(|w| w.id == id) {
                self.restore_window(idx);
                self.raise_with_dialogs(id);
            }
        }
        self.ensure_top_layers();
        true
    }

    /// The user chose this window, which may be minimized or hidden.
    pub(super) fn bring_back(&mut self, id: u32) {
        self.show_app(self.owner_of(id));
        if let Some(idx) = self.windows.iter().position(|w| w.id == id) {
            self.restore_window(idx);
        }
    }

    pub(super) fn focus_app(&mut self, tid: u32) {
        let hidden = self.show_app(tid);
        let mut visible = self.windows.iter().filter(|w| {
            w.owner_tid == tid && (!hidden || w.minimized_at.is_none())
        });
        let Some(first) = visible.next() else { return };
        let id = if hidden {
            visible.rev().find(|w| w.listed_in_dock()).unwrap_or(first).id
        } else {
            first.id
        };
        if !hidden {
            self.bring_back(id);
        }
        self.focus_window(id);
    }

    /// Keep a new window off screen before its first frame is presented.
    pub(super) fn hide_new_window(&mut self, tid: u32, id: u32) {
        if !self.hidden_apps.quiet(tid) {
            return;
        }
        if let Some(idx) = self.windows.iter().position(|w| w.id == id) {
            self.put_away(idx);
            self.hidden_apps.add(tid, id);
        }
    }

    fn put_away(&mut self, idx: usize) {
        let win = &mut self.windows[idx];
        win.minimized_at = Some((win.x, win.y));
        (win.x, win.y) = (AWAY, AWAY);
        self.compositor.move_layer(win.layer_id, AWAY, AWAY);
    }

    /// Apply geometry changes to the saved position. Membership in the
    /// restore list stays unchanged for windows minimized before Hide.
    pub fn run_command(&mut self, cmd: &[u32; 5]) -> Option<(Option<super::AppIpcTarget>, [u32; 5])> {
        if self.hidden_apps.is_empty() {
            return self.handle_ipc_command(cmd);
        }
        let (tid, id) = match proto::command(cmd) {
            proto::CMD_MOVE_WINDOW | proto::CMD_SET_MAXIMIZED => (cmd[2], Some(cmd[1])),
            proto::CMD_SET_TASK_FRAME => (cmd[1], None),
            _ => return self.handle_ipc_command(cmd),
        };
        let mut saved = None;
        if self.hidden_apps.quiet(tid) {
            let mut owned = self.windows.iter_mut()
                .filter(|w| w.owner_tid == tid && id.is_none_or(|id| w.id == id));
            if let Some(win) = owned.next().filter(|_| owned.next().is_none()) {
                if let Some((x, y)) = win.minimized_at.take() {
                    (win.x, win.y) = (x, y);
                    saved = Some(win.id);
                }
            }
        }
        let answer = self.handle_ipc_command(cmd);
        if let Some(id) = saved {
            if let Some(idx) = self.windows.iter().position(|w| w.id == id) {
                self.put_away(idx);
            }
        }
        answer
    }
}
