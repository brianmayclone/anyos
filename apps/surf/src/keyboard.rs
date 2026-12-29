//! Route keys from a focused page canvas. Keep input tied to the originating
//! tab while a timer or script temporarily owns its DOM.

use alloc::format;
use alloc::string::{String, ToString};
use libanyui_client as ui;
use libwebview::{js::EventData, ControlInput};

/// Keep the same Alt+Arrow combinations reserved on both event routes.
pub(crate) fn history_shortcut(event: &ui::KeyEvent) -> bool {
    event.alt() && !event.ctrl() && !event.shift()
        && matches!(event.keycode, ui::KEY_LEFT | ui::KEY_RIGHT)
}

/// Input that waits until no worker owns the page.
pub(crate) enum PageInput {
    CancelSpace,
    Canvas(u32, ui::KeyEvent, bool),
    /// Control, the node it belonged to, and what happened.
    Control(u32, usize, ControlInput, Option<ui::DeferredTab>),
}

/// The key of a shortcut: a capital letter if one was pressed with Ctrl, or
/// else its number. The number of a letter key only tells where it is.
pub(crate) fn shortcut(event: &ui::KeyEvent) -> u32 {
    match char::from_u32(event.char_code) {
        Some(letter) if event.ctrl() && letter.is_ascii_graphic() => letter.to_ascii_uppercase() as u32,
        // It must not be taken for a letter.
        _ if event.ctrl() && event.keycode < 0x80 => 0,
        _ => event.keycode,
    }
}

pub(crate) fn print_shortcut(event: &ui::KeyEvent) -> bool {
    event.ctrl() && !event.alt() && !event.shift() && shortcut(event) == b'P' as u32
}

fn is_reserved(event: &ui::KeyEvent) -> bool {
    let shortcut = char::from_u32(shortcut(event)).unwrap_or_default();
    history_shortcut(event) || print_shortcut(event)
        || event.ctrl()
            && (matches!(shortcut, 'B' | 'D' | 'L' | 'R' | 'T' | 'W')
                || event.shift() && matches!(shortcut, 'I' | 'J'))
}

/// Pass on what happened in a native text control of the page.
pub(crate) fn receive_control(control: u32, event_type: u32) -> bool {
    let input = match event_type {
        ui::EVENT_FOCUS => ControlInput::Focus,
        ui::EVENT_BLUR => ControlInput::Blur,
        ui::EVENT_CHANGE => ControlInput::Text,
        ui::EVENT_KEY | ui::EVENT_KEY_UP => {
            let event = ui::get_key_info();
            if is_reserved(&event) {
                return true;
            }
            let Some(data) = dom_key(event) else { return true };
            ControlInput::Key { down: event_type == ui::EVENT_KEY, data }
        }
        _ => return false,
    };
    let st = crate::state();
    let index = st.active_tab;
    if let Some(tab) = st.tabs.get_mut(index) {
        if let Some(node) = tab.webview.node_id_for_control(control) {
            if tab.pending_keys.len() < 256 {
                // Keep later keys out of the editor until the page decides
                // whether to cancel Tab. No blur or selection change yet.
                let hold = match &input {
                    ControlInput::Key { down: true, data }
                        if tab.js_worker_busy && traversal(data) && tab.webview.captures_tab(control) =>
                    {
                        // Without a native hold, never apply a late focus move
                        // after the field has already accepted the next key.
                        let Some(token) = ui::Control::from_id(control).defer_tab() else {
                            return true;
                        };
                        Some(token)
                    }
                    _ => None,
                };
                tab.pending_keys.push(PageInput::Control(control, node, input, hold));
            }
            drain(index);
        }
    }
    true
}

pub(crate) fn receive(control: u32, down: bool) {
    let st = crate::state();
    let index = st.active_tab;
    let Some(tab) = st.tabs.get_mut(index) else {
        return;
    };
    if !tab.webview.tile_canvas_ids().contains(&control) {
        return;
    }
    let event = ui::get_key_info();
    if history_shortcut(&event) {
        return; // Window callback handles the navigation once.
    }
    let shortcut = char::from_u32(shortcut(&event)).unwrap_or_default();
    if event.ctrl() && !event.shift() && shortcut == 'C' {
        if let Some(text) = tab.webview.selected_text() {
            ui::clipboard_set(&text);
            return;
        }
    }
    if event.ctrl() && !event.shift() && shortcut == 'A' {
        tab.webview.select_all();
        return;
    }
    if is_reserved(&event) {
        return; // Reserved browser shortcuts, delivered separately to the window.
    }
    if tab.pending_keys.len() < 256 {
        tab.pending_keys.push(PageInput::Canvas(control, event, down));
    }
    drain(index);
}

fn traversal(data: &EventData) -> bool {
    matches!(data, EventData::Keyboard {
        key_code: 9, ctrl_key: false, alt_key: false, meta_key: false, is_composing: false, ..
    })
}

pub(crate) fn drain(index: usize) {
    drain_prefix(index, usize::MAX);
}

