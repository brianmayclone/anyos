//! AVM reserves FF for PS/2 scan bytes and FE for relative mouse samples.
//! Convert anyUI's virtual keys back to their set-1 physical positions. The
//! compositor passes printable keys through as scan codes, irrespective of
//! the active host keyboard layout.
use crate::{
    app,
    viewport::{mouse_packets, PACKET_BYTES},
    App,
};
use libanyui_client as ui;

/// Both Alt keys arrive with this code. Only the modifiers differ.
const ALT: u32 = 0x38;
const ALTGR: u8 = 0xb8;

fn scan(code: u32) -> Option<u8> {
    Some(match code {
        ui::KEY_ENTER => 0x1c,
        ui::KEY_BACKSPACE => 0x0e,
        ui::KEY_TAB => 0x0f,
        ui::KEY_ESCAPE => 0x01,
        ui::KEY_SPACE => 0x39,
        ui::KEY_UP => 0xc8,
        ui::KEY_DOWN => 0xd0,
        ui::KEY_LEFT => 0xcb,
        ui::KEY_RIGHT => 0xcd,
        ui::KEY_DELETE => 0xd3,
        ui::KEY_HOME => 0xc7,
        ui::KEY_END => 0xcf,
        ui::KEY_PAGE_UP => 0xc9,
        ui::KEY_PAGE_DOWN => 0xd1,
        ui::KEY_F1..=ui::KEY_F10 => (code - ui::KEY_F1 + 0x3b) as u8,
        ui::KEY_F11 => 0x57,
        ui::KEY_F12 => 0x58,
        1..=0x7f => code as u8,
        _ => return None,
    })
}

pub fn register(win: &ui::Window, screen: ui::Canvas) {
    win.on_key_down(|e| {
        let altgr = e.keycode == ALT && e.altgr() && !app().held(ALTGR);
        if app().console.import.visible {
            if e.keycode == ui::KEY_ESCAPE {
                app().dismiss_import();
            }
            return;
        }
        if !app().console.viewing {
            // Text output of a running machine keeps its keys.
            if app().page.get() != crate::Page::Console || app().session.is_none() {
                app().page_key(e);
            }
            return;
        }
        if let Some(sc) = if altgr { Some(ALTGR) } else { scan(e.keycode) } {
            app().key(sc, true);
        }
    });
    win.on_key_up(|e| {
        if e.keycode == ALT {
            // The state tells which of the two keys is still held.
            if !e.altgr() {
                app().key(ALTGR, false);
            }
            if !e.alt() {
                app().key(ALT as u8, false);
            }
        } else if let Some(sc) = scan(e.keycode) {
            app().key(sc, false);
        }
    });
    win.on_focus(|_| {
        app().console.focused = true;
        app().console.text_due = true;
        app().choose_pointer();
    });
    win.on_blur(|_| {
        app().console.focused = false;
        app().choose_pointer();
        app().release_input();
    });
    screen.set_console_input();
    screen.on_mouse_move(|x, y| {
        app().console.hovered = true;
        app().choose_pointer();
        app().mouse(x, y, None);
    });
    screen.on_wheel(|dz| {
        // anyUI dispatches a legacy mouse-down immediately after every
        // typed wheel callback. It must not latch a guest mouse button.
        app().console.wheel_pending = true;
        if !app().console.viewing || dz == 0 {
            return;
        }
        if let Some(s) = app().session.as_ref() {
            if let Some(d) = s.display.as_ref() {
                let _ = s.send(&crate::viewport::wheel_packet(d.buttons, dz));
            }
        }
    });
    screen.on_mouse_down(move |x, y, b| {
        if core::mem::take(&mut app().console.wheel_pending) {
            return;
        }
        screen.focus();
        // The compositor sends a bit mask (left, right, middle).
        app().mouse(x, y, Some((b & 7) as u8));
    });
    screen.on_mouse_up(|x, y, _| app().mouse(x, y, Some(0)));
    screen.on_mouse_leave(|_| {
        app().console.hovered = false;
        app().choose_pointer();
        app().release_pointer();
    });
}

impl App {
    fn held(&self, scan: u8) -> bool {
        let display = self.session.as_ref().and_then(|s| s.display.as_ref());
        display.is_some_and(|d| d.keys[scan as usize])
    }

    fn key(&mut self, scan: u8, down: bool) {
        if !self.console.viewing {
            return;
        }
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let Some(d) = s.display.as_ref() else {
            return;
        };
        if !down && !d.keys[scan as usize] {
            return;
        }
        // Bit 7 in our table indicates an E0-prefixed key.
        let packet = [
            0xff,
            0xe0,
            0xff,
            (scan & 0x7f) | if down { 0 } else { 0x80 },
        ];
        if s.send(&packet[if scan >= 128 { 0 } else { 2 }..]) {
            s.display.as_mut().unwrap().keys[scan as usize] = down;
        }
    }

    pub fn guest_shortcut(&mut self, index: u32) {
        self.release_input();
        crate::shortcuts::send(index, |key, down| self.key(key, down));
        self.console.screen.focus();
    }

    fn mouse(&mut self, x: i32, y: i32, buttons: Option<u8>) {
        if !self.console.viewing {
            return;
        }
        let Some(s) = self.session.as_mut() else {
            return;
        };
        let Some(d) = s.display.as_ref() else {
            return;
        };
        let Some(viewport) = d.viewport else {
            return;
        };
        let pos = viewport.position(x, y);
        let prev = d.pointer.unwrap_or(pos);
        let mask = buttons.unwrap_or(d.buttons);
        let mut bytes = [0; PACKET_BYTES];
        if d.pointer == Some(pos) && mask == d.buttons {
            return;
        }
        let absolute = viewport.absolute(pos);
        if s.send(&absolute) && s.send(mouse_packets(&mut bytes, prev, pos, mask)) {
            let d = s.display.as_mut().unwrap();
            d.pointer = Some(pos);
            d.buttons = mask;
        }
    }

    /// Two pointers would run after each other: hide that of anyOS over a guest
    /// that shows one.
    pub fn choose_pointer(&mut self) {
        let display = self.session.as_ref().and_then(|s| s.display.as_ref());
        let hide = self.console.viewing
            && self.console.hovered
            && self.console.focused
            && display.is_some_and(|d| d.own_pointer);
        if hide != self.console.pointer_hidden {
            self.console.pointer_hidden = hide;
            if hide {
                self.win.use_software_cursor();
            } else {
                self.win.set_cursor_visible(true);
            }
        }
    }

    fn release_pointer(&mut self) {
        if let Some(s) = self.session.as_mut() {
            if let Some(d) = s.display.as_mut() {
                d.pointer = None;
                if d.buttons != 0 && s.send(&[0xfe, 0, 0, 0]) {
                    s.display.as_mut().unwrap().buttons = 0;
                }
            }
        }
    }

    pub fn release_input(&mut self) {
        if !self.console.viewing {
            return;
        }
        self.release_pointer();
        if let Some(d) = self.session.as_ref().and_then(|s| s.display.as_ref()) {
            let held = d.keys;
            for (code, pressed) in held.iter().enumerate() {
                if *pressed {
                    self.key(code as u8, false);
                }
            }
        }
    }
}
