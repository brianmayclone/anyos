//! Menus and tooltips.

use alloc::vec::Vec;

use crate::{control, event_loop, popup, popup_layout};
use crate::control::ControlId;
use crate::state::{AnyuiState, state};

#[no_mangle]
pub extern "C" fn anyui_set_context_menu(id: ControlId, menu_id: ControlId) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().context_menu = Some(menu_id).filter(|&m| m != 0);
    }
}

/// Programmatically open a control's context menu below the control.
/// Used for hamburger menus that open on left-click instead of right-click.
#[no_mangle]
pub extern "C" fn anyui_open_popup(id: ControlId) {
    let st = state();

    // Find the control and its context menu.
    let ctrl_idx = match st.controls.iter().position(|c| c.id() == id) {
        Some(i) => i,
        None => return,
    };
    let menu_id = match st.controls[ctrl_idx].base().context_menu {
        Some(m) => m,
        None => return,
    };
    open_popup(st, id, menu_id, false, None);
}

/// Open the context menu of a control at a place of its window, in logical
/// pixels. A negative place is that of the pointer.
#[no_mangle]
pub extern "C" fn anyui_open_popup_at(id: ControlId, x: i32, y: i32) {
    let st = state();
    let Some(ctrl_idx) = control::find_idx(&st.controls, id) else { return };
    let Some(menu_id) = st.controls[ctrl_idx].base().context_menu else { return };
    let place = if x < 0 || y < 0 { (st.last_mouse_x, st.last_mouse_y) } else { (x, y) };
    open_popup(st, id, menu_id, false, Some(place));
}

pub(crate) fn open_popup(
    st: &mut AnyuiState,
    id: ControlId,
    menu_id: ControlId,
    align_right: bool,
    place: Option<(i32, i32)>,
) {
    // Removing a previous transient menu can shift the owner and menu indices.
    event_loop::menus::dismiss_popup_pub(st);
    let Some(ctrl_idx) = control::find_idx(&st.controls, id) else { return };
    let Some(mi) = control::find_idx(&st.controls, menu_id) else { return };

    // Compute absolute position by walking up the parent chain.
    let mut abs_x: i32 = 0;
    let mut abs_y: i32 = 0;
    let mut cur = ctrl_idx;
    let ctrl_h = st.controls[ctrl_idx].base().h;
    loop {
        let b = st.controls[cur].base();
        abs_x += b.x;
        abs_y += b.y;
        let pid = b.parent;
        if pid == 0 {
            break;
        }
        match st.controls.iter().position(|c| c.id() == pid) {
            Some(pi) => cur = pi,
            None => break,
        }
    }
    // Position the popup below the control.
    let popup_anchor_x = if align_right {
        abs_x + st.controls[ctrl_idx].base().w as i32 - st.controls[mi].base().w as i32
    } else {
        abs_x
    };
    // Find the owning window for this control.
    let win_ctrl_id: ControlId;
    let mut walk = ctrl_idx;
    loop {
        let b = st.controls[walk].base();
        if b.parent == 0 || st.controls[walk].kind() == control::ControlKind::Window {
            win_ctrl_id = st.controls[walk].id();
            break;
        }
        match st.controls.iter().position(|c| c.id() == b.parent) {
            Some(pi) => walk = pi,
            None => {
                win_ctrl_id = st.controls[walk].id();
                break;
            }
        }
    }
    let wi = match st.windows.iter().position(|&w| w == win_ctrl_id) {
        Some(i) => i,
        None => return,
    };
    let (anchor, kind) = match place {
        Some((x, y)) => ((x, y, 0, 0), popup_layout::Kind::Pointer),
        None => (
            (popup_anchor_x, abs_y, st.controls[ctrl_idx].base().w, ctrl_h),
            popup_layout::Kind::List,
        ),
    };
    popup::open(st, wi, menu_id, anchor, kind, popup::Owner::Menu);
}

/// Set tooltip text for a control. Pass empty text (len=0) to remove.
#[no_mangle]
pub extern "C" fn anyui_set_tooltip(id: ControlId, text: *const u8, len: u32) {
    let st = state();
    let bytes = if len > 0 && !text.is_null() {
        unsafe { core::slice::from_raw_parts(text, len as usize) }.to_vec()
    } else {
        Vec::new()
    };
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        ctrl.base_mut().tooltip_text = bytes.clone();
    }
    // If the control is currently hovered, update the tooltip display immediately
    // instead of waiting for the next MouseEnter (which will never fire while
    // the cursor stays on the same control).
    if st.hovered == Some(id) {
        if bytes.is_empty() {
            // Remove pending schedule and hide any visible tooltip.
            st.tooltip_pending_id = None;
            if let Some(tip_id) = st.active_tooltip {
                if let Some(ti) = crate::control::find_idx(&st.controls, tip_id) {
                    if st.controls[ti].base().visible {
                        st.controls[ti].base_mut().visible = false;
                        st.controls[ti].base_mut().mark_dirty();
                    }
                }
            }
        } else {
            // Schedule a quick re-show (50 ms) so the tooltip text updates
            // as the cursor moves over different segments / items.
            st.tooltip_pending_id = Some(id);
            // Pretend hover started 450 ms ago so the 500 ms delay fires in ~50 ms.
            st.tooltip_hover_start = crate::syscall::uptime_ms().wrapping_sub(450);
        }
    }
}
