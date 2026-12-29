//! The tree of nodes.

use crate::{control, controls};
use crate::control::{Control, ControlId, ControlKind};
use crate::state::state;

fn as_tree_view(
    ctrl: &mut alloc::boxed::Box<dyn Control>,
) -> Option<&mut controls::tree_view::TreeView> {
    control::cast_mut(ctrl, ControlKind::TreeView)
}

fn as_tree_view_ref(
    ctrl: &alloc::boxed::Box<dyn Control>,
) -> Option<&controls::tree_view::TreeView> {
    control::cast_ref(ctrl, ControlKind::TreeView)
}

#[no_mangle]
pub extern "C" fn anyui_treeview_add_node(
    id: ControlId,
    parent_index: u32,
    text: *const u8,
    text_len: u32,
) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            let parent = if parent_index == u32::MAX {
                None
            } else {
                Some(parent_index as usize)
            };
            let slice = if !text.is_null() && text_len > 0 {
                unsafe { core::slice::from_raw_parts(text, text_len as usize) }
            } else {
                &[]
            };
            return tv.add_node(parent, slice) as u32;
        }
    }
    u32::MAX
}

#[no_mangle]
pub extern "C" fn anyui_treeview_remove_node(id: ControlId, index: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            tv.remove_node(index as usize);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_set_node_text(
    id: ControlId,
    index: u32,
    text: *const u8,
    text_len: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            let slice = if !text.is_null() && text_len > 0 {
                unsafe { core::slice::from_raw_parts(text, text_len as usize) }
            } else {
                &[]
            };
            tv.set_node_text(index as usize, slice);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_set_node_icon(
    id: ControlId,
    index: u32,
    pixels: *const u32,
    w: u32,
    h: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            if !pixels.is_null() && w > 0 && h > 0 {
                let count = (w * h) as usize;
                let slice = unsafe { core::slice::from_raw_parts(pixels, count) };
                tv.set_node_icon(index as usize, slice, w as u16, h as u16);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_set_node_style(id: ControlId, index: u32, style: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            tv.set_node_style(index as usize, style);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_set_node_text_color(id: ControlId, index: u32, color: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            tv.set_node_text_color(index as usize, color);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_set_expanded(id: ControlId, index: u32, expanded: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            tv.set_expanded(index as usize, expanded != 0);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_get_expanded(id: ControlId, index: u32) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view_ref(ctrl) {
            return tv.is_expanded(index as usize) as u32;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_treeview_get_selected(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view_ref(ctrl) {
            return tv.selected().map_or(u32::MAX, |s| s as u32);
        }
    }
    u32::MAX
}

#[no_mangle]
pub extern "C" fn anyui_treeview_get_hovered(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view_ref(ctrl) {
            return tv.hovered().map_or(u32::MAX, |s| s as u32);
        }
    }
    u32::MAX
}

/// The compositor captures the pointer during a drag, so normal hover can be stale.
#[no_mangle]
pub extern "C" fn anyui_treeview_drop_node(id: ControlId) -> u32 {
    let st = state();
    let Some(drag) = st.incoming_drag.as_ref().filter(|d| d.target_control == Some(id)) else {
        return u32::MAX;
    };
    let (x, y) = control::abs_position(&st.controls, id);
    st.controls.iter().find(|c| c.id() == id)
        .and_then(as_tree_view_ref)
        .and_then(|tree| tree.node_at(drag.pointer_x - x, drag.pointer_y - y))
        .map_or(u32::MAX, |node| node as u32)
}

#[no_mangle]
pub extern "C" fn anyui_treeview_set_selected(id: ControlId, index: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            if index == u32::MAX {
                tv.set_selected(None);
            } else {
                tv.set_selected(Some(index as usize));
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_clear(id: ControlId) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            tv.clear();
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_get_scroll(id: ControlId) -> i32 {
    let st = state();
    let tree = st.controls.iter().find(|c| c.id() == id).and_then(as_tree_view_ref);
    tree.map_or(0, |tv| tv.scroll())
}

#[no_mangle]
pub extern "C" fn anyui_treeview_set_scroll(id: ControlId, scroll: i32) {
    let st = state();
    if let Some(tv) = st.controls.iter_mut().find(|c| c.id() == id).and_then(as_tree_view) {
        tv.set_scroll(scroll);
    }
}

/// Context menu of one row, 0 for that of the whole tree.
#[no_mangle]
pub extern "C" fn anyui_treeview_set_node_menu(id: ControlId, node: u32, menu: ControlId) {
    let st = state();
    if let Some(tv) = st.controls.iter_mut().find(|c| c.id() == id).and_then(as_tree_view) {
        tv.set_node_menu(node as usize, (menu != 0).then_some(menu));
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_get_node_count(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view_ref(ctrl) {
            return tv.node_count() as u32;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_treeview_set_indent_width(id: ControlId, width: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            let w = width.max(8);
            if tv.indent_width != w {
                tv.indent_width = w;
                tv.base.mark_dirty();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_treeview_set_row_height(id: ControlId, height: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tv) = as_tree_view(ctrl) {
            let h = height.max(16);
            if tv.row_height != h {
                tv.row_height = h;
                tv.base.mark_dirty();
            }
        }
    }
}
