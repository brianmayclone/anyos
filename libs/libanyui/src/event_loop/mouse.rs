//! The mouse: moving, pressing, releasing, clicks and the wheel.

use alloc::vec::Vec;

use crate::{control, popup, popup_layout};
use crate::control::{ControlId, ControlKind};
use crate::event_loop::double_click_ms;
use crate::dialogs::tr;
use crate::event_loop::callbacks::{PendingCallback, fire_event_callback, fire_key_callback};
use crate::event_loop::drag::maybe_begin_drag;
use crate::event_loop::menus::{combo_row, dismiss_popup, open_dropdown};
use crate::event_loop::pointer::{canvas_wheel, hover_target, is_point_in_control, locked_viewport_wheel};
use crate::event_loop::tooltip::dismiss_tooltip;
use crate::state::AnyuiState;

/// Content that was pushed on the touchpad keeps moving for a while.
pub(crate) fn continue_scrolling(st: &mut AnyuiState, pending_cbs: &mut Vec<PendingCallback>) {
    let now = crate::syscall::uptime_ms();
    let mut moved_scrolls: Vec<ControlId> = Vec::new();
    crate::controls::scroll_view::advance_kinetic_scrolls(
        &mut st.controls,
        now,
        &mut moved_scrolls,
    );
    for id in moved_scrolls {
        fire_event_callback(&st.controls, id, control::EVENT_SCROLL, pending_cbs);
        fire_event_callback(&st.controls, id, control::EVENT_CHANGE, pending_cbs);
    }
}

/// A button press can be the first event in a newly opened window.
/// Remember its position for wheel events, which carry no coordinates.
fn update_pointer(
    st: &mut AnyuiState,
    win_id: ControlId,
    (x, y): (u32, u32),
    pending_cbs: &mut Vec<PendingCallback>,
) -> (i32, i32) {
    // The compositor reports physical pixels relative to the content.
    // Convert to logical pixels for the control tree.
    let mx = crate::theme::unscale_pointer(x as i32);
    let my = crate::theme::unscale_pointer(y as i32);
    st.last_mouse_x = mx;
    st.last_mouse_y = my;

    // Update hover tracking (MouseEnter / MouseLeave)
    let new_hover = hover_target(&st.controls, win_id, mx, my);
    let old_hover = st.hovered;

    if new_hover != old_hover {
        hover_changed(st, old_hover, new_hover, pending_cbs);
    }

    (mx, my)
}

/// The pointer moved over the window, or outside of it with a button down.
pub(crate) fn pointer_moved(
    st: &mut AnyuiState,
    win_id: ControlId,
    comp_window_id: u32,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    let (mx, my) = update_pointer(st, win_id, (ev[2], ev[3]), pending_cbs);

    // Update cursor shape (check SplitView dividers etc.).
    // Skip while a drag is in progress — the drag code owns
    // the cursor (Move shape) until the drop or cancel.
    // A hidden cursor asks for relative motion. Events from
    // before the compositor knew must not bring it back.
    if st.drag.is_none() && st.current_cursor != 0xFF {
        let desired_cursor =
            control::cursor_at_point(&st.controls, win_id, mx, my, 0, 0);
        if desired_cursor != st.current_cursor {
            st.current_cursor = desired_cursor;
            // CMD_SET_CURSOR = 0x1018
            let cmd: [u32; 5] = [0x1018, comp_window_id, desired_cursor, 0, 0];
            crate::syscall::evt_chan_emit(st.channel_id, &cmd);
        }
    }

    // Dispatch mouse_move to hovered control — always call
    // handle_mouse_move to update internal state (e.g. Canvas
    // last_mouse_x/y) and always fire EVENT_MOUSE_MOVE so apps
    // can react to hover position changes (tooltips, highlights).
    if let Some(hover_id) = st.hovered {
        if let Some(idx) = control::find_idx(&st.controls, hover_id) {
            let (ax, ay) = control::abs_position(&st.controls, hover_id);
            let local_x = mx - ax;
            let local_y = my - ay;
            let resp = st.controls[idx].handle_mouse_move(local_x, local_y);
            if resp.consumed {
                st.controls[idx].base_mut().mark_dirty();
            }
        }
        fire_event_callback(
            &st.controls,
            hover_id,
            control::EVENT_MOUSE_MOVE,
            pending_cbs,
        );
    }

    // If a different control is pressed (drag outside), dispatch
    // mouse_move to it as well for drag tracking.
    if let Some(pressed_id) = st.pressed {
        if st.hovered != Some(pressed_id) {
            if let Some(idx) = control::find_idx(&st.controls, pressed_id) {
                let (ax, ay) = control::abs_position(&st.controls, pressed_id);
                let local_x = mx - ax;
                let local_y = my - ay;
                let resp = st.controls[idx].handle_mouse_move(local_x, local_y);
                if resp.consumed {
                    st.controls[idx].base_mut().mark_dirty();
                    fire_event_callback(
                        &st.controls,
                        pressed_id,
                        control::EVENT_MOUSE_MOVE,
                        pending_cbs,
                    );
                    if resp.fire_change {
                        fire_event_callback(
                            &st.controls,
                            pressed_id,
                            control::EVENT_CHANGE,
                            pending_cbs,
                        );
                    }
                    if resp.fire_click {
                        fire_event_callback(
                            &st.controls,
                            pressed_id,
                            control::EVENT_CLICK,
                            pending_cbs,
                        );
                    }
                }
            }
        }
    }

    maybe_begin_drag(st, win_id, comp_window_id, mx, my, pending_cbs);
    // Note: target detection during a drag is driven by
    // compositor EVT_DRAG_OVER events, not by mouse_move.
}

