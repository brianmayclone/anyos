//! Keys for the focused control, and for the window if the control does not use
//! them.

use alloc::vec::Vec;

use crate::{compositor, control, popup};
use crate::control::{ControlId, ControlKind};
use crate::event_loop::callbacks::{PendingCallback, fire_event_callback, fire_key_callback};
use crate::event_loop::focus::{accepts_input, cycle_focus, move_focus};
use crate::event_loop::menus::{combo_row, dismiss_popup, forward_popup_key, open_dropdown};
use crate::event_loop::tooltip::dismiss_tooltip;
use crate::state::AnyuiState;

/// The next key has to wait until the callbacks of this one have run.
pub(super) fn boundary(st: &AnyuiState, events: &[[u32; 5]], ev: &[u32; 5]) -> bool {
    shortcut(ev) || tab_boundary(st, events, ev)
}

/// A shortcut may move the focus, as Ctrl+L in a browser. What is typed after
/// it belongs there, even if all keys arrive at once after a delay.
fn shortcut(ev: &[u32; 5]) -> bool {
    // Ctrl with Alt is AltGr, which writes letters.
    ev[0] == compositor::EVT_KEY_DOWN && ev[4] & (control::MOD_CTRL | control::MOD_ALT) == control::MOD_CTRL
}

/// A queued click or earlier key can change focus before Tab is dispatched.
/// Only the focused field can consume Tab. This check just bounds the batch.
fn tab_boundary(st: &AnyuiState, events: &[[u32; 5]], ev: &[u32; 5]) -> bool {
    if ev[0] != compositor::EVT_KEY_DOWN || ev[2] != control::KEY_TAB || ev[4] & !control::MOD_SHIFT != 0 {
        return false;
    }
    let Some(wi) = st.comp_windows.iter().position(|w| w.window_id == ev[1]) else {
        return false;
    };
    let window = st.windows[wi];
    if crate::modal::blocks(&st.modal_stack, st.owners_only, window) {
        return false;
    }
    let may_move = events.iter().any(|e| e[1] == ev[1]
        && matches!(e[0], compositor::EVT_MOUSE_DOWN | compositor::EVT_KEY_DOWN));
    st.controls.iter().any(|c| {
        (may_move || st.focused == Some(c.id()))
            && super::deferred::captures_tab(c)
            && accepts_input(&st.controls, window, c.id())
    })
}

