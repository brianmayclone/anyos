//! Mouse, keyboard and clipboard of the desktop for the app.
use super::characters::{paste, plain, sign};
use super::protocol::event;
use super::layout::resized;
use super::{app, send};
use anyos_std::vec;
use libanyui_client as ui;

pub(super) fn pointer(action: i32, x: i32, y: i32) {
    let scale = app().scale as i32;
    send(event::POINTER, action, x * scale / 100, y * scale / 100, 0);
}

/// Android key code for keys that do not produce text.
pub(super) fn special(code: u32) -> Option<i32> {
    Some(match code {
        ui::KEY_ENTER => 66,
        ui::KEY_BACKSPACE => 67,
        ui::KEY_TAB => 61,
        ui::KEY_UP => 19,
        ui::KEY_DOWN => 20,
        ui::KEY_LEFT => 21,
        ui::KEY_RIGHT => 22,
        ui::KEY_DELETE => 112,
        ui::KEY_HOME => 122,
        ui::KEY_END => 123,
        ui::KEY_PAGE_UP => 92,
        ui::KEY_PAGE_DOWN => 93,
        ui::KEY_F1..=ui::KEY_F12 => 131 + (code - ui::KEY_F1) as i32,
        _ => return None,
    })
}

pub(super) fn key(key: &ui::KeyEvent, action: i32) {
    if key.keycode == ui::KEY_ESCAPE {
        if action == 0 {
            send(event::BACK, 0, 0, 0, 0);
        }
        return;
    }
    let mut meta = 0;
    for (held, bits) in [(key.shift(), 0x41), (key.alt(), 0x12), (key.ctrl(), 0x3000)] {
        if held {
            meta |= bits;
        }
    }
    let shortcut = key.ctrl() && !key.alt();
    let code = special(key.keycode).or_else(|| (shortcut || !app().typing).then(|| plain(if key.keycode == ui::KEY_SPACE { ' ' as u32 } else { key.char_code })).flatten())
        .or_else(|| shortcut.then(|| sign(key.char_code)).flatten());
    if let Some(code) = code {
        if paste(code, action, shortcut, app().awake.front) {
            offer_clipboard();
        }
        send(event::KEY, action, code, meta, 0);
    } else if let Some(c) = char::from_u32(key.char_code).filter(|c| action == 0 && !c.is_control()) {
        send(event::TEXT, c as i32, 0, 0, 0);
    }
}

/// Queue the current text immediately before the paste key. The app can clear
/// its private clip between two pastes, even if the desktop text is unchanged.
fn offer_clipboard() {
    let mut bytes = vec![0; 65536];
    let length = ui::clipboard_get(&mut bytes) as usize;
    // Clear a stale Android clip when the desktop has no usable text.
    let text = bytes.get(..length).filter(|b| core::str::from_utf8(b).is_ok()).unwrap_or_default();
    send(event::CLIP, text.len() as i32, 0, 0, 0);
    app().output.extend_from_slice(text);
}

pub(super) fn connect_window() {
    let a = app();
    a.canvas.set_interactive(true);
    a.canvas.on_wheel(|delta| {
        let a = app();
        let (x, y, _) = a.canvas.get_mouse();
        let scale = a.scale as i32;
        send(event::SCROLL, x * scale / 100, y * scale / 100, delta, 0);
    });
    a.canvas.on_mouse_down(|x, y, button| {
        let a = app();
        if button & 2 != 0 {
            send(event::BACK, 0, 0, 0, 0);
        } else if !a.pressed {
            a.pressed = true;
            pointer(0, x, y);
        }
    });
    a.canvas.on_mouse_up(|x, y, _| {
        if core::mem::take(&mut app().pressed) {
            pointer(1, x, y);
        }
    });
    a.canvas.on_mouse_move(|x, y| {
        if app().pressed {
            pointer(2, x, y);
        }
    });
    a.window.on_key_down(|event| key(event, 0));
    a.window.on_key_up(|event| key(event, 1));
    a.window.on_focus(|_| {
        app().awake.front = true;
        super::awake::tick();
        send(event::FOCUS, 1, 0, 0, 0);
    });
    a.window.on_blur(|_| {
        app().awake.front = false;
        send(event::FOCUS, 0, 0, 0, 0);
    });
    a.window.on_resize(|_| resized());
    a.window.on_close_request(|_| app().closing = true);
}