/// The pointer left one control and came to another.
fn hover_changed(
    st: &mut AnyuiState,
    old_hover: Option<ControlId>,
    new_hover: Option<ControlId>,
    pending_cbs: &mut Vec<PendingCallback>,
) {
    if let Some(old_id) = old_hover {
        if let Some(idx) = control::find_idx(&st.controls, old_id) {
            st.controls[idx].handle_mouse_leave();
            st.controls[idx].base_mut().mark_dirty();
            fire_event_callback(
                &st.controls,
                old_id,
                control::EVENT_MOUSE_LEAVE,
                pending_cbs,
            );
        }
    }
    if let Some(new_id) = new_hover {
        if let Some(idx) = control::find_idx(&st.controls, new_id) {
            st.controls[idx].handle_mouse_enter();
            st.controls[idx].base_mut().mark_dirty();
            fire_event_callback(
                &st.controls,
                new_id,
                control::EVENT_MOUSE_ENTER,
                pending_cbs,
            );
        }
    }
    st.hovered = new_hover;
    if crate::controls::scroll_view::track_pointer(&mut st.controls, new_hover) {
        st.needs_repaint = true;
    }

    dismiss_tooltip(st);
    // Schedule tooltip after delay if newly hovered control has tooltip_text
    if let Some(new_id) = new_hover {
        let has_tip = control::find_idx(&st.controls, new_id)
            .map(|i| !st.controls[i].base().tooltip_text.is_empty())
            .unwrap_or(false);
        if has_tip {
            st.tooltip_pending_id = Some(new_id);
            st.tooltip_hover_start = crate::syscall::uptime_ms();
        } else {
            st.tooltip_pending_id = None;
        }
    } else {
        st.tooltip_pending_id = None;
    }
}

