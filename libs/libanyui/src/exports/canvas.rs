//! Drawing on a canvas, and its mouse.

use alloc::boxed::Box;

use crate::{control, controls, draw};
use crate::control::{Control, ControlId, ControlKind};
use crate::state::state;

#[no_mangle]
pub extern "C" fn anyui_canvas_set_pixel(id: ControlId, x: i32, y: i32, color: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(canvas) =
            control::cast_mut::<controls::canvas::Canvas>(ctrl, ControlKind::Canvas)
        {
            canvas.set_pixel(x, y, color);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_canvas_clear(id: ControlId, color: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(canvas) =
            control::cast_mut::<controls::canvas::Canvas>(ctrl, ControlKind::Canvas)
        {
            canvas.clear(color);
            canvas.base.mark_dirty();
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_canvas_fill_rect(
    id: ControlId,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    color: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(canvas) =
            control::cast_mut::<controls::canvas::Canvas>(ctrl, ControlKind::Canvas)
        {
            canvas.fill_rect(x, y, w, h, color);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_canvas_draw_line(
    id: ControlId,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(canvas) =
            control::cast_mut::<controls::canvas::Canvas>(ctrl, ControlKind::Canvas)
        {
            canvas.draw_line(x0, y0, x1, y1, color);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_canvas_draw_rect(
    id: ControlId,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    color: u32,
    thickness: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(canvas) =
            control::cast_mut::<controls::canvas::Canvas>(ctrl, ControlKind::Canvas)
        {
            canvas.draw_rect(x, y, w, h, color, thickness);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_canvas_draw_circle(
    id: ControlId,
    cx: i32,
    cy: i32,
    radius: i32,
    color: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(canvas) =
            control::cast_mut::<controls::canvas::Canvas>(ctrl, ControlKind::Canvas)
        {
            canvas.draw_circle(cx, cy, radius, color);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_canvas_fill_circle(
    id: ControlId,
    cx: i32,
    cy: i32,
    radius: i32,
    color: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(canvas) =
            control::cast_mut::<controls::canvas::Canvas>(ctrl, ControlKind::Canvas)
        {
            canvas.fill_circle(cx, cy, radius, color);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_canvas_get_buffer(id: ControlId) -> *mut u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(canvas) =
            control::cast_mut::<controls::canvas::Canvas>(ctrl, ControlKind::Canvas)
        {
            return canvas.pixels.as_mut_ptr();
        }
    }
    core::ptr::null_mut()
}

/// Draw a control that belongs to no window into `pixels`, for programs that
/// paint their controls themselves. `w` and `h` are logical, `width` and `height`
/// the size of the memory in physical pixels. `look`: 1 pressed, 2 disabled,
/// 4 focused, 8 under the pointer, 16 for a dark and 32 for a light background
/// instead of the one of the desktop. A `color` of 0 keeps the usual one.
/// Colours are not multiplied by their alpha. Returns 1 if something was drawn.
#[no_mangle]
pub extern "C" fn anyui_draw_control(
    kind: u32,
    value: u32,
    look: u32,
    color: u32,
    w: u32,
    h: u32,
    text: *const u8,
    text_len: u32,
    pixels: *mut u32,
    width: u32,
    height: u32,
) -> u32 {
    let kind = ControlKind::from_u32(kind);
    if pixels.is_null() || w == 0 || h == 0 || width == 0 || height == 0 || kind == ControlKind::Window {
        return 0;
    }
    let text = if text.is_null() || text_len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(text, text_len as usize) }
    };
    let scheme = (look >> 4 & 3) as u8;
    crate::theme::with_scheme(if scheme == 3 { 0 } else { scheme }, || {
        let mut control = controls::create_control(kind, 0, 0, 0, 0, w, h, text);
        if color != 0 {
            control.set_color(color);
        }
        if look & 1 != 0 {
            control.handle_mouse_down(w as i32 / 2, h as i32 / 2, 1);
        }
        let base = control.base_mut();
        (base.w, base.h) = (w, h);
        base.disabled = look & 2 != 0;
        base.focused = look & 4 != 0;
        base.hovered = look & 9 != 0;
        control.set_state(value);
        // The first step takes over the state, the second one ends a motion.
        control.advance_motion(0);
        control.advance_motion(10_000);
        control.render(&draw::Surface::new(pixels, width, height), 0, 0);
    });
    1
}

/// Set a fixed pixel buffer without changing the logical widget bounds.
/// (0, 0) resumes automatic sizing. The previous buffer survives a failure.
#[no_mangle]
pub extern "C" fn anyui_canvas_set_pixel_size(id: ControlId, w: u32, h: u32) -> u32 {
    state().controls.iter_mut().find(|c| c.id() == id)
        .and_then(as_canvas).is_some_and(|cv| cv.set_pixel_size(w, h)) as u32
}

#[no_mangle]
pub extern "C" fn anyui_canvas_get_stride(id: ControlId) -> u32 {
    state().controls.iter().find(|c| c.id() == id)
        .and_then(as_canvas_ref).map_or(0, |cv| cv.stride())
}

/// Get the canvas height (in pixels).
#[no_mangle]
pub extern "C" fn anyui_canvas_get_height(id: ControlId) -> u32 {
    state().controls.iter().find(|c| c.id() == id)
        .and_then(as_canvas_ref).map_or(0, |cv| cv.height())
}

fn as_canvas(ctrl: &mut Box<dyn Control>) -> Option<&mut controls::canvas::Canvas> {
    control::cast_mut(ctrl, ControlKind::Canvas)
}

pub(crate) fn as_canvas_ref(ctrl: &Box<dyn Control>) -> Option<&controls::canvas::Canvas> {
    control::cast_ref(ctrl, ControlKind::Canvas)
}

/// Bit 0 enables mouse tracking. Bit 1 reserves Tab for the focused canvas.
#[no_mangle]
pub extern "C" fn anyui_canvas_set_interactive(id: ControlId, flags: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas(ctrl) {
            cv.interactive = flags & 1 != 0;
            cv.capture_tab = flags & 2 != 0;
        }
    }
}

/// Get last mouse position and button state. Returns via out pointers.
#[no_mangle]
pub extern "C" fn anyui_canvas_get_mouse(
    id: ControlId,
    out_x: *mut i32,
    out_y: *mut i32,
    out_button: *mut u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas_ref(ctrl) {
            let input = cv.callback_input.unwrap_or_else(|| cv.pointer_sample());
            if !out_x.is_null() {
                unsafe {
                    *out_x = input.x;
                }
            }
            if !out_y.is_null() {
                unsafe {
                    *out_y = input.y;
                }
            }
            if !out_button.is_null() {
                unsafe {
                    *out_button = input.button;
                }
            }
        }
    }
}

/// Get the most recent wheel-scroll delta on this canvas. Positive
/// values are wheel-up, negative wheel-down. Returns 0 when no scroll
/// event has been received yet, or the canvas id is invalid. Apps
/// typically read this from an EVENT_SCROLL handler registered via
/// `Control::on_scroll_raw` to react to scroll direction.
#[no_mangle]
pub extern "C" fn anyui_canvas_get_wheel(id: ControlId) -> i32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas_ref(ctrl) {
            return cv.callback_input.map_or(cv.last_wheel_dz, |input| input.wheel);
        }
    }
    0
}

/// Draw a filled ellipse.
#[no_mangle]
pub extern "C" fn anyui_canvas_fill_ellipse(
    id: ControlId,
    cx: i32,
    cy: i32,
    rx: i32,
    ry: i32,
    color: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas(ctrl) {
            cv.fill_ellipse(cx, cy, rx, ry, color);
        }
    }
}

/// Draw an ellipse outline.
#[no_mangle]
pub extern "C" fn anyui_canvas_draw_ellipse(
    id: ControlId,
    cx: i32,
    cy: i32,
    rx: i32,
    ry: i32,
    color: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas(ctrl) {
            cv.draw_ellipse(cx, cy, rx, ry, color);
        }
    }
}

/// Flood fill starting from (x, y) with the given color.
#[no_mangle]
pub extern "C" fn anyui_canvas_flood_fill(id: ControlId, x: i32, y: i32, color: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas(ctrl) {
            cv.flood_fill(x, y, color);
        }
    }
}

/// Draw a thick line (filled circles at each Bresenham step).
#[no_mangle]
pub extern "C" fn anyui_canvas_draw_thick_line(
    id: ControlId,
    x0: i32,
    y0: i32,
    x1: i32,
    y1: i32,
    color: u32,
    thickness: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas(ctrl) {
            cv.draw_thick_line(x0, y0, x1, y1, color, thickness);
        }
    }
}

/// Read a single pixel value. Returns 0 if out of bounds.
#[no_mangle]
pub extern "C" fn anyui_canvas_get_pixel(id: ControlId, x: i32, y: i32) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas_ref(ctrl) {
            return cv.get_pixel(x, y);
        }
    }
    0
}

