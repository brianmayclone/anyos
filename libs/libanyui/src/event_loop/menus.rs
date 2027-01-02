//! Menus and lists in a window of their own: keys, choice and closing.

use alloc::vec::Vec;

use crate::{compositor, control, popup};
use crate::control::{ControlId, ControlKind};
use crate::event_loop::callbacks::{PendingCallback, fire_event_callback};
use crate::event_loop::focus::cycle_focus;
use crate::state::AnyuiState;

/// Mouse and keyboard selections share the same action, including transient
/// menus whose controls are destroyed when the popup closes.
pub(crate) fn accept_popup(
    st: &mut crate::AnyuiState,
    idx: usize,
    keyboard: bool,
    pending: &mut Vec<PendingCallback>,
) {
    let Some(popup) = st.popup.as_ref() else {
        return;
    };
    let menu_id = popup.menu_id;
    if st.controls[idx].id() != menu_id {
        return;
    }
    let selected = st.controls[idx].base().state;
    let item = st.controls[idx]
        .text()
        .split(|&b| b == b'|')
        .nth(selected as usize)
        .unwrap_or_default();
    if let Some((owner, actions)) = control::cast_ref::<crate::controls::context_menu::ContextMenu>(
        &st.controls[idx], ControlKind::ContextMenu,
    ).and_then(|menu| menu.toolbar.as_ref()) {
        let owner = *owner;
        let target = actions.get(selected as usize).copied();
        dismiss_popup(st);
        let Some(parent) = control::find_idx(&st.controls, owner) else { return };
        if !st.controls[parent].visible() || st.controls[parent].base().disabled { return; }
        use crate::controls::toolbar::Target;
        let action = match target {
            Some(Target::Page(page)) => return crate::controls::toolbar::open_page(st, owner, page),
            Some(Target::Action(id)) => id,
            _ => return,
        };
        let Some(i) = control::find_idx(&st.controls, action) else { return };
        let c = &mut st.controls[i];
        if c.parent_id() != owner || !c.visible() || c.base().disabled { return; }
        let response = c.handle_click(0, 0, 1);
        c.base_mut().mark_dirty();
        let group = crate::controls::radio_group::select(&mut st.controls, i);
        fire_event_callback(&st.controls, action, control::EVENT_CLICK, pending);
        if response.fire_change {
            fire_event_callback(&st.controls, action, control::EVENT_CHANGE, pending);
        }
        if let Some(group) = group {
            fire_event_callback(&st.controls, group, control::EVENT_CHANGE, pending);
        }
    } else if let Some(id) = popup.owner_autocomplete {
        let label = item
            .splitn(2, |&b| b == 0x1F)
            .last()
            .unwrap_or_default()
            .to_vec();
        dismiss_popup(st);
        if label.is_empty() {
            return;
        }
        if let Some(i) = control::find_idx(&st.controls, id) {
            if let Some(ac) = control::cast_mut::<
                crate::controls::autocomplete_textfield::AutoCompleteTextField,
            >(&mut st.controls[i], ControlKind::AutoCompleteTextField)
            {
                ac.text_base.text = label;
                ac.cursor_pos = ac.text_base.text.len();
                ac.sel_anchor = ac.cursor_pos;
                ac.suggest = false;
                ac.text_base.base.mark_dirty();
            }
            let event = if keyboard {
                control::EVENT_SUBMIT
            } else {
                control::EVENT_CHANGE
            };
            fire_event_callback(&st.controls, id, event, pending);
        }
    } else if let Some(id) = popup.owner_dropdown {
        dismiss_popup(st);
        if let Some(i) = control::find_idx(&st.controls, id) {
            st.controls[i].base_mut().state = selected;
            st.controls[i].base_mut().mark_dirty();
            fire_event_callback(&st.controls, id, control::EVENT_CHANGE, pending);
        }
    } else if let Some(id) = popup.owner_combobox {
        let actual = item
            .iter()
            .position(|&b| b == 0x1F)
            .and_then(|sep| core::str::from_utf8(&item[..sep]).ok())
            .and_then(|s| s.parse::<usize>().ok());
        dismiss_popup(st);
        if let (Some(i), Some(actual)) = (control::find_idx(&st.controls, id), actual) {
            if let Some(cb) = control::cast_mut::<crate::controls::combobox::ComboBox>(
                &mut st.controls[i],
                ControlKind::ComboBox,
            ) {
                cb.apply_selected_index(actual);
                fire_event_callback(&st.controls, id, control::EVENT_CHANGE, pending);
            }
        }
    } else if let Some(id) = popup.owner_text_edit {
        dismiss_popup(st);
        let action = match selected {
            0 => b'x',
            1 => b'c',
            2 => b'v',
            4 => b'a',
            _ => return, // divider
        };
        if let Some(i) = control::find_idx(&st.controls, id) {
            let resp = st.controls[i].handle_key_down(0, action as u32, control::MOD_CTRL);
            st.controls[i].base_mut().mark_dirty();
            if resp.fire_change {
                fire_event_callback(&st.controls, id, control::EVENT_CHANGE, pending);
            }
        }
    } else {
        dismiss_popup(st);
        fire_event_callback(&st.controls, menu_id, control::EVENT_CLICK, pending);
    }
}