/// A mouse button went down.
pub(crate) fn button_pressed(
    st: &mut AnyuiState,
    win_id: ControlId,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    st.caret.wake(crate::syscall::uptime_ms());
    dismiss_tooltip(st);
    let (mx, my) = update_pointer(st, win_id, (ev[2], ev[3]), pending_cbs);
    st.tooltip_pending_id = None; // A press cancels even a newly entered control's tooltip.
    let button = ev[4] & 0xFF;
    st.last_modifiers = (ev[4] >> 8) & 0xFF;

    let hit_id = control::hit_test(&st.controls, win_id, mx, my, 0, 0);

    // Update focus
    if let Some(new_focus) = hit_id {
        let old_focus = st.focused;
        if old_focus != Some(new_focus) {
            if let Some(old_id) = old_focus {
                if let Some(idx) = control::find_idx(&st.controls, old_id) {
                    st.controls[idx].handle_blur();
                    fire_event_callback(
                        &st.controls,
                        old_id,
                        control::EVENT_BLUR,
                        pending_cbs,
                    );
                }
            }
            if let Some(idx) = control::find_idx(&st.controls, new_focus) {
                if st.controls[idx].accepts_focus() {
                    control::set_focus_by_keys(false);
                    st.controls[idx].handle_focus();
                    st.focused = Some(new_focus);
                    fire_event_callback(
                        &st.controls,
                        new_focus,
                        control::EVENT_FOCUS,
                        pending_cbs,
                    );
                } else {
                    st.focused = None;
                }
            }
        }
    } else {
        if let Some(old_id) = st.focused {
            if let Some(idx) = control::find_idx(&st.controls, old_id) {
                st.controls[idx].handle_blur();
                fire_event_callback(
                    &st.controls,
                    old_id,
                    control::EVENT_BLUR,
                    pending_cbs,
                );
            }
        }
        st.focused = None;
    }

    st.pressed = hit_id;
    st.pressed_button = button;
    st.press_mouse_x = mx;
    st.press_mouse_y = my;

    if let Some(target_id) = hit_id {
        if let Some(idx) = control::find_idx(&st.controls, target_id) {
            let (ax, ay) = control::abs_position(&st.controls, target_id);
            let local_x = mx - ax;
            let local_y = my - ay;
            let resp = st.controls[idx].handle_mouse_down(local_x, local_y, button);
            st.controls[idx].base_mut().mark_dirty();

            fire_event_callback(
                &st.controls,
                target_id,
                control::EVENT_MOUSE_DOWN,
                pending_cbs,
            );

            if resp.fire_change {
                fire_event_callback(
                    &st.controls,
                    target_id,
                    control::EVENT_CHANGE,
                    pending_cbs,
                );
            }
            if resp.fire_click {
                fire_event_callback(
                    &st.controls,
                    target_id,
                    control::EVENT_CLICK,
                    pending_cbs,
                );
            }
            if resp.fire_submit {
                fire_event_callback(
                    &st.controls,
                    target_id,
                    control::EVENT_SUBMIT,
                    pending_cbs,
                );
            }
        }
    }
}

/// A mouse button went up: the end of a press, a click or a menu.
pub(crate) fn button_released(
    st: &mut AnyuiState,
    wi: usize,
    comp_window_id: u32,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // arg1=local_x, arg2=local_y (physical), arg3=modifiers<<8.
    // Convert to logical pixels for the control tree.
    let mx = crate::theme::unscale_pointer(ev[2] as i32);
    let my = crate::theme::unscale_pointer(ev[3] as i32);
    let button = ev[4] & 0xFF;
    st.last_modifiers = (ev[4] >> 8) & 0xFF;

    // Aborted drag (DRAG_START callback never installed a
    // payload, so we never announced to the compositor).
    // DROP/DRAG_LEAVE come via EVT_DROP / EVT_DRAG_END for
    // announced drags. Here we just fire DRAG_END and
    // restore the cursor.
    if let Some(drag) = st.drag.as_ref() {
        let source_id = drag.source_id;
        fire_event_callback(
            &st.controls,
            source_id,
            control::EVENT_DRAG_END,
            pending_cbs,
        );
        if st.current_cursor != 0 {
            st.current_cursor = 0;
            let cmd: [u32; 5] = [0x1018, comp_window_id, 0, 0, 0];
            crate::syscall::evt_chan_emit(st.channel_id, &cmd);
        }
        st.pressed = None;
        st.pressed_button = 0;
        st.drag_release_pending = true;
        return;
    }

    let pressed_id = st.pressed.take();

    if let Some(target_id) = pressed_id {
        if let Some(idx) = control::find_idx(&st.controls, target_id) {
            let (ax, ay) = control::abs_position(&st.controls, target_id);
            let local_x = mx - ax;
            let local_y = my - ay;

            let resp = st.controls[idx].handle_mouse_up(local_x, local_y, button);
            st.controls[idx].base_mut().mark_dirty();
            fire_event_callback(
                &st.controls,
                target_id,
                control::EVENT_MOUSE_UP,
                pending_cbs,
            );

            if resp.fire_change {
                fire_event_callback(
                    &st.controls,
                    target_id,
                    control::EVENT_CHANGE,
                    pending_cbs,
                );
            }

            // Check if mouse is still over the pressed control → Click
            let still_over = is_point_in_control(&st.controls, target_id, mx, my);

            if still_over {
                if st.pressed_button & 0x02 != 0 {
                    secondary_click(st, wi, target_id, mx, my, pending_cbs);
                } else {
                    click(st, wi, target_id, local_x, local_y, button, pending_cbs);
                }
            }
        }
    }
    st.pressed_button = 0;
}