pub(crate) fn drain_prefix(index: usize, count: usize) {
    let st = crate::state();
    let Some(tab) = st.tabs.get_mut(index) else {
        return;
    };
    if st.active_tab != index {
        tab.pending_keys.clear();
        return;
    }
    if tab.js_worker_busy || tab.pending_keys.is_empty() {
        return;
    }
    let mut batch = crate::key_batch::KeyBatch::default();
    let generation = tab.load_state.generation;
    let mut resume = None;
    let mut keys = core::mem::take(&mut tab.pending_keys);
    if count < keys.len() {
        tab.pending_keys = keys.split_off(count);
    }
    for input in keys {
        let (control, down, data, hold) = match input {
            PageInput::CancelSpace => {
                tab.webview.cancel_space_press();
                continue;
            }
            PageInput::Canvas(control, event, down) => {
                let Some(data) = dom_key(event) else { continue };
                (control, down, data, None)
            }
            PageInput::Control(control, node, input, hold) => {
                if tab.webview.node_id_for_control(control) != Some(node) {
                    continue;
                }
                match input {
                    ControlInput::Key { down, data: data @ EventData::Keyboard { key_code: 9, .. } }
                        if tab.webview.captures_tab(control) => {
                        (control, down, data, hold)
                    }
                    other => {
                        if matches!(other, ControlInput::Focus | ControlInput::Blur) {
                            batch.native_focus_changed();
                        }
                        if !matches!(other, ControlInput::Key { .. })
                            || batch.accepts(control, ui::Control::from_id(control).has_focus(), false)
                        {
                            tab.webview.control_input(control, other);
                        }
                        continue;
                    }
                }
            }
        };
        let traversal = traversal(&data);
        let focused = ui::Control::from_id(control).has_focus();
        let prior_space = !focused && matches!(data, EventData::Keyboard { key_code: 32, .. })
            && batch.prior_space(count != usize::MAX, tab.webview.tile_canvas_ids().iter()
                .any(|&id| ui::Control::from_id(id).has_focus()));
        if !batch.accepts(control, focused || prior_space, traversal) {
            continue;
        }
        if let Some(token) = hold {
            if !token.begin_resume() {
                continue;
            }
            resume = Some(token);
        }
        let exit = tab.webview.dispatch_canvas_key(down, data);
        if down && traversal {
            batch.after_tab(control, exit);
        }
        if exit {
            st.url_field.focus();
        }
    }
    let navigated = crate::callbacks::process_dom_event_side_effects(index);
    if let Some(token) = resume {
        let st = crate::state();
        if !navigated && st.active_tab == index
            && st.tabs.get(index).is_some_and(|t| t.load_state.generation_matches(generation))
        {
            token.resume();
        }
    }
    crate::ensure_anim_timer();
}

fn dom_key(event: ui::KeyEvent) -> Option<EventData> {
    let (key, code, key_code, printable) = match event.keycode {
        ui::KEY_ENTER => ("Enter", "Enter", 13, 13),
        ui::KEY_BACKSPACE => ("Backspace", "Backspace", 8, 0),
        ui::KEY_TAB => ("Tab", "Tab", 9, 0),
        ui::KEY_ESCAPE => ("Escape", "Escape", 27, 0),
        ui::KEY_SPACE => (" ", "Space", 32, 32),
        ui::KEY_LEFT => ("ArrowLeft", "ArrowLeft", 37, 0),
        ui::KEY_UP => ("ArrowUp", "ArrowUp", 38, 0),
        ui::KEY_RIGHT => ("ArrowRight", "ArrowRight", 39, 0),
        ui::KEY_DOWN => ("ArrowDown", "ArrowDown", 40, 0),
        ui::KEY_HOME => ("Home", "Home", 36, 0),
        ui::KEY_END => ("End", "End", 35, 0),
        ui::KEY_PAGE_UP => ("PageUp", "PageUp", 33, 0),
        ui::KEY_PAGE_DOWN => ("PageDown", "PageDown", 34, 0),
        ui::KEY_DELETE => ("Delete", "Delete", 46, 0),
        _ => ("", "", event.keycode, event.char_code),
    };
    let (key, code, key_code) = if key.is_empty() {
        let c = char::from_u32(printable).filter(|c| !c.is_control())?;
        let upper = c.to_ascii_uppercase();
        let code = if upper.is_ascii_alphabetic() {
            format!("Key{}", upper)
        } else if upper.is_ascii_digit() {
            format!("Digit{}", upper)
        } else {
            String::new()
        };
        (c.to_string(), code, upper as u32)
    } else {
        (String::from(key), String::from(code), key_code)
    };
    Some(EventData::Keyboard {
        key,
        code,
        key_code,
        which: key_code,
        char_code: printable,
        ctrl_key: event.ctrl(),
        shift_key: event.shift(),
        alt_key: event.alt(),
        meta_key: false,
        repeat: false,
        is_composing: false,
    })
}