/// A key went down.
pub(crate) fn key_pressed(
    st: &mut AnyuiState,
    wi: usize,
    win_id: ControlId,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    dismiss_tooltip(st);
    // arg1=scancode, arg2=char_code, arg3=modifiers
    let keycode = ev[2];
    if keycode == control::KEY_ESCAPE
        && (crate::dismiss_message_box(win_id)
            || crate::dialogs::cancel_file_dialog(win_id))
    {
        return;
    }
    let char_code = ev[3];
    let raw_modifiers = ev[4];

    // Track modifier keys from their scancodes (safety net
    // in case the event's modifier field is wrong/stale).
    // PS/2: Left Ctrl = 0x1D, Right Ctrl = 0x1D (E0-prefixed
    //   → different scancode after encode_scancode only for
    //   nav keys; Ctrl passes through as 0x1D).
    // VNC/HID: 'z' = 0x1D collision — but char_code will be
    //   non-zero for letters, so we only set tracked_ctrl
    //   when char_code == 0 (modifier-only key event).
    if char_code == 0 {
        if keycode == 0x1D {
            // Left/Right Ctrl scancode
            st.tracked_modifiers |= control::MOD_CTRL;
        }
        if keycode == 0x2A || keycode == 0x36 {
            // Shift scancodes
            st.tracked_modifiers |= control::MOD_SHIFT;
        }
    }

    // Merge tracked modifiers with event-reported modifiers
    let modifiers = raw_modifiers | st.tracked_modifiers;

    // Store last key event info for queryable API
    st.last_keycode = keycode;
    st.last_char_code = char_code;
    st.last_modifiers = modifiers;
    control::set_focus_from_end(keycode == control::KEY_TAB && modifiers & control::MOD_SHIFT != 0);

    let mut handled = false;

    // A modal dialog can temporarily own the keyboard while
    // the editor behind it retains its focus and selection.
    // Route input only to descendants of the event's window.
    let focused = st.focused.filter(|&id| {
        accepts_input(&st.controls, win_id, id)
    });
    if focused.is_some() {
        st.caret.wake(crate::syscall::uptime_ms());
    }
    if let Some(focus_id) = focused {
        if let Some(idx) = control::find_idx(&st.controls, focus_id) {
            let tab = keycode == control::KEY_TAB && modifiers & !control::MOD_SHIFT == 0;
            let tab_stays = tab && super::deferred::tab_stays(&st.controls[idx], modifiers);
            let resp =
                st.controls[idx].handle_key_down(keycode, char_code, modifiers);
            st.controls[idx].base_mut().mark_dirty();

            handled = resp.consumed;
            if handled && tab && !tab_stays {
                super::deferred::arm(st, win_id, focus_id);
            }
            if resp.consumed && !tab_stays || st.controls[idx].kind() == ControlKind::Canvas {
                fire_key_callback(
                    &st.controls,
                    focus_id,
                    control::EVENT_KEY,
                    [keycode, char_code, modifiers],
                    pending_cbs,
                );
            }
            if resp.fire_change {
                fire_event_callback(
                    &st.controls,
                    focus_id,
                    control::EVENT_CHANGE,
                    pending_cbs,
                );
                if let Some(group_id) = crate::controls::radio_group::select(
                    &mut st.controls, idx,
                ) {
                    fire_event_callback(
                        &st.controls,
                        group_id,
                        control::EVENT_CHANGE,
                        pending_cbs,
                    );
                }
            }
            if resp.fire_click && st.controls[idx].kind() == ControlKind::Toolbar {
                crate::controls::toolbar::open(st, focus_id);
            } else if resp.fire_click {
                fire_event_callback(
                    &st.controls,
                    focus_id,
                    control::EVENT_CLICK,
                    pending_cbs,
                );
            }
            if resp.fire_submit {
                // Don't fire submit if AutoComplete popup will handle Enter
                let ac_popup_open = st.controls[idx].kind()
                    == ControlKind::AutoCompleteTextField
                    && st
                        .popup
                        .as_ref()
                        .map(|p| p.owner_autocomplete == Some(focus_id))
                        .unwrap_or(false);
                if !ac_popup_open {
                    fire_event_callback(
                        &st.controls,
                        focus_id,
                        control::EVENT_SUBMIT,
                        pending_cbs,
                    );
                }
            }
        }
    }

    if let Some(focus_id) = focused {
        open_dropdown(st, wi, focus_id);
    }

    if let Some(focus_id) = focused {
        key_in_combo_box(st, wi, focus_id, pending_cbs);
    }

    // After key handling, check if the focused control is an
    // AutoCompleteTextField with `suggest == true`.
    if let Some(focus_id) = focused {
        key_in_suggestions(st, wi, focus_id, pending_cbs);
    }

    let row = focused
        .filter(|_| !handled && modifiers == 0)
        .and_then(|id| control::next_row(&st.controls, id, keycode));
    if let Some(row) = row {
        move_focus(st, row, pending_cbs);
        handled = true;
    }

    if !handled {
        // Leave Ctrl+Tab in either direction to the window shortcut.
        // Remote consoles need Tab for their own focus traversal.
        // Decide before queuing callbacks so a following Space
        // in the same event batch cannot activate a host button.
        if keycode == control::KEY_TAB
            && modifiers & control::MOD_CTRL == 0
            && !focused
                .and_then(|id| control::find_idx(&st.controls, id))
                .and_then(|idx| crate::as_canvas_ref(&st.controls[idx]))
                .is_some_and(|canvas| canvas.capture_tab)
        {
            let reverse = modifiers & control::MOD_SHIFT != 0;
            cycle_focus(st, win_id, pending_cbs, reverse);
        }
        // Always bubble unhandled key events to the window
        fire_key_callback(
            &st.controls,
            win_id,
            control::EVENT_KEY,
            [keycode, char_code, modifiers],
            pending_cbs,
        );
    }
}

