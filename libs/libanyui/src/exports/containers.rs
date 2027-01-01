//! Controls that hold others: tables, split views, scroll views and tabs.

use alloc::boxed::Box;

use crate::{control, controls};
use crate::control::{Control, ControlId, ControlKind};
use crate::state::{mark_needs_layout, state};

#[no_mangle]
pub extern "C" fn anyui_set_columns(id: ControlId, columns: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tl) =
            control::cast_mut::<controls::table_layout::TableLayout>(ctrl, ControlKind::TableLayout)
        {
            tl.columns = columns;
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_row_height(id: ControlId, row_height: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tl) =
            control::cast_mut::<controls::table_layout::TableLayout>(ctrl, ControlKind::TableLayout)
        {
            tl.row_height = row_height;
        }
    }
}

/// Set per-column pixel widths for a TableLayout.
///
/// `widths` is a pointer to an array of `len` u32 values. The first N-1
/// entries are used as-is; the last column receives the remaining available
/// width. Passing `len=0` resets to equal-distribution (default).
#[no_mangle]
pub extern "C" fn anyui_set_column_widths(id: ControlId, widths: *const u32, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tl) =
            control::cast_mut::<controls::table_layout::TableLayout>(ctrl, ControlKind::TableLayout)
        {
            if len == 0 || widths.is_null() {
                tl.col_widths.clear();
            } else {
                let slice = unsafe { core::slice::from_raw_parts(widths, len as usize) };
                tl.col_widths = slice.to_vec();
            }
        }
    }
}

/// Helper to downcast a control to SplitView.
fn as_split_view(ctrl: &mut Box<dyn Control>) -> Option<&mut controls::split_view::SplitView> {
    control::cast_mut(ctrl, ControlKind::SplitView)
}

#[no_mangle]
pub extern "C" fn anyui_set_split_ratio(id: ControlId, ratio: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(sv) = as_split_view(ctrl) {
            let r = ratio.min(100);
            if sv.split_ratio != r || sv.first_size != 0 {
                sv.split_ratio = r;
                sv.first_size = 0;
                sv.sync_divider();
                sv.base.state = r;
                sv.base.mark_dirty();
                // The panes change size: children must be laid out again.
                mark_needs_layout();
            }
        }
    }
}

/// Give the first pane a fixed extent in logical pixels. Zero returns to the ratio.
#[no_mangle]
pub extern "C" fn anyui_splitview_set_first_size(id: ControlId, size: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(sv) = as_split_view(ctrl) {
            if sv.first_size != size {
                sv.first_size = size;
                sv.sync_divider();
                sv.base.mark_dirty();
                mark_needs_layout();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_min_split(id: ControlId, min_ratio: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(sv) = as_split_view(ctrl) {
            sv.min_ratio = min_ratio.min(100);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_set_max_split(id: ControlId, max_ratio: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(sv) = as_split_view(ctrl) {
            sv.max_ratio = max_ratio.min(100);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_splitview_set_resizable(id: ControlId, resizable: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(sv) = as_split_view(ctrl) {
            sv.resizable = resizable != 0;
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_scrollview_get_offsets(id: ControlId, out_x: *mut i32, out_y: *mut i32) {
    let st = state();
    let (x, y) = controls::scroll_view::scroll_offsets(&st.controls, id);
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

#[no_mangle]
pub extern "C" fn anyui_scrollview_set_offsets(id: ControlId, x: i32, y: i32) {
    let st = state();
    if let Some(idx) = control::find_idx(&st.controls, id) {
        // The content may have changed since the last layout.
        controls::scroll_view::remeasure(&mut st.controls, idx);
        if let Some(sv) = control::cast_mut::<controls::scroll_view::ScrollView>(
            &mut st.controls[idx],
            control::ControlKind::ScrollView,
        ) {
            sv.set_scroll_offsets(x, y);
        }
    }
}

fn as_tabbar(ctrl: &mut Box<dyn Control>) -> Option<&mut controls::tabbar::TabBar> {
    control::cast_mut(ctrl, ControlKind::TabBar)
}

/// Show or hide the "+" (new-tab) button on a TabBar.
#[no_mangle]
pub extern "C" fn anyui_tabbar_show_plus(id: ControlId, show: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tb) = as_tabbar(ctrl) {
            tb.show_plus = show != 0;
            tb.text_base.base.mark_dirty();
        }
    }
}

/// So many tabs at the start of a TabBar are pinned: they stay in view and show
/// a pin where others have the close button. `menu` is their context menu, 0
/// takes that of the other tabs. A click on the pin reports as a close request.
#[no_mangle]
pub extern "C" fn anyui_tabbar_set_pinned(id: ControlId, count: u32, menu: ControlId) {
    if let Some(bar) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_tabbar) {
        bar.set_pinned(count as usize, (menu != 0).then_some(menu));
    }
}

/// A tab that is at work shows a small turning ring in place of its icon.
#[no_mangle]
pub extern "C" fn anyui_tabbar_set_busy(id: ControlId, tab: u32, busy: u32) {
    if let Some(bar) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_tabbar) {
        bar.set_busy(tab as usize, busy != 0);
    }
}

/// The tab that was pressed last, for its context menu. u32::MAX is none.
#[no_mangle]
pub extern "C" fn anyui_tabbar_get_pressed(id: ControlId) -> u32 {
    let bar = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_tabbar);
    bar.and_then(|bar| bar.pressed_tab()).map_or(u32::MAX, |tab| tab as u32)
}

/// Set or clear a per-tab ARGB icon on a TabBar.
#[no_mangle]
pub extern "C" fn anyui_tabbar_set_tab_icon(
    id: ControlId,
    index: u32,
    data: *const u32,
    w: u32,
    h: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tb) = as_tabbar(ctrl) {
            if data.is_null() || w == 0 || h == 0 {
                tb.set_tab_icon(index as usize, None, 0, 0);
            } else {
                let len = (w as usize).saturating_mul(h as usize);
                let slice = unsafe { core::slice::from_raw_parts(data, len) };
                tb.set_tab_icon(index as usize, Some(slice), w, h);
            }
        }
    }
}