/// The row of the current choice in the list of a combo box. Its rows start
/// with the index of their item, as an editable box shows only the matches.
pub(crate) fn combo_row(st: &crate::AnyuiState, id: ControlId, items: &[u8]) -> Option<u32> {
    let i = control::find_idx(&st.controls, id)?;
    let selected = st.controls[i].base().state;
    items
        .split(|&b| b == b'|')
        .position(|row| {
            row.split(|&b| b == 0x1F)
                .next()
                .and_then(|n| core::str::from_utf8(n).ok())
                .and_then(|n| n.parse().ok())
                == Some(selected)
        })
        .map(|row| row as u32)
}

/// Editable combo boxes and autocompletion keep keyboard focus in the owner.
pub(crate) fn forward_popup_key(
    st: &mut crate::AnyuiState,
    owner: ControlId,
    nav: i32,
    accept: bool,
    pending: &mut Vec<PendingCallback>,
) {
    if nav == 0 && !accept {
        return;
    }
    let Some(popup) = st.popup.as_mut() else {
        return;
    };
    if popup.owner_combobox != Some(owner) && popup.owner_autocomplete != Some(owner) {
        return;
    }
    let Some(i) = control::find_idx(&st.controls, popup.menu_id) else {
        return;
    };
    let key = if accept {
        control::KEY_ENTER
    } else if nav < 0 {
        control::KEY_UP
    } else {
        control::KEY_DOWN
    };
    let resp = st.controls[i].handle_key_down(key, 0, 0);
    popup.dirty = true;
    if resp.fire_click {
        accept_popup(st, i, true, pending);
    }
}

/// Shows the list of a drop-down that a click or a key has opened.
pub(crate) fn open_dropdown(st: &mut crate::AnyuiState, window: usize, id: ControlId) {
    let Some(i) = control::find_idx(&st.controls, id) else { return };
    let Some(list) = control::cast_mut::<crate::controls::dropdown::DropDown>(
        &mut st.controls[i], ControlKind::DropDown,
    ) else {
        return;
    };
    // The popup takes over at once.
    if !core::mem::take(&mut list.open) {
        return;
    }
    let items = list.text_base.text.clone();
    // Open on the current choice; arrow keys start there.
    let selected = Some(list.text_base.base.state);
    dismiss_popup(st);
    popup::open_list(st, window, id, &items, selected, popup::Owner::DropDown(id));
}

/// Dismiss the active context menu popup window.
/// Destroys the compositor window and clears the popup state.
/// Public wrapper so `lib.rs` can dismiss popups.
pub(crate) fn dismiss_popup_pub(st: &mut crate::AnyuiState) {
    dismiss_popup(st);
}