/// Copy pixels from a source buffer into the canvas.
#[no_mangle]
pub extern "C" fn anyui_canvas_copy_from(id: ControlId, src: *const u32, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas(ctrl) {
            if !src.is_null() && len > 0 {
                let slice = unsafe { core::slice::from_raw_parts(src, len as usize) };
                cv.copy_pixels_from(slice);
            }
        }
    }
}

/// Copy one part of a picture as large as the canvas and draw only that again.
/// `area` points to left, top, width and height in pixels of the canvas.
#[no_mangle]
pub extern "C" fn anyui_canvas_update_rect(id: ControlId, src: *const u32, len: u32, area: *const u32) {
    if src.is_null() || area.is_null() {
        return;
    }
    let st = state();
    if let Some(cv) = st.controls.iter_mut().find(|c| c.id() == id).and_then(as_canvas) {
        let src = unsafe { core::slice::from_raw_parts(src, len as usize) };
        let [x, y, w, h] = unsafe { core::ptr::read_unaligned(area as *const [u32; 4]) };
        cv.update_rect(src, x, y, w, h);
    }
}

/// Copy canvas pixels into a destination buffer. Returns number of pixels copied.
#[no_mangle]
pub extern "C" fn anyui_canvas_copy_to(id: ControlId, dst: *mut u32, len: u32) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas_ref(ctrl) {
            if !dst.is_null() && len > 0 {
                let slice = unsafe { core::slice::from_raw_parts_mut(dst, len as usize) };
                return cv.copy_pixels_to(slice) as u32;
            }
        }
    }
    0
}

/// Draw text into a Canvas pixel buffer using the system font engine (libfont).
///
/// - `font_id`: 0 = system, 1 = bold, 2 = thin, 3 = italic, 4 = mono (JetBrains Mono)
/// - `size`: font size in pixels
#[no_mangle]
pub extern "C" fn anyui_canvas_draw_text(
    id: ControlId,
    x: i32,
    y: i32,
    color: u32,
    font_id: u32,
    size: u16,
    text_ptr: *const u8,
    text_len: u32,
) {
    if text_ptr.is_null() || text_len == 0 {
        return;
    }
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cv) = as_canvas(ctrl) {
            let w = cv.stride();
            let h = cv.height();
            let ptr = cv.pixels.as_mut_ptr();
            draw::ensure_libfont();
            let text = unsafe { core::slice::from_raw_parts(text_ptr, text_len as usize) };
            draw::draw_text_to_buf(ptr, w, h, x, y, color, font_id, size, text);
            cv.base.mark_dirty();
        }
    }
}
