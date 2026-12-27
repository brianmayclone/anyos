//! Mouse, keyboard and clipboard of the desktop for the app.
use super::protocol::event;
use super::layout::resized;
use super::{app, send};
use anyos_std::{vec, String};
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

/// Android key code of a character on the main block.
pub(super) fn plain(key: &ui::KeyEvent) -> Option<i32> {
    let c = match (char::from_u32(key.char_code), key.keycode) {
        // With Ctrl held the character can be a control code.
        (Some(c), _) if c > ' ' => c,
        (_, ui::KEY_SPACE) => ' ',
        (_, code) => char::from_u32(code).filter(|c| c.is_ascii())?,
    };
    Some(match c.to_ascii_lowercase() {
        c @ 'a'..='z' => 29 + c as i32 - 'a' as i32,
        c @ '0'..='9' => 7 + c as i32 - '0' as i32,
        ' ' => 62,
        _ => return None,
    })
}

/// Android key code of a sign in a shortcut, such as Ctrl and plus to enlarge a page.
fn sign(key: &ui::KeyEvent) -> Option<i32> {
    Some(match char::from_u32(key.char_code).filter(|c| *c > ' ').or_else(|| char::from_u32(key.keycode))? {
        ',' => 55,
        '.' => 56,
        '-' => 69,
        '=' => 70,
        '[' => 71,
        ']' => 72,
        '\\' => 73,
        ';' => 74,
        '/' => 76,
        '+' => 81,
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
    let code = special(key.keycode).or_else(|| (shortcut || !app().typing).then(|| plain(key)).flatten())
        .or_else(|| shortcut.then(|| sign(key)).flatten());
    if let Some(code) = code {
        if shortcut && action == 0 {
            offer_clipboard();
        }
        send(event::KEY, action, code, meta, 0);
    } else if let Some(c) = char::from_u32(key.char_code).filter(|c| action == 0 && !c.is_control()) {
        send(event::TEXT, c as i32, 0, 0, 0);
    }
}

/// Text copied elsewhere becomes available to the app that has the focus.
pub(super) fn offer_clipboard() {
    let mut bytes = vec![0; 65536];
    let length = (ui::clipboard_get(&mut bytes) as usize).min(bytes.len());
    let Ok(text) = core::str::from_utf8(&bytes[..length]) else { return };
    if text != app().clipboard {
        app().clipboard = String::from(text);
        send(event::CLIP, length as i32, 0, 0, 0);
        app().output.extend_from_slice(text.as_bytes());
    }
}

pub(super) fn connect_window() {
    let a = app();
    a.canvas.set_interactive(true);
    a.canvas.on_wheel(|delta| app().wheel = delta);
    a.canvas.on_mouse_down(|x, y, button| {
        let a = app();
        let scale = a.scale as i32;
        let delta = core::mem::take(&mut a.wheel);
        if delta != 0 {
            send(event::SCROLL, x * scale / 100, y * scale / 100, delta, 0);
        } else if button & 2 != 0 {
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
        offer_clipboard();
        send(event::FOCUS, 1, 0, 0, 0);
    });
    a.window.on_blur(|_| {
        app().awake.front = false;
        send(event::FOCUS, 0, 0, 0, 0);
    });
    a.window.on_resize(|_| resized());
    a.window.on_close_request(|_| app().closing = true);
}