/// A click with the right button opens the menu of the control.
fn secondary_click(
    st: &mut AnyuiState,
    wi: usize,
    target_id: ControlId,
    mx: i32,
    my: i32,
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // Right-click → fire EVENT_CONTEXT_MENU
    fire_event_callback(
        &st.controls,
        target_id,
        control::EVENT_CONTEXT_MENU,
        pending_cbs,
    );
    // The program may fill the menu for this place first.
    if control::find_idx(&st.controls, target_id).is_some_and(|i| {
        st.controls[i].get_event_callback(control::EVENT_CONTEXT_MENU).is_some()
    }) {
        st.asked_menu = Some((st.windows[wi], target_id, mx, my));
        return;
    }

    // Auto-attach a built-in Cut/Copy/Paste/Select All
    // context menu for text-input controls that don't
    // already have a user-defined context menu.
    let mut dyn_text_target: Option<ControlId> = None;
    if let Some(idx2) = control::find_idx(&st.controls, target_id) {
        let kind = st.controls[idx2].kind();
        let has_menu =
            st.controls[idx2].base().context_menu.is_some();
        // Nothing can be typed into a list that only offers a choice.
        let only_choice = control::cast_ref::<crate::controls::combobox::ComboBox>(
            &st.controls[idx2],
            ControlKind::ComboBox,
        )
        .is_some_and(|combo| !combo.editable);
        let is_text_input = !only_choice && matches!(
            kind,
            ControlKind::TextField
                | ControlKind::TextArea
                | ControlKind::TextEditor
                | ControlKind::SearchField
                | ControlKind::ComboBox
                | ControlKind::AutoCompleteTextField
        );
        if !has_menu
            && is_text_input
            && st.controls[idx2]
                .get_event_callback(control::EVENT_CONTEXT_MENU)
                .is_none()
        {
            let new_menu_id = st.next_id;
            st.next_id += 1;
            let read_only = control::cast_ref::<
                crate::controls::text_editor::TextEditor,
            >(
                &st.controls[idx2],
                ControlKind::TextEditor,
            )
            .is_some_and(|editor| editor.read_only);
            let items_text = text_menu(read_only);
            let menu_ctrl = crate::controls::create_control(
                ControlKind::ContextMenu,
                new_menu_id,
                0,
                0,
                0,
                0,
                0,
                &items_text,
            );
            st.controls.push(menu_ctrl);
            if let Some(i2) =
                control::find_idx(&st.controls, target_id)
            {
                st.controls[i2].base_mut().context_menu =
                    Some(new_menu_id);
            }
            dyn_text_target = Some(target_id);
        }
    }

    open_menu(st, wi, target_id, (mx, my), dyn_text_target);

    // If we synthesized a built-in text-edit menu but the
    // popup never opened (e.g. compositor::create_window
    // failed), tear down the orphan ContextMenu and clear
    // the temporary context_menu pointer.
    if let Some(te_id) = dyn_text_target {
        let popup_owns_menu = st
            .popup
            .as_ref()
            .map(|p| p.owner_text_edit == Some(te_id))
            .unwrap_or(false);
        if !popup_owns_menu {
            if let Some(te_idx) =
                control::find_idx(&st.controls, te_id)
            {
                if let Some(orphan) =
                    st.controls[te_idx].base().context_menu
                {
                    st.controls[te_idx].base_mut().context_menu =
                        None;
                    st.controls.retain(|c| c.id() != orphan);
                }
            }
        }
    }
}

/// Opens the menu whose program has just been told about the click.
pub(crate) fn open_asked_menu(st: &mut AnyuiState) {
    let Some((window, target, x, y)) = st.asked_menu.take() else { return };
    if let Some(wi) = st.windows.iter().position(|w| *w == window) {
        open_menu(st, wi, target, (x, y), None);
    }
}

