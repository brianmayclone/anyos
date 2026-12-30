//! What every control has: parent and children, text, place, size, colours,
//! font, order and focus.

use alloc::vec::Vec;

use crate::{collect_descendants, compositor, control, controls, layout, window_fit};
use crate::control::{ControlId, ControlKind, DockStyle, Orientation};
use crate::state::{AnyuiState, mark_needs_layout, state};

/// Add a control as a child of `parent`. Returns the new ControlId.
///
/// `kind` selects the control type (see `ControlKind` values 0-36).
/// `text` + `text_len` provide initial text content.
#[no_mangle]
pub extern "C" fn anyui_add_control(
    parent: ControlId,
    kind: u32,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    text: *const u8,
    text_len: u32,
) -> ControlId {
    let st = state();
    let parent = window_fit::container(st, parent);
    let id = st.next_id;
    st.next_id += 1;

    let ck = ControlKind::from_u32(kind);

    let text_slice = if !text.is_null() && text_len > 0 {
        unsafe { core::slice::from_raw_parts(text, text_len as usize) }
    } else {
        &[]
    };

    let ctrl = controls::create_control(ck, id, parent, x, y, w, h, text_slice);
    st.controls.push(ctrl);

    // Add to parent's children
    if let Some(p) = st.controls.iter_mut().find(|c| c.id() == parent) {
        p.add_child(id);
    }

    id
}

/// Create a standalone control (not yet parented). Returns the new ControlId.
///
/// The control is created with position (0,0) and default size for its kind.
/// Use `anyui_set_position()`, `anyui_set_size()` to configure, then
/// `anyui_add_child()` to attach it to a parent container.
#[no_mangle]
pub extern "C" fn anyui_create_control(kind: u32, text: *const u8, text_len: u32) -> ControlId {
    let st = state();
    let id = st.next_id;
    st.next_id += 1;

    let ck = ControlKind::from_u32(kind);
    let (dw, dh) = ck.default_size();

    let text_slice = if !text.is_null() && text_len > 0 {
        unsafe { core::slice::from_raw_parts(text, text_len as usize) }
    } else {
        &[]
    };

    let ctrl = controls::create_control(ck, id, 0, 0, 0, dw, dh, text_slice);
    st.controls.push(ctrl);
    id
}

/// Attach a child control to a parent container.
///
/// Sets the child's parent and adds it to the parent's children list.
#[no_mangle]
pub extern "C" fn anyui_add_child(parent: ControlId, child: ControlId) {
    let st = state();
    let parent = window_fit::container(st, parent);
    let Some(index) = control::find_idx(&st.controls, child) else { return };
    let Some(destination) = control::find_idx(&st.controls, parent) else { return };
    let old = st.controls[index].parent_id();
    if old == parent || child == parent {
        return;
    }
    // A standalone leaf cannot already contain the destination. For a
    // subtree, reject cycles before disconnecting it from the old parent.
    if !st.controls[index].base().children.is_empty() {
        let mut up = destination;
        let mut remaining = st.controls.len();
        loop {
            if remaining == 0 { return; }
            remaining -= 1;
            let ancestor = st.controls[up].parent_id();
            if ancestor == child {
                return;
            }
            if ancestor == 0 {
                break;
            }
            let Some(next) = control::find_idx(&st.controls, ancestor) else { return };
            up = next;
        }
    }
    if let Some(previous) = control::find_idx(&st.controls, old) {
        st.controls[previous].remove_child(child);
        invalidate_removed_children(st, old);
    }
    st.controls[index].set_parent(parent);
    st.controls[index].base_mut().dirty = true;
    st.controls[destination].add_child(child);
    layout::remember_place(&mut st.controls, index, destination);
    st.needs_repaint = true;
    mark_needs_layout();
}