pub(crate) fn dismiss_popup(st: &mut crate::AnyuiState) {
    if let Some(popup) = st.popup.take() {
        // If this popup was owned by a DropDown, clear its open flag
        if let Some(i) = control::find_idx(&st.controls, popup.menu_id) {
            if control::cast_ref::<crate::controls::context_menu::ContextMenu>(
                &st.controls[i], ControlKind::ContextMenu,
            ).is_some_and(|menu| menu.toolbar.is_some()) {
                st.controls.remove(i);
            }
        }
        if let Some(dd_id) = popup.owner_dropdown {
            if let Some(dd_idx) = control::find_idx(&st.controls, dd_id) {
                if let Some(dd) = control::cast_mut::<crate::controls::dropdown::DropDown>(
                    &mut st.controls[dd_idx],
                    ControlKind::DropDown,
                ) {
                    dd.open = false;
                    dd.text_base.base.mark_dirty();
                }
            }
            // Remove the temporary ContextMenu control we created
            st.controls.retain(|c| c.id() != popup.menu_id);
        }
        if let Some(cb_id) = popup.owner_combobox {
            if let Some(cb_idx) = control::find_idx(&st.controls, cb_id) {
                if let Some(cb) = control::cast_mut::<crate::controls::combobox::ComboBox>(
                    &mut st.controls[cb_idx],
                    ControlKind::ComboBox,
                ) {
                    cb.open = false;
                    cb.request_popup = false;
                    cb.text_base.base.mark_dirty();
                }
            }
            st.controls.retain(|c| c.id() != popup.menu_id);
        }
        if popup.owner_autocomplete.is_some() {
            st.controls.retain(|c| c.id() != popup.menu_id);
        }
        // Built-in text-edit context menu: clear the synthetic context_menu
        // pointer on the owner and remove the temporary ContextMenu control.
        if let Some(te_id) = popup.owner_text_edit {
            if let Some(te_idx) = control::find_idx(&st.controls, te_id) {
                st.controls[te_idx].base_mut().context_menu = None;
            }
            st.controls.retain(|c| c.id() != popup.menu_id);
        }
        compositor::destroy_window(st.channel_id, popup.window_id, popup.shm_id);
    }
}

/// Events of the open menu. It is a window of its own, so they are handled before
/// the others: a click next to a menu closes it.
pub(crate) fn menu_events(
    st: &mut AnyuiState,
    all_events: &mut [[u32; 5]],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    let popup_wid = st.popup.as_ref().map(|p| p.window_id);
    if let Some(popup_window_id) = popup_wid {
        for ev in all_events.iter_mut() {
            // Handle events for the popup window
            if ev[0] >= 0x3000 && ev[1] == popup_window_id {
                match ev[0] {
                    compositor::EVT_MOUSE_MOVE => pointer_in_menu(st, ev),
                    compositor::EVT_MOUSE_DOWN => press_in_menu(st, ev),
                    compositor::EVT_MOUSE_UP => release_in_menu(st, ev, pending_cbs),
                    compositor::EVT_MOUSE_SCROLL => wheel_in_menu(st, ev),
                    compositor::EVT_FOCUS_LOST => {
                        // Another window gained focus → dismiss popup
                        // But NOT for AutoComplete popups — they intentionally
                        // keep focus on the main window's text field.
                        let is_ac = st
                            .popup
                            .as_ref()
                            .map(|p| p.owner_autocomplete.is_some())
                            .unwrap_or(false);
                        if !is_ac {
                            dismiss_popup(st);
                        }
                    }
                    // Alt+F4 while a list is open closes the list.
                    compositor::EVT_WINDOW_CLOSE => dismiss_popup(st),
                    compositor::EVT_KEY_DOWN => key_in_menu(st, ev, pending_cbs),
                    _ => {}
                }
                // Mark event as consumed so per-window loop skips it
                ev[0] = 0;
            }
        }

        // Check if any MOUSE_DOWN for a non-popup window while popup is active → dismiss
        if st.popup.is_some() {
            for ev in all_events.iter_mut() {
                if ev[0] == compositor::EVT_MOUSE_DOWN && ev[1] != popup_window_id {
                    dismiss_popup(st);
                    break;
                }
            }
        }
    }
}

/// The entry under the pointer is marked.
fn pointer_in_menu(st: &mut AnyuiState, ev: &[u32; 5]) {
    // Physical pixels from compositor — convert to logical
    // so bounds checks align with the menu control's logical dimensions.
    let mx = crate::theme::unscale_pointer(ev[2] as i32);
    let my = crate::theme::unscale_pointer(ev[3] as i32);
    // Extract popup data to release borrow before accessing controls
    let popup_data = st.popup.as_ref().map(|p| (p.margin, p.menu_id));
    if let Some((margin, menu_id)) = popup_data {
        if let Some(idx) = control::find_idx(&st.controls, menu_id) {
            // The popup has its own damage flag. Redraw it only when
            // crossing rows, not for each pixel of mouse movement.
            st.controls[idx].base_mut().dirty = false;
            let mw = st.controls[idx].base().w;
            let mh = st.controls[idx].base().h;
            if mx >= margin
                && my >= margin
                && mx < margin + mw as i32
                && my < margin + mh as i32
            {
                // Inside menu bounds → dispatch move
                let local_x = mx - margin;
                let local_y = my - margin;
                st.controls[idx].handle_mouse_move(local_x, local_y);
            } else {
                // In margin area → de-highlight
                st.controls[idx].handle_mouse_leave();
            }
            if let Some(ref mut p) = st.popup {
                p.dirty |= st.controls[idx].base().dirty;
            }
        }
    }
}