/// If the control has a context menu, show it as a popup window.
fn open_menu(
    st: &mut AnyuiState,
    wi: usize,
    target_id: ControlId,
    (mx, my): (i32, i32),
    text_target: Option<ControlId>,
) {
    if let Some(idx2) = control::find_idx(&st.controls, target_id) {
        let row_menu = control::cast_ref::<
            crate::controls::tree_view::TreeView,
        >(
            &st.controls[idx2],
            ControlKind::TreeView,
        )
        .and_then(|tree| tree.hovered_menu());
        let tabs = control::cast_ref::<crate::controls::tabbar::TabBar>(
            &st.controls[idx2],
            ControlKind::TabBar,
        );
        if let Some(menu_id) = match tabs {
            Some(bar) => bar.menu(),
            None if st.controls[idx2].kind() == ControlKind::TileGrid => {
                control::cast_ref::<crate::controls::tile_grid::TileGrid>(&st.controls[idx2], ControlKind::TileGrid)
                    .and_then(|grid| grid.menu())
            }
            None => row_menu.or(st.controls[idx2].base().context_menu),
        }
        {
            dismiss_popup(st);
            // Keys begin at the top, not at what was chosen the last time.
            if let Some(menu) = control::find_idx(&st.controls, menu_id) {
                st.controls[menu].base_mut().state = 0;
            }
            let owner = text_target.map_or(popup::Owner::Menu, popup::Owner::TextEdit);
            popup::open(st, wi, menu_id, (mx, my, 0, 0), popup_layout::Kind::Pointer, owner);
        }
    }
}

/// The entries of the menu every text field has. `accept_popup` finds the
/// chosen one by its place, not by its text.
fn text_menu(read_only: bool) -> Vec<u8> {
    // Entries that would change the text are grey, which the mark says.
    let changes: &[u8] = if read_only { b"\x1d" } else { b"" };
    [
        changes, tr("Cut"), b"|", tr("Copy"), b"|", changes, tr("Paste"), b"|-|",
        tr("Select All"),
    ]
    .concat()
}

/// A click with the left button.
fn click(
    st: &mut AnyuiState,
    wi: usize,
    target_id: ControlId,
    local_x: i32,
    local_y: i32,
    button: u32,
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // Left-click → normal click + double-click handling
    if let Some(idx2) = control::find_idx(&st.controls, target_id) {
        let click_resp = st.controls[idx2]
            .handle_click(local_x, local_y, button);

        if control::cast_ref::<crate::controls::toolbar::Toolbar>(
            &st.controls[idx2], ControlKind::Toolbar,
        ).is_some_and(|bar| bar.hits_more(local_x)) {
            crate::controls::toolbar::open(st, target_id);
        }

        open_dropdown(st, wi, target_id);

        if st.controls[idx2].kind() == ControlKind::ComboBox {
            let (should_open, items_text, cb_w, cb_h, cb_abs) =
                if let Some(cb) = control::cast_mut::<
                    crate::controls::combobox::ComboBox,
                >(
                    &mut st.controls[idx2],
                    ControlKind::ComboBox,
                ) {
                    let should_open = cb.request_popup || cb.open;
                    cb.request_popup = false;
                    let items = cb.popup_items();
                    cb.open = should_open && !items.is_empty();
                    (
                        should_open,
                        items,
                        cb.text_base.base.w,
                        cb.text_base.base.h,
                        control::abs_position(
                            &st.controls,
                            target_id,
                        ),
                    )
                } else {
                    (false, alloc::vec::Vec::new(), 0, 0, (0, 0))
                };

            if should_open {
                dismiss_popup(st);

                if !items_text.is_empty() {
                    let row = combo_row(st, target_id, &items_text);
                    let owner = popup::Owner::ComboBox(target_id);
                    popup::open_list(st, wi, target_id, &items_text, row, owner);
                }
            }
        }

        let radio_group = crate::controls::radio_group::select(
            &mut st.controls, idx2,
        );

        // The end of a drag and the space around tiles open nothing.
        if click_resp.fire_click || st.controls[idx2].kind() != ControlKind::TileGrid {
            fire_event_callback(&st.controls, target_id, control::EVENT_CLICK, pending_cbs);
        }

        if click_resp.fire_click && st.controls[idx2].kind() == ControlKind::TabBar {
            fire_event_callback(
                &st.controls,
                target_id,
                control::EVENT_NEW_TAB,
                pending_cbs,
            );
        }

        if click_resp.fire_change {
            fire_event_callback(
                &st.controls,
                target_id,
                control::EVENT_CHANGE,
                pending_cbs,
            );
        }

        // Fire EVENT_CHANGE on RadioGroup parents so on_selection_changed works
        if let Some(group_id) = radio_group {
            fire_event_callback(
                &st.controls,
                group_id,
                control::EVENT_CHANGE,
                pending_cbs,
            );
        }

        if click_resp.fire_submit {
            fire_event_callback(
                &st.controls,
                target_id,
                control::EVENT_SUBMIT,
                pending_cbs,
            );
        }

        // Multi-click detection (double & triple click)
        repeated_click(st, target_id, local_x, local_y, button, pending_cbs);
    }
}