#[no_mangle]
pub extern "C" fn anyui_set_text(id: ControlId, text: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if !text.is_null() && len > 0 {
            let slice = unsafe { core::slice::from_raw_parts(text, len as usize) };
            ctrl.set_text(slice);
        } else {
            ctrl.set_text(&[]);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_get_text(id: ControlId, buf: *mut u8, max_len: u32) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        let t = ctrl.text();
        let copy_len = t.len().min(max_len as usize);
        if !buf.is_null() && copy_len > 0 {
            unsafe {
                core::ptr::copy_nonoverlapping(t.as_ptr(), buf, copy_len);
            }
        }
        return copy_len as u32;
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_set_position(id: ControlId, x: i32, y: i32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.set_position(x, y);
    }
    placed_by_program(id);
}

/// A program put the control somewhere: its anchors start from there.
fn placed_by_program(id: ControlId) {
    let st = state();
    let Some(index) = control::find_idx(&st.controls, id) else { return };
    if let Some(parent) = control::find_idx(&st.controls, st.controls[index].parent_id()) {
        layout::remember_place(&mut st.controls, index, parent);
    }
}

/// Keep the distance to these sides of the parent (`ANCHOR_*`, added up) when
/// the parent's size changes. The default is left and top.
#[no_mangle]
pub extern "C" fn anyui_set_anchor(id: ControlId, sides: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().anchor.sides = sides & 15;
        ctrl.base_mut().mark_dirty();
    }
    mark_needs_layout();
}

