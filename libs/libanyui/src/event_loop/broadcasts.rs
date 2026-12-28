//! What the desktop tells every program: another scale, theme or font smoothing,
//! clicks on status icons and the windows of other programs.

use alloc::vec::Vec;

use crate::{compositor, control};
use crate::event_loop::callbacks::{PendingCallback, fire_event_callback};
use crate::event_loop::menus::dismiss_popup;
use crate::event_loop::tree::mark_tree_dirty;
use crate::state::AnyuiState;

/// The scale of the screen changed. Every window gets a surface of the new size
/// before anything else happens to it.
pub(crate) fn scale_changed(
    st: &mut AnyuiState,
    all_events: &[[u32; 5]],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    let scale = crate::theme::scale_factor();
    if st.applied_scale != scale {
        st.applied_scale = scale;
        dismiss_popup(st);
        st.tooltip_pending_id = None;
        for wi in 0..st.comp_windows.len() {
            let cw = &mut st.comp_windows[wi];
            if all_events.iter().any(|e| e[0] == compositor::EVT_RESIZE && e[1] == cw.window_id) {
                continue;
            }
            let win_id = st.windows[wi];
            let fixed = crate::window_fit::applies(cw.flags);
            let logical = if fixed {
                crate::window_fit::size(cw.wanted, cw.flags)
            } else {
                (cw.logical_width, cw.logical_height)
            };
            let physical = (crate::theme::scale(logical.0), crate::theme::scale(logical.1));
            if cw.saved_logical_size_fs.is_some() ||
                !cw.replace_surface(st.channel_id, physical, logical) {
                // Keep fullscreen at the output resolution. A failed
                // allocation must keep the original mapping and stride.
                cw.logical_width = crate::theme::unscale_u32(cw.width).max(1);
                cw.logical_height = crate::theme::unscale_u32(cw.height).max(1);
            }
            cw.dirty = true;
            cw.dirty_rect = None;
            let view = (cw.logical_width, cw.logical_height);
            let wanted = if fixed { cw.wanted } else { view };
            crate::window_fit::arrange(st, wi, view, wanted);
            if let Some(idx) = control::find_idx(&st.controls, win_id) {
                mark_tree_dirty(&mut st.controls, idx);
                crate::layout::perform_layout(&mut st.controls, win_id);
                fire_event_callback(&st.controls, win_id, control::EVENT_RESIZE, pending_cbs);
            }
        }
        for control in &mut st.controls {
            crate::controls::icon_button::redraw_symbol(control);
        }
        st.needs_layout = true;
    }
}

/// Clicks on the status icons of the program.
pub(crate) fn status_icon_events(
    st: &mut AnyuiState,
    all_events: &mut [[u32; 5]],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    for ev in all_events.iter_mut() {
        if ev[0] == compositor::EVT_STATUS_ICON_SECONDARY {
            crate::tray::secondary(st, ev);
            ev[0] = 0;
        } else if ev[0] == compositor::EVT_STATUS_ICON_CLICK {
            let icon_id = ev[2];
            if let Some((cb, ud)) = crate::tray::clicked(st, ev) {
                pending_cbs.push(PendingCallback {
                    sample: None,
                    id: icon_id,
                    event_type: compositor::EVT_STATUS_ICON_CLICK,
                    cb,
                    userdata: ud,
                });
            }
            ev[0] = 0; // consume
        }
    }
}

/// Theme, font smoothing and the windows of other programs.
pub(crate) fn broadcasts(
    st: &mut AnyuiState,
    all_events: &[[u32; 5]],
    pending_cbs: &mut Vec<PendingCallback>,
) {
    for ev in all_events.iter() {
        if ev[0] == 0 {
            continue;
        }
        match ev[0] {
            // EVT_THEME_CHANGED (0x0050): mark all windows dirty so every
            // control re-renders with the new theme palette.
            0x0050 => {
                if let Some(change) = crate::theme::take_change() {
                    for ctrl in st.controls.iter_mut() {
                        control::apply_palette(ctrl.as_mut(), &change);
                    }
                }
                for &win_id in &st.windows {
                    if let Some(idx) = crate::control::find_idx(&st.controls, win_id) {
                        mark_tree_dirty(&mut st.controls, idx);
                        fire_event_callback(
                            &st.controls,
                            win_id,
                            control::EVENT_THEME_CHANGED,
                            pending_cbs,
                        );
                    }
                }
            }
            // EVT_FONT_SMOOTHING_CHANGED (0x0051): mark all windows dirty
            // so text re-renders with the new smoothing mode.
            0x0051 => {
                for &win_id in &st.windows {
                    if let Some(idx) = crate::control::find_idx(&st.controls, win_id) {
                        mark_tree_dirty(&mut st.controls, idx);
                    }
                }
            }
            // The scale snapshot above also handles coalesced or lost broadcasts.
            0x0052 => {}
            0x0060 => {
                // EVT_WINDOW_OPENED: ev[1] = app_tid
                if let Some((cb, ud)) = st.on_window_opened {
                    pending_cbs.push(PendingCallback {
                        sample: None,
                        id: ev[1],
                        event_type: 0x0060,
                        cb,
                        userdata: ud,
                    });
                }
            }
            0x0061 => {
                // EVT_WINDOW_CLOSED: ev[1] = app_tid
                if let Some((cb, ud)) = st.on_window_closed {
                    pending_cbs.push(PendingCallback {
                        sample: None,
                        id: ev[1],
                        event_type: 0x0061,
                        cb,
                        userdata: ud,
                    });
                }
            }
            0x0064 => {
                // EVT_WINDOW_LIST_ENTRY: ev[1] = app_tid
                st.window_list_buffer.push(ev[1]);
            }
            0x0065 => {
                // EVT_WINDOW_LIST_END: ev[1] = count
                if let Some((cb, ud)) = st.on_window_list {
                    pending_cbs.push(PendingCallback {
                        sample: None,
                        id: ev[1], // count
                        event_type: 0x0065,
                        cb,
                        userdata: ud,
                    });
                }
                // Buffer is cleared on next request_window_list() call
            }
            _ => {}
        }
    }
}