/// Tells double and triple clicks from single ones.
fn repeated_click(
    st: &mut AnyuiState,
    target_id: ControlId,
    local_x: i32,
    local_y: i32,
    button: u32,
    pending_cbs: &mut Vec<PendingCallback>,
) {
    let now_ms = crate::syscall::uptime_ms();
    if st.last_click_id == Some(target_id)
        && now_ms.wrapping_sub(st.last_click_tick)
            <= double_click_ms()
    {
        st.click_count += 1;
        st.last_click_tick = now_ms;

        if st.click_count == 2 {
            if let Some(idx3) =
                control::find_idx(&st.controls, target_id)
            {
                let dc_resp = st.controls[idx3]
                    .handle_double_click(
                        local_x, local_y, button,
                    );
                // Only fire the double-click callback if the control
                // didn't consume it internally (e.g. TabBar overflow buttons).
                if !dc_resp.consumed {
                    fire_event_callback(
                        &st.controls,
                        target_id,
                        control::EVENT_DOUBLE_CLICK,
                        pending_cbs,
                    );
                }
                if dc_resp.fire_change {
                    fire_event_callback(
                        &st.controls,
                        target_id,
                        control::EVENT_CHANGE,
                        pending_cbs,
                    );
                }
                if dc_resp.fire_submit {
                    fire_event_callback(
                        &st.controls,
                        target_id,
                        control::EVENT_SUBMIT,
                        pending_cbs,
                    );
                }
            }
        } else if st.click_count >= 3 {
            if let Some(idx3) =
                control::find_idx(&st.controls, target_id)
            {
                let tc_resp = st.controls[idx3]
                    .handle_triple_click(
                        local_x, local_y, button,
                    );
                if tc_resp.fire_change {
                    fire_event_callback(
                        &st.controls,
                        target_id,
                        control::EVENT_CHANGE,
                        pending_cbs,
                    );
                }
            }
            // Reset after triple click.
            st.click_count = 0;
            st.last_click_id = None;
        }
    } else {
        st.last_click_id = Some(target_id);
        st.last_click_tick = now_ms;
        st.click_count = 1;
    }
}