#[no_mangle]
pub extern "C" fn anyui_set_size(id: ControlId, w: u32, h: u32) {
    let st = state();
    let mut changed = false;
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        let (old_w, old_h) = ctrl.size();
        if old_w != w || old_h != h {
            ctrl.set_size(w, h);
            changed = true;
        }
    }
    if changed {
        placed_by_program(id);
        mark_needs_layout();
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_visible(id: ControlId, visible: u32) {
    let st = state();
    let visible = visible != 0;
    let mut changed = false;
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if ctrl.visible() != visible {
            ctrl.set_visible(visible);
            changed = true;
        }
    }
    if changed {
        mark_needs_layout();
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_color(id: ControlId, color: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.set_color(color);
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_style(id: ControlId, key: u32, value: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().style.set(key, value);
        ctrl.base_mut().mark_dirty();
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_state(id: ControlId, value: u32) {
    let st = state();
    if let Some(index) = control::find_idx(&st.controls, id) {
        st.controls[index].set_state(value);
        controls::radio_group::select(&mut st.controls, index);
    }
}

#[no_mangle]
pub extern "C" fn anyui_get_state(id: ControlId) -> u32 {
    let st = state();
    st.controls
        .iter()
        .find(|c| c.id() == id)
        .map_or(0, |c| c.state_val())
}

#[no_mangle]
pub extern "C" fn anyui_set_padding(id: ControlId, left: i32, top: i32, right: i32, bottom: i32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().padding = control::Padding {
            left,
            top,
            right,
            bottom,
        };
        ctrl.base_mut().mark_dirty();
    }
    mark_needs_layout();
}

#[no_mangle]
pub extern "C" fn anyui_set_margin(id: ControlId, left: i32, top: i32, right: i32, bottom: i32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().margin = control::Margin {
            left,
            top,
            right,
            bottom,
        };
        ctrl.base_mut().mark_dirty();
    }
    mark_needs_layout();
}

#[no_mangle]
pub extern "C" fn anyui_set_dock(id: ControlId, dock_style: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().dock = DockStyle::from_u32(dock_style);
        ctrl.base_mut().mark_dirty();
    }
    mark_needs_layout();
}

#[no_mangle]
pub extern "C" fn anyui_set_disabled(id: ControlId, disabled: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        let b = ctrl.base_mut();
        let new_val = disabled != 0;
        if b.disabled != new_val {
            b.disabled = new_val;
            b.mark_dirty();
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_auto_size(id: ControlId, enabled: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().auto_size = enabled != 0;
    }
    mark_needs_layout();
}

#[no_mangle]
pub extern "C" fn anyui_set_min_size(id: ControlId, min_w: u32, min_h: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        let b = ctrl.base_mut();
        b.min_w = min_w;
        b.min_h = min_h;
    }
    if let Some(index) = st.windows.iter().position(|&w| w == id) {
        compositor::set_least_size(st.channel_id, st.comp_windows[index].window_id, min_w, min_h);
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_max_size(id: ControlId, max_w: u32, max_h: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        let b = ctrl.base_mut();
        b.max_w = max_w;
        b.max_h = max_h;
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_font_size(id: ControlId, size: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.set_font_size(size as u16);
    }
}

#[no_mangle]
pub extern "C" fn anyui_get_font_size(id: ControlId) -> u32 {
    let st = state();
    st.controls
        .iter()
        .find(|c| c.id() == id)
        .map_or(14, |c| c.get_font_size() as u32)
}

#[no_mangle]
pub extern "C" fn anyui_set_font(id: ControlId, font_id: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tb) = ctrl.text_base_mut() {
            tb.text_style.font_id = font_id as u16;
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_text_color(id: ControlId, color: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tb) = ctrl.text_base_mut() {
            tb.text_style.text_color = color;
        }
    }
}

/// Appearance of a control and everything on it, for a background that does
/// not follow the desktop: 0 = like the surroundings, 1 = dark, 2 = light.
#[no_mangle]
pub extern "C" fn anyui_set_appearance(id: ControlId, scheme: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        let base = ctrl.base_mut();
        let scheme = if scheme <= 2 { scheme as u8 } else { 0 };
        if base.scheme != scheme {
            base.scheme = scheme;
            base.mark_dirty();
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_orientation(id: ControlId, orientation: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        match ctrl.kind() {
            ControlKind::StackPanel => {
                if let Some(sp) = control::cast_mut::<controls::stack_panel::StackPanel>(
                    ctrl,
                    ControlKind::StackPanel,
                ) {
                    sp.orientation = Orientation::from_u32(orientation);
                }
            }
            ControlKind::RadioGroup => {
                if let Some(group) = control::cast_mut::<controls::radio_group::RadioGroup>(
                    ctrl,
                    ControlKind::RadioGroup,
                ) {
                    group.orientation = Orientation::from_u32(orientation);
                    mark_needs_layout();
                }
            }
            ControlKind::SplitView => {
                if let Some(sv) = control::cast_mut::<controls::split_view::SplitView>(
                    ctrl,
                    ControlKind::SplitView,
                ) {
                    let new_orient = Orientation::from_u32(orientation);
                    if sv.orientation != new_orient {
                        sv.orientation = new_orient;
                        sv.sync_divider();
                        sv.base.mark_dirty();
                        // The panes change size: children must be laid out again.
                        mark_needs_layout();
                    }
                }
            }
            _ => {}
        }
    }
}

/// Move a control to the end of its parent's child list (render on top).
#[no_mangle]
pub extern "C" fn anyui_bring_to_front(id: ControlId) {
    let st = state();
    let parent_id = match st.controls.iter().find(|c| c.id() == id) {
        Some(ctrl) => ctrl.parent_id(),
        None => return,
    };
    if let Some(p) = st.controls.iter_mut().find(|c| c.id() == parent_id) {
        p.remove_child(id);
        p.add_child(id);
        p.base_mut().mark_dirty();
    }
}

/// Move a control directly behind another control of the same parent.
#[no_mangle]
pub extern "C" fn anyui_move_behind(id: ControlId, front: ControlId) {
    let st = state();
    let parent_of = |id| st.controls.iter().find(|c| c.id() == id).map(|c| c.parent_id());
    let Some(parent) = parent_of(id).filter(|p| id != front && parent_of(front) == Some(*p)) else { return };
    if let Some(p) = st.controls.iter_mut().find(|c| c.id() == parent) {
        let base = p.base_mut();
        base.children.retain(|&c| c != id);
        let at = base.children.iter().position(|&c| c == front).unwrap_or(0);
        base.children.insert(at, id);
        base.mark_dirty();
    }
}

// Once detached, the child no longer participates in damage collection.
// Invalidate its container before walking the new tree, even if a shorter
// replacement panel is added in the very same event.
fn invalidate_removed_children(st: &mut AnyuiState, parent: ControlId) {
    let Some(p) = st.controls.iter_mut().find(|c| c.id() == parent) else { return };
    p.base_mut().dirty = true;
    if let Some(scroll) = control::cast_mut::<controls::scroll_view::ScrollView>(
        p, ControlKind::ScrollView,
    ) {
        scroll.content_changed = true;
    }
    st.needs_layout = true;
    st.needs_repaint = true;
}

#[no_mangle]
pub extern "C" fn anyui_remove(id: ControlId) {
    let st = state();

    // Collect all descendants
    let mut to_remove = Vec::new();
    collect_descendants(st, id, &mut to_remove);
    to_remove.push(id);

    // Clear tracking for removed controls
    for &rid in &to_remove {
        if st.focused == Some(rid) {
            st.focused = None;
        }
        if st.pressed == Some(rid) {
            st.pressed = None;
        }
        if st.hovered == Some(rid) {
            st.hovered = None;
        }
    }

    // Remove from parent's children
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        let parent = ctrl.parent_id();
        if let Some(p) = st.controls.iter_mut().find(|c| c.id() == parent) {
            p.remove_child(id);
            invalidate_removed_children(st, parent);
        }
    }

    st.controls.retain(|c| !to_remove.contains(&c.id()));
}

/// Remove a specific child from a parent container and destroy it.
///
/// Equivalent to `anyui_remove(child)` but expressed as a parent operation.
#[no_mangle]
pub extern "C" fn anyui_remove_child(parent: ControlId, child: ControlId) {
    // Verify the child actually belongs to this parent
    let st = state();
    let parent = window_fit::container(st, parent);
    let is_child = st
        .controls
        .iter()
        .find(|c| c.id() == child)
        .map(|c| c.parent_id() == parent)
        .unwrap_or(false);
    if is_child {
        anyui_remove(child);
    }
}

/// Remove and destroy ALL children of a container.
///
/// Collects all direct children, then removes each (including their
/// descendants). The container itself is preserved.
#[no_mangle]
pub extern "C" fn anyui_clear_children(parent: ControlId) {
    let st = state();
    let parent = window_fit::container(st, parent);

    // Collect direct children IDs
    let children: Vec<ControlId> = match st.controls.iter().find(|c| c.id() == parent) {
        Some(p) => p.children().to_vec(),
        None => return,
    };

    // Collect all descendants of each child
    let mut to_remove = Vec::new();
    for &child in &children {
        to_remove.push(child);
        collect_descendants(st, child, &mut to_remove);
    }

    // Clear tracking for removed controls
    for &rid in &to_remove {
        if st.focused == Some(rid) {
            st.focused = None;
        }
        if st.pressed == Some(rid) {
            st.pressed = None;
        }
        if st.hovered == Some(rid) {
            st.hovered = None;
        }
    }

    // Clear parent's children list
    if let Some(p) = st.controls.iter_mut().find(|c| c.id() == parent) {
        p.base_mut().children.clear();
        if !children.is_empty() {
            invalidate_removed_children(st, parent);
        }
    }

    // Remove all collected controls
    st.controls.retain(|c| !to_remove.contains(&c.id()));
}

/// 1 if the control gets the keys of its window.
#[no_mangle]
pub extern "C" fn anyui_has_focus(id: ControlId) -> u32 {
    u32::from(state().focused == Some(id))
}

/// Programmatically set keyboard focus to a control.
#[no_mangle]
pub extern "C" fn anyui_set_focus(id: ControlId) {
    let st = state();
    // Blur the currently focused control
    if let Some(old_id) = st.focused {
        if old_id != id {
            if let Some(idx) = control::find_idx(&st.controls, old_id) {
                st.controls[idx].handle_blur();
            }
        }
    }
    // Focus the new control
    if let Some(idx) = control::find_idx(&st.controls, id) {
        crate::event_loop::deferred::focus_changed(st, id);
        st.controls[idx].handle_focus();
        st.focused = Some(id);
    }
}

/// Set the tab focus order index for a control.
/// Controls with lower tab_index receive focus first when Tab is pressed.
/// The index is cascaded: parent tab_index sorts first, then child tab_index.
/// Default is 0 (insertion order).
#[no_mangle]
pub extern "C" fn anyui_set_tab_index(id: ControlId, index: u32) {
    let st = state();
    if let Some(idx) = control::find_idx(&st.controls, id) {
        st.controls[idx].base_mut().tab_index = index;
    }
}

/// Get the size of a control. Returns via out pointers.
#[no_mangle]
pub extern "C" fn anyui_get_size(id: ControlId, out_w: *mut u32, out_h: *mut u32) {
    let st = state();
    let id = window_fit::container(st, id);
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if !out_w.is_null() {
            unsafe {
                *out_w = ctrl.base().w;
            }
        }
        if !out_h.is_null() {
            unsafe {
                *out_h = ctrl.base().h;
            }
        }
    }
}

/// Get the position of a control. Returns via out pointers.
///
/// For windows keep returning the position as reported (content at creation,
/// frame after a move). Use anyui_window_content_position for a stable origin
/// rather than `controls[].base().x/y`. Reasons:
///
/// 1. The window-frame position is owned by the compositor (drag,
///    "move to other monitor", maximize/restore) and is communicated
///    back via EVT_WINDOW_MOVED — the cache is always live.
/// 2. `controls[Window].base().x/y` MUST stay (0,0) because
///    `abs_position` walks parents and adds those coords; a non-zero
///    value would shift every descendant control's hit-test and
///    layout origin by the same offset, mis-rendering everything in
///    the window.
///
/// For non-Window controls the historical control-tree-relative
/// position is returned as before.
#[no_mangle]
pub extern "C" fn anyui_get_position(id: ControlId, out_x: *mut i32, out_y: *mut i32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        let (x, y) = if ctrl.kind() == control::ControlKind::Window {
            // st.windows[i] is the control id of the i-th window;
            // st.comp_windows[i] is the parallel CompWindow.
            st.windows
                .iter()
                .position(|&w| w == id)
                .and_then(|wi| st.comp_windows.get(wi))
                .map(|cw| cw.origin.reported())
                .unwrap_or((ctrl.base().x, ctrl.base().y))
        } else {
            (ctrl.base().x, ctrl.base().y)
        };
        if !out_x.is_null() {
            unsafe {
                *out_x = x;
            }
        }
        if !out_y.is_null() {
            unsafe {
                *out_y = y;
            }
        }
    }
}