/// The list of a combo box opens and moves with the keys.
fn key_in_combo_box(
    st: &mut AnyuiState,
    wi: usize,
    focus_id: ControlId,
    pending_cbs: &mut Vec<PendingCallback>,
) {
    if let Some(idx) = control::find_idx(&st.controls, focus_id) {
        let (triggered_popup, matches, cb_w, cb_h, nav, accept) =
            if let Some(cb) = control::cast_mut::<
                crate::controls::combobox::ComboBox,
            >(
                &mut st.controls[idx], ControlKind::ComboBox
            ) {
                let nav = cb.popup_nav;
                cb.popup_nav = 0;
                let accept = cb.popup_accept;
                cb.popup_accept = false;
                let cb_w = cb.text_base.base.w;
                let cb_h = cb.text_base.base.h;
                if cb.request_popup {
                    cb.request_popup = false;
                    let items = cb.popup_items();
                    cb.open = !items.is_empty();
                    (true, items, cb_w, cb_h, nav, accept)
                } else {
                    (false, alloc::vec::Vec::new(), cb_w, cb_h, nav, accept)
                }
            } else {
                (false, alloc::vec::Vec::new(), 0, 0, 0, false)
            };

        if triggered_popup {
            if !matches.is_empty() {
                dismiss_popup(st);
                let row = combo_row(st, focus_id, &matches);
                let owner = popup::Owner::ComboBox(focus_id);
                popup::open_list(st, wi, focus_id, &matches, row, owner);
            } else if st
                .popup
                .as_ref()
                .map(|p| p.owner_combobox == Some(focus_id))
                .unwrap_or(false)
            {
                dismiss_popup(st);
            }
        }

        forward_popup_key(st, focus_id, nav, accept, pending_cbs);
    }
}

/// The suggestions of a text field follow what is typed.
fn key_in_suggestions(
    st: &mut AnyuiState,
    wi: usize,
    focus_id: ControlId,
    pending_cbs: &mut Vec<PendingCallback>,
) {
    if let Some(idx) = control::find_idx(&st.controls, focus_id) {
        let mut ac_dismiss = false;
        let (triggered_suggest, matches, ac_w, ac_h, nav, accept) =
            if let Some(ac) = control::cast_mut::<
                crate::controls::autocomplete_textfield::AutoCompleteTextField,
            >(
                &mut st.controls[idx],
                ControlKind::AutoCompleteTextField,
            ) {
                let nav = ac.popup_nav;
                ac.popup_nav = 0;
                let accept = ac.popup_accept;
                ac.popup_accept = false;
                if ac.popup_dismiss {
                    ac.popup_dismiss = false;
                    ac_dismiss = true;
                }
                let ac_w = ac.text_base.base.w;
                let ac_h = ac.text_base.base.h;
                if ac.suggest {
                    ac.suggest = false;
                    (true, ac.filtered_items(), ac_w, ac_h, nav, accept)
                } else {
                    (false, alloc::vec::Vec::new(), ac_w, ac_h, nav, accept)
                }
            } else {
                (false, alloc::vec::Vec::new(), 0, 0, 0, false)
            };

        if ac_dismiss
            && st
                .popup
                .as_ref()
                .map(|p| p.owner_autocomplete == Some(focus_id))
                .unwrap_or(false)
        {
            dismiss_popup(st);
        }

        if triggered_suggest {
            if !matches.is_empty() {
                dismiss_popup(st);
                let owner = popup::Owner::AutoComplete(focus_id);
                if popup::open_list(st, wi, focus_id, &matches, None, owner) {
                    let tid = libsyscall::get_tid();
                    compositor::focus_by_tid(st.channel_id, tid);
                }
            } else if st
                .popup
                .as_ref()
                .map(|p| p.owner_autocomplete == Some(focus_id))
                .unwrap_or(false)
            {
                dismiss_popup(st);
            }
        }

        forward_popup_key(st, focus_id, nav, accept, pending_cbs);
    }
}

/// A key went up.
pub(crate) fn key_released(
    st: &mut AnyuiState,
    win_id: ControlId,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // Track modifier key releases to clear tracked_modifiers.
    let keycode = ev[2];
    let char_code = ev[3];
    if char_code == 0 {
        if keycode == 0x1D {
            st.tracked_modifiers &= !control::MOD_CTRL;
        }
        if keycode == 0x2A || keycode == 0x36 {
            st.tracked_modifiers &= !control::MOD_SHIFT;
        }
    }

    // Store key info for the callback
    st.last_keycode = keycode;
    st.last_char_code = char_code;
    st.last_modifiers = ev[4] | st.tracked_modifiers;

    let key = [keycode, char_code, st.last_modifiers];
    if let Some(id) = st.focused {
        if control::find_idx(&st.controls, id).is_some()
            && accepts_input(&st.controls, win_id, id)
        {
            fire_key_callback(&st.controls, id, control::EVENT_KEY_UP, key, pending_cbs);
        }
    }
    fire_key_callback(&st.controls, win_id, control::EVENT_KEY_UP, key, pending_cbs);
}