/// The wheel or two fingers on the touchpad.
pub(crate) fn wheel_turned(
    st: &mut AnyuiState,
    win_id: ControlId,
    ev: &[u32; 5],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    // arg1=dz (signed), arg2=modifiers, arg3=optional content position
    let dz = ev[2] as i32;
    let modifiers = ev[3];
    st.last_modifiers = modifiers;

    if let Some(point) = libdesktop::wheel::decode(ev[4]) {
        update_pointer(st, win_id, point, pending_cbs);
    }

    // The control under a resting pointer may be gone, for
    // example after a page was built again.
    if st.hovered.is_none_or(|id| control::find_idx(&st.controls, id).is_none()) {
        st.hovered = hover_target(&st.controls, win_id, st.last_mouse_x, st.last_mouse_y);
    }

    // Shift + wheel → horizontal scroll. Bubble up from
    // the hovered control until we find a ScrollView and
    // shift its scroll_x. We bypass handle_scroll() (which
    // is the trait's vertical-only path) because changing
    // the trait signature would touch every control.
    let mut consumed = false;
    let editor = st.hovered.and_then(|id| control::find_idx(&st.controls, id)).filter(|_| modifiers & control::MOD_CTRL != 0);
    if editor.and_then(|i| crate::as_text_editor_ref(&st.controls[i])).is_some_and(|e| e.wheel_zooms) {
        let sign = if dz > 0 { b'+' } else { b'-' };
        fire_key_callback(&st.controls, win_id, control::EVENT_KEY, [0, sign as u32, modifiers], pending_cbs);
        consumed = true;
    }
    if !consumed && (modifiers & control::MOD_SHIFT) != 0 {
        consumed = wheel_sideways(st, dz, pending_cbs);
    }

    // Dispatch to hovered control, bubbling up to ScrollView if needed
    if !consumed {
        if let Some(target_id) = st.hovered {
            let mut cur = target_id;
            loop {
                if let Some(idx) = control::find_idx(&st.controls, cur) {
                    let resp = st.controls[idx].handle_scroll(dz);
                    if resp.consumed {
                        if !resp.fire_change && cur != target_id {
                            if let Some(cb) = locked_viewport_wheel(
                                st, idx, target_id, dz,
                            ) {
                                pending_cbs.push(cb);
                            }
                        }
                        st.controls[idx].base_mut().mark_dirty();
                        fire_event_callback(
                            &st.controls,
                            cur,
                            control::EVENT_SCROLL,
                            pending_cbs,
                        );
                        if resp.fire_change {
                            fire_event_callback(
                                &st.controls,
                                cur,
                                control::EVENT_CHANGE,
                                pending_cbs,
                            );
                        }
                        consumed = true;
                        break;
                    }
                    // Bubble up to parent
                    let parent = st.controls[idx].parent_id();
                    if parent == 0 || parent == cur {
                        break;
                    }
                    cur = parent;
                } else {
                    break;
                }
            }
        }
    } // end `if !consumed` for shift-aware horizontal path

    // Older canvases use buttons 2 and 3 for wheel input. Deliver that
    // fallback only when the canvas has no wheel callback.
    if !consumed {
        if let Some(target_id) = st.hovered {
            if let Some(idx) = control::find_idx(&st.controls, target_id) {
                if st.controls[idx].kind() == ControlKind::Canvas {
                    if let Some(cb) = canvas_wheel(st, idx, dz) {
                        pending_cbs.push(cb);
                        return;
                    }
                } else {
                    fire_event_callback(&st.controls, target_id, control::EVENT_SCROLL, pending_cbs);
                }
                let button = if dz < 0 { 2u32 } else { 3u32 };
                let (ax, ay) = control::abs_position(&st.controls, target_id);
                let local_x = st.last_mouse_x - ax;
                let local_y = st.last_mouse_y - ay;
                st.controls[idx].handle_mouse_down(local_x, local_y, button);
                st.controls[idx].base_mut().mark_dirty();
                fire_event_callback(
                    &st.controls,
                    target_id,
                    control::EVENT_MOUSE_DOWN,
                    pending_cbs,
                );
            }
        }
    }
}

/// The wheel with Shift scrolls sideways. Tells if something scrolled.
fn wheel_sideways(
    st: &mut AnyuiState,
    dz: i32,
    pending_cbs: &mut Vec<PendingCallback>,
) -> bool {
    if let Some(target_id) = st.hovered {
        let mut cur = target_id;
        loop {
            if let Some(idx) = control::find_idx(&st.controls, cur) {
                if st.controls[idx].kind() == control::ControlKind::ScrollView {
                    if let Some(sv) = control::cast_mut::<
                        crate::controls::scroll_view::ScrollView,
                    >(
                        &mut st.controls[idx],
                        control::ControlKind::ScrollView,
                    ) {
                        // Same step size as vertical (dz * 20).
                        // Negate so wheel-up scrolls left, matching
                        // the vertical convention (wheel-up → up).
                        if sv.apply_scroll_delta_x(-dz * 20) {
                            fire_event_callback(
                                &st.controls,
                                cur,
                                control::EVENT_SCROLL,
                                pending_cbs,
                            );
                            fire_event_callback(
                                &st.controls,
                                cur,
                                control::EVENT_CHANGE,
                                pending_cbs,
                            );
                        }
                        return true;
                    }
                }
                let parent = st.controls[idx].parent_id();
                if parent == 0 || parent == cur {
                    break;
                }
                cur = parent;
            } else {
                break;
            }
        }
    }
    false
}