/// Get the absolute position of a control in window coordinates. This mirrors
/// hit-testing offsets, including ScrollView scroll positions.
#[no_mangle]
pub extern "C" fn anyui_get_abs_position(id: ControlId, out_x: *mut i32, out_y: *mut i32) {
    let st = state();
    let (x, y) = control::abs_position(&st.controls, id);
    if !out_x.is_null() {
        unsafe {
            *out_x = x;
        }
    }
    if !out_y.is_null() {
        unsafe {
            *out_y = y;
        }
    }
}

/// Let the window handle Enter while Space still selects the radio button.
#[no_mangle]
pub extern "C" fn anyui_radiobutton_set_pass_enter(id: ControlId, enabled: u32) -> u32 {
    let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == id) else {
        return 0;
    };
    let Some(radio) = control::cast_mut::<controls::radio_button::RadioButton>(
        ctrl, ControlKind::RadioButton,
    ) else {
        return 0;
    };
    radio.pass_enter = enabled != 0;
    1
}

/// The same for a check box: Space still changes its mark.
#[no_mangle]
pub extern "C" fn anyui_checkbox_set_pass_enter(id: ControlId, enabled: u32) -> u32 {
    let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == id) else {
        return 0;
    };
    let Some(check) = control::cast_mut::<controls::checkbox::Checkbox>(ctrl, ControlKind::Checkbox) else {
        return 0;
    };
    check.pass_enter = enabled != 0;
    1
}