/// A button went down in the menu or in the shadow around it.
fn press_in_menu(st: &mut AnyuiState, ev: &[u32; 5]) {
    // Physical pixels from compositor — convert to logical.
    let mx = crate::theme::unscale_pointer(ev[2] as i32);
    let my = crate::theme::unscale_pointer(ev[3] as i32);
    let popup_data = st.popup.as_ref().map(|p| (p.margin, p.menu_id));
    if let Some((margin, menu_id)) = popup_data {
        if let Some(idx) = control::find_idx(&st.controls, menu_id) {
            let mw = st.controls[idx].base().w;
            let mh = st.controls[idx].base().h;
            if mx >= margin
                && my >= margin
                && mx < margin + mw as i32
                && my < margin + mh as i32
            {
                st.pressed = Some(menu_id);
                st.pressed_button = ev[4] & 0xFF;
            } else {
                // Click outside menu area in popup → dismiss
                dismiss_popup(st);
            }
        }
    }
}

/// The entry under the pointer is chosen.
fn release_in_menu(
    st: &mut AnyuiState,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // Physical pixels from compositor — convert to logical.
    let mx = crate::theme::unscale_pointer(ev[2] as i32);
    let my = crate::theme::unscale_pointer(ev[3] as i32);
    if let Some(menu_id) = st.pressed.take() {
        let margin = st.popup.as_ref().map(|p| p.margin).unwrap_or(0);
        if let Some(idx) = control::find_idx(&st.controls, menu_id) {
            let (ax, ay) =
                (st.controls[idx].base().x, st.controls[idx].base().y);
            let local_x = mx - margin - ax;
            let local_y = my - margin - ay;
            let click_resp =
                st.controls[idx].handle_click(local_x, local_y, 0x01);

            if click_resp.fire_click {
                accept_popup(st, idx, false, pending_cbs);
            }
        }
    }
}

/// A long list is scrolled.
fn wheel_in_menu(st: &mut AnyuiState, ev: &[u32; 5]) {
    let menu_id = st.popup.as_ref().map(|p| p.menu_id);
    if let Some(idx) =
        menu_id.and_then(|id| control::find_idx(&st.controls, id))
    {
        st.controls[idx].handle_scroll(ev[2] as i32);
        if let Some(ref mut p) = st.popup {
            p.dirty = true;
        }
    }
}

/// Keys move the mark, choose an entry or close the menu.
fn key_in_menu(
    st: &mut AnyuiState,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    let keycode = ev[2];
    if keycode == control::KEY_ESCAPE {
        dismiss_popup(st);
    } else if keycode == control::KEY_TAB {
        // The list closes and the focus moves on from its control.
        let window = st.popup.as_ref().and_then(|p| st.windows.get(p.owner_win_idx)).copied();
        dismiss_popup(st);
        if let Some(window) = window {
            let reverse = (ev[4] | st.tracked_modifiers) & control::MOD_SHIFT != 0;
            cycle_focus(st, window, pending_cbs, reverse);
        }
    } else {
        let menu_id = st.popup.as_ref().map(|p| p.menu_id);
        let owner_ac = st.popup.as_ref().and_then(|p| p.owner_autocomplete);
        if owner_ac.is_none() {
            if let Some(menu_id) = menu_id {
                if let Some(idx) = control::find_idx(&st.controls, menu_id)
                {
                    // Only the owning combo knows whether dialog shortcuts are enabled.
                    let toggle = st.popup.as_ref().and_then(|p| p.owner_combobox)
                        .and_then(|id| control::find_idx(&st.controls, id))
                        .and_then(|i| control::cast_ref::<crate::controls::combobox::ComboBox>(
                            &st.controls[i], ControlKind::ComboBox,
                        ))
                        .is_some_and(|cb| cb.toggles_list(keycode, ev[4] | st.tracked_modifiers));
                    let key = if toggle { control::KEY_ENTER } else { keycode };
                    let resp = st.controls[idx].handle_key_down(key, ev[3], 0);
                    st.controls[idx].base_mut().mark_dirty();
                    if let Some(ref mut popup) = st.popup {
                        popup.dirty = true;
                    }
                    if resp.fire_click {
                        accept_popup(st, idx, true, pending_cbs);
                    } else if toggle {
                        dismiss_popup(st);
                    }
                }
            }
        }
    }
}
