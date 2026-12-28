//! Pictures and symbols in image views, segments and buttons.

use crate::{control, controls};
use crate::control::{Control, ControlId, ControlKind};
use crate::state::state;

/// Set pixel data for an ImageView from a decoded ARGB buffer.
#[no_mangle]
pub extern "C" fn anyui_imageview_set_pixels(id: ControlId, data: *const u32, w: u32, h: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(iv) =
            control::cast_mut::<controls::image_view::ImageView>(ctrl, ControlKind::ImageView)
        {
            let count = (w as usize) * (h as usize);
            if !data.is_null() && count > 0 {
                let slice = unsafe { core::slice::from_raw_parts(data, count) };
                iv.set_pixels(slice, w, h);
            }
        }
    }
}

/// Set the scale mode for an ImageView: 0=None, 1=Fit, 2=Fill, 3=Stretch.
#[no_mangle]
pub extern "C" fn anyui_imageview_set_scale_mode(id: ControlId, mode: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(iv) =
            control::cast_mut::<controls::image_view::ImageView>(ctrl, ControlKind::ImageView)
        {
            if iv.scale_mode != mode {
                iv.scale_mode = mode;
                iv.base.mark_dirty();
            }
        }
    }
}

/// Get the original image dimensions. Returns via out pointers. Returns 1 on success.
#[no_mangle]
pub extern "C" fn anyui_imageview_get_image_size(
    id: ControlId,
    out_w: *mut u32,
    out_h: *mut u32,
) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(iv) =
            control::cast_ref::<controls::image_view::ImageView>(ctrl, ControlKind::ImageView)
        {
            if !out_w.is_null() {
                unsafe {
                    *out_w = iv.img_w;
                }
            }
            if !out_h.is_null() {
                unsafe {
                    *out_h = iv.img_h;
                }
            }
            return 1;
        }
    }
    0
}

/// Clear pixel data from an ImageView.
#[no_mangle]
pub extern "C" fn anyui_imageview_clear(id: ControlId) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(iv) =
            control::cast_mut::<controls::image_view::ImageView>(ctrl, ControlKind::ImageView)
        {
            iv.clear();
        }
    }
}

/// Set the picture of one segment. `symbol` draws only its shape, in the
/// colour of the label. A width of 0 removes the picture.
#[no_mangle]
pub extern "C" fn anyui_segmented_set_icon(id: ControlId, index: u32, data: *const u32, w: u32, h: u32, symbol: u32) {
    let count = (w as usize) * (h as usize);
    if data.is_null() && count != 0 {
        return;
    }
    let pixels = if count == 0 { &[] } else { unsafe { core::slice::from_raw_parts(data, count) } };
    if let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == id) {
        if let Some(control) = control::cast_mut::<controls::segmented::SegmentedControl>(ctrl, ControlKind::SegmentedControl) {
            control.set_icon(index as usize, pixels, w, h, symbol != 0);
        }
    }
}

/// Set pre-rendered icon pixel data for an IconButton.
#[no_mangle]
pub extern "C" fn anyui_iconbutton_set_pixels(id: ControlId, data: *const u32, w: u32, h: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        let count = (w as usize) * (h as usize);
        if data.is_null() || count == 0 {
            return;
        }
        let slice = unsafe { core::slice::from_raw_parts(data, count) };
        match ctrl.kind() {
            ControlKind::IconButton => {
                if let Some(ib) = control::cast_mut::<controls::icon_button::IconButton>(
                    ctrl,
                    ControlKind::IconButton,
                ) {
                    ib.set_icon_pixels(slice, w, h);
                }
            }
            ControlKind::PlainButton => {
                if let Some(pb) = control::cast_mut::<controls::plain_button::PlainButton>(
                    ctrl,
                    ControlKind::PlainButton,
                ) {
                    pb.set_icon_pixels(slice, w, h);
                }
            }
            _ => {}
        }
    }
}

/// A symbol of the system by name, `size` in logical pixels. The button draws
/// it again when the scale of the display changes.
#[no_mangle]
pub extern "C" fn anyui_iconbutton_set_symbol(
    id: ControlId, name: *const u8, len: u32, filled: u32, color: u32, size: u32,
) {
    if name.is_null() || len > 128 || size > 512 {
        return;
    }
    let name = unsafe { core::slice::from_raw_parts(name, len as usize) };
    let Ok(name) = core::str::from_utf8(name) else { return };
    let symbol = controls::icon_button::Symbol { name: name.into(), filled: filled != 0, color, size };
    if let Some(control) = state().controls.iter_mut().find(|c| c.id() == id) {
        controls::icon_button::set_symbol(control, symbol);
    }
}

/// Enable or disable flat toolbar-style rendering for an IconButton.
#[no_mangle]
pub extern "C" fn anyui_iconbutton_set_flat(id: ControlId, flat: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(ib) =
            control::cast_mut::<controls::icon_button::IconButton>(ctrl, ControlKind::IconButton)
        {
            ib.flat = flat != 0;
            ib.base_mut().mark_dirty();
        }
    }
}

/// Puts icon and text into the middle of an IconButton wider than both.
#[no_mangle]
pub extern "C" fn anyui_iconbutton_set_centered(id: ControlId, centered: u32) {
    if let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == id) {
        if let Some(button) = control::cast_mut::<controls::icon_button::IconButton>(ctrl, ControlKind::IconButton) {
            button.centered = centered != 0;
            button.base_mut().mark_dirty();
        }
    }
}
