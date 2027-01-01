//! Screen lock. The sign-in program asks for the password of the session's
//! user. Until it reports success, only its window is drawn and only its
//! window receives input. If it ends in any other way, it starts again.
use super::window::{EVENT_FULLSCREEN_EXIT, EVENT_KEY_DOWN, EVENT_KEY_UP};
use super::Desktop;
use crate::keys::encode_scancode;
use anyos_std::{power, process, println, sys};

const LOGIN: &str = "/System/login";
/// Exit code of the sign-in program after the right password
const UNLOCKED: u32 = 0x4C4B;
/// Sleep comes after the lock has been drawn, but does not depend on it.
const DRAWN_MS: u32 = 400;
const PATIENCE_MS: u32 = 4000;
const RETRY_MS: u32 = 500;

pub(crate) struct Lock {
    /// Sign-in program, or 0 while none runs
    tid: u32,
    since: u32,
    /// When its window was first there
    window: Option<u32>,
    sleep: bool,
    focus: Option<u32>,
}

fn start() -> u32 {
    let tid = process::spawn(LOGIN, "login lock");
    if tid == u32::MAX { 0 } else { tid }
}

impl Desktop {
    pub(crate) fn locked(&self) -> bool {
        self.lock.is_some()
    }
    /// May this window be seen and used now?
    pub(crate) fn window_allowed(&self, owner_tid: u32) -> bool {
        self.lock.as_ref().is_none_or(|l| l.tid != 0 && l.tid == owner_tid)
    }
    pub(crate) fn focus_allowed(&self, id: u32) -> bool {
        // A hidden program does not take the keyboard from the others.
        !self.hidden_apps.quiet(self.owner_of(id))
            && (self.lock.is_none()
                || self.windows.iter().any(|w| w.id == id && self.window_allowed(w.owner_tid)))
    }

    /// Lock the session and then sleep, if that is wanted. Without a session
    /// the sign-in screen is there already.
    pub(crate) fn lock_session(&mut self, sleep: bool) {
        if !self.session {
            if sleep {
                power::sleep();
            }
            return;
        }
        if let Some(lock) = &mut self.lock {
            lock.sleep |= sleep;
            return;
        }
        if let Some(id) = self.fullscreen_window {
            self.push_event(id, [EVENT_FULLSCREEN_EXIT, 0, 0, 0, 0]);
            self.exit_fullscreen();
        }
        if self.shortcut_overlay_visible {
            self.close_shortcut_overlay();
        }
        self.menu_bar.close_dropdown_with_compositor(&mut self.compositor);
        self.let_go();
        let focus = self.focused_window;
        self.drop_focus();
        // This also drops an accent that waits for its letter.
        anyos_std::kbd::set_layout(anyos_std::kbd::get_layout());
        println!("compositor: session locked");
        self.lock = Some(Lock { tid: start(), since: sys::uptime_ms(), window: None, sleep, focus });
        self.apply_menubar_layer_visibility();
        self.compositor.damage_all();
    }

    /// The pointer lets go of everything. For something that covers the screen
    /// and takes the input: the release of the button does not get here then,
    /// and a dragged window would follow the pointer afterwards.
    pub(super) fn let_go(&mut self) {
        if let Some((tid, window)) = self.global_drag.as_ref().map(|d| (d.source_tid, d.source_window_id)) {
            self.drag_cancel(tid, window);
        }
        self.dragging = None;
        self.resizing = None;
        self.compositor.resize_outline = None;
        self.mouse_down_capture = None;
        self.mouse_buttons = 0;
        let command = self.action_press.take().map(|(id, _)| id);
        for id in self.btn_pressed.take().map(|(id, _)| id).into_iter().chain(command) {
            self.render_titlebar(id);
        }
    }

    /// On every round of the management loop. True if something changed.
    pub(crate) fn lock_tick(&mut self) -> bool {
        let now = sys::uptime_ms();
        let Some(lock) = &mut self.lock else { return false };
        if lock.tid == 0 {
            if now.wrapping_sub(lock.since) >= RETRY_MS {
                lock.tid = start();
                lock.since = now;
            }
        } else {
            let status = process::try_waitpid(lock.tid);
            if status == UNLOCKED {
                self.unlock();
                return true;
            }
            if status != process::STILL_RUNNING {
                println!("compositor: lock screen ended ({}), starting it again", status);
                let old = core::mem::take(&mut lock.tid);
                lock.since = now;
                lock.window = None;
                self.on_process_exit(old);
                self.compositor.damage_all();
                return true;
            }
        }
        let tid = lock.tid;
        if lock.window.is_none() && tid != 0 && self.windows.iter().any(|w| w.owner_tid == tid) {
            lock.window = Some(now);
        }
        if lock.sleep {
            let drawn = lock.window.is_some_and(|t| now.wrapping_sub(t) >= DRAWN_MS);
            if drawn || now.wrapping_sub(lock.since) >= PATIENCE_MS {
                lock.sleep = false;
                power::sleep();
            }
        }
        false
    }

    pub(super) fn drop_focus(&mut self) {
        self.set_popup_parent(None);
        let Some(id) = self.focused_window.take() else { return };
        self.blur(id, None);
        self.app_cursor = None;
        self.set_cursor_shape(super::cursors::CursorShape::Arrow);
        self.compositor.set_focused_layer(None);
    }

    fn unlock(&mut self) {
        let Some(lock) = self.lock.take() else { return };
        println!("compositor: session unlocked");
        self.on_process_exit(lock.tid);
        self.power_note_unlock();
        self.apply_menubar_layer_visibility();
        self.draw_menubar();
        if let Some(id) = lock.focus.filter(|id| self.windows.iter().any(|w| w.id == *id)) {
            self.focus_window(id);
        }
        self.compositor.damage_all();
    }

    /// Keys go to the sign-in window alone, without any shortcut.
    pub(super) fn locked_key(&mut self, scancode: u32, chr: u32, mods: u32, down: bool) {
        self.current_modifiers = mods;
        self.super_held = false;
        self.super_key_solo = false;
        if let Some(id) = self.focused_window.filter(|id| self.focus_allowed(*id)) {
            let event = if down { EVENT_KEY_DOWN } else { EVENT_KEY_UP };
            self.push_event(id, [event, encode_scancode(scancode), chr, mods, 0]);
        }
    }
}
