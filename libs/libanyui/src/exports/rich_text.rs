//! The editor for formatted text.

use crate::{compositor, control, controls};
use crate::control::{ControlId, ControlKind};
use crate::state::state;

fn with_rich<R>(
    id: ControlId,
    f: impl FnOnce(&mut controls::rich_text_editor::RichTextEditor) -> R,
) -> Option<R> {
    let st = state();
    let ctrl = st.controls.iter_mut().find(|c| c.id() == id)?;
    let ed = control::cast_mut::<controls::rich_text_editor::RichTextEditor>(
        ctrl,
        ControlKind::RichTextEditor,
    )?;
    Some(f(ed))
}

fn copy_out(s: &str, buf: *mut u8, cap: u32) -> u32 {
    let bytes = s.as_bytes();
    if !buf.is_null() && cap > 0 {
        let n = bytes.len().min(cap as usize);
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, n) };
    }
    bytes.len() as u32
}

fn str_in<'a>(ptr: *const u8, len: u32) -> alloc::borrow::Cow<'a, str> {
    if ptr.is_null() || len == 0 {
        return alloc::borrow::Cow::Borrowed("");
    }
    let s = unsafe { core::slice::from_raw_parts(ptr, len as usize) };
    alloc::string::String::from_utf8_lossy(s)
}

/// Replace the content with plain text (`>` prefixes become quote levels).
#[no_mangle]
pub extern "C" fn anyui_richtext_set_text(id: ControlId, text: *const u8, len: u32) {
    let s = str_in(text, len);
    with_rich(id, |e| e.set_plain(&s));
}

/// Replace the content with an HTML fragment.
#[no_mangle]
pub extern "C" fn anyui_richtext_set_html(id: ControlId, html: *const u8, len: u32) {
    let s = str_in(html, len);
    with_rich(id, |e| e.set_html(&s));
}

/// Copy the content as an HTML fragment into `buf`; returns the full length.
#[no_mangle]
pub extern "C" fn anyui_richtext_get_html(id: ControlId, buf: *mut u8, cap: u32) -> u32 {
    with_rich(id, |e| copy_out(&e.to_html(), buf, cap)).unwrap_or(0)
}

/// Copy the content as plain text (wrapped at `wrap` columns, 0 = no wrap).
#[no_mangle]
pub extern "C" fn anyui_richtext_get_text(id: ControlId, buf: *mut u8, cap: u32, wrap: u32) -> u32 {
    with_rich(id, |e| copy_out(&e.to_plain(wrap as usize), buf, cap)).unwrap_or(0)
}

/// Insert plain text at the caret (replaces the selection).
#[no_mangle]
pub extern "C" fn anyui_richtext_insert_text(id: ControlId, text: *const u8, len: u32) {
    let s = str_in(text, len);
    with_rich(id, |e| e.insert_text(&s));
}

#[no_mangle]
pub extern "C" fn anyui_richtext_set_prop(id: ControlId, prop: u32, value: u32) {
    with_rich(id, |e| e.set_prop(prop, value));
}

#[no_mangle]
pub extern "C" fn anyui_richtext_get_prop(id: ControlId, prop: u32) -> i32 {
    with_rich(id, |e| e.get_prop(prop)).unwrap_or(0)
}

/// Set (or with an empty URL remove) the link of the selection.
#[no_mangle]
pub extern "C" fn anyui_richtext_set_link(id: ControlId, url: *const u8, len: u32) {
    let s = str_in(url, len);
    with_rich(id, |e| e.set_link(&s));
}

#[no_mangle]
pub extern "C" fn anyui_richtext_get_link(id: ControlId, buf: *mut u8, cap: u32) -> u32 {
    with_rich(id, |e| copy_out(&e.link_at_cursor(), buf, cap)).unwrap_or(0)
}

/// Undo/redo/clear-format/clipboard/select-all and state queries.
#[no_mangle]
pub extern "C" fn anyui_richtext_edit(id: ControlId, op: u32) -> i32 {
    with_rich(id, |e| e.edit_op(op)).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn anyui_richtext_set_read_only(id: ControlId, read_only: u32) {
    with_rich(id, |e| e.read_only = read_only != 0);
}

/// Move the caret to the start (0) or end (1) of the document.
#[no_mangle]
pub extern "C" fn anyui_richtext_move_caret(id: ControlId, to_end: u32) {
    with_rich(id, |e| {
        if to_end != 0 {
            e.set_cursor_to_end()
        } else {
            e.set_cursor_to_start()
        }
    });
}

#[no_mangle]
pub extern "C" fn anyui_richtext_char_count(id: ControlId) -> u32 {
    with_rich(id, |e| e.char_count() as u32).unwrap_or(0)
}

/// Replace the signature block ("-- " separator + `sig`); empty removes it.
#[no_mangle]
pub extern "C" fn anyui_richtext_set_signature(id: ControlId, sig: *const u8, len: u32, is_html: u32) {
    let s = str_in(sig, len);
    with_rich(id, |e| e.set_signature(&s, is_html != 0));
}

#[no_mangle]
pub extern "C" fn anyui_richtext_has_signature(id: ControlId) -> u32 {
    with_rich(id, |e| e.has_signature() as u32).unwrap_or(0)
}

/// Copy the content as HTML with images embedded as `data:` URIs.
#[no_mangle]
pub extern "C" fn anyui_richtext_get_html_embedded(id: ControlId, buf: *mut u8, cap: u32) -> u32 {
    with_rich(id, |e| copy_out(&e.to_html_embedded(), buf, cap)).unwrap_or(0)
}

/// Insert an inline image (PNG/JPEG/GIF file bytes) at the caret.
#[no_mangle]
pub extern "C" fn anyui_richtext_insert_image(id: ControlId, data: *const u8, len: u32) -> u32 {
    if data.is_null() || len == 0 {
        return 0;
    }
    let bytes = unsafe { core::slice::from_raw_parts(data, len as usize) };
    with_rich(id, |e| e.insert_image(bytes) as u32).unwrap_or(0)
}

/// Register an image for `cid:<cid>` references of later `set_html` calls.
#[no_mangle]
pub extern "C" fn anyui_richtext_add_resource(
    id: ControlId,
    cid: *const u8,
    cid_len: u32,
    data: *const u8,
    len: u32,
) -> u32 {
    if data.is_null() || len == 0 {
        return 0;
    }
    let c = str_in(cid, cid_len);
    let bytes = unsafe { core::slice::from_raw_parts(data, len as usize) };
    with_rich(id, |e| e.add_resource(&c, bytes) as u32).unwrap_or(0)
}

/// Number of images the text still references.
#[no_mangle]
pub extern "C" fn anyui_richtext_image_count(id: ControlId) -> u32 {
    with_rich(id, |e| e.used_image_count() as u32).unwrap_or(0)
}

/// Image `n`: `kind` 0 = content id, 1 = MIME type, 2 = file bytes.
/// Returns the full length.
#[no_mangle]
pub extern "C" fn anyui_richtext_image_info(id: ControlId, n: u32, kind: u32, buf: *mut u8, cap: u32) -> u32 {
    with_rich(id, |e| {
        let img = match e.used_image(n as usize) {
            Some(i) => i,
            None => return 0,
        };
        match kind {
            0 => copy_out(&img.cid, buf, cap),
            1 => copy_out(&img.mime, buf, cap),
            _ => {
                if !buf.is_null() && cap > 0 {
                    let k = img.data.len().min(cap as usize);
                    unsafe { core::ptr::copy_nonoverlapping(img.data.as_ptr(), buf, k) };
                }
                img.data.len() as u32
            }
        }
    })
    .unwrap_or(0)
}

/// Select the next occurrence. `flags`: 1 = match case, 2 = backwards.
#[no_mangle]
pub extern "C" fn anyui_richtext_find(id: ControlId, text: *const u8, len: u32, flags: u32) -> u32 {
    let s = str_in(text, len);
    with_rich(id, |e| e.find(&s, flags) as u32).unwrap_or(0)
}

/// Number of occurrences of `text`.
#[no_mangle]
pub extern "C" fn anyui_richtext_count(id: ControlId, text: *const u8, len: u32, flags: u32) -> u32 {
    let s = str_in(text, len);
    with_rich(id, |e| e.count_matches(&s, flags) as u32).unwrap_or(0)
}

/// Replace the current match (and select the next), or all matches when
/// `all` != 0. Returns the number of replacements.
#[no_mangle]
pub extern "C" fn anyui_richtext_replace(
    id: ControlId,
    text: *const u8,
    len: u32,
    with: *const u8,
    with_len: u32,
    flags: u32,
    all: u32,
) -> u32 {
    let s = str_in(text, len);
    let w = str_in(with, with_len);
    with_rich(id, |e| e.replace(&s, &w, flags, all != 0) as u32).unwrap_or(0)
}

fn bytes_out(bytes: &[u8], buf: *mut u8, cap: u32) -> u32 {
    if !buf.is_null() && cap > 0 {
        let n = bytes.len().min(cap as usize);
        unsafe { core::ptr::copy_nonoverlapping(bytes.as_ptr(), buf, n) };
    }
    bytes.len() as u32
}

/// Replace the content with an RTF file. Returns the flags of what a later
/// `anyui_richtext_get_rtf` would not contain, or -1 for a file that is no
/// RTF and -2 for one that is too large. Both leave the content as it was.
#[no_mangle]
pub extern "C" fn anyui_richtext_set_rtf(id: ControlId, data: *const u8, len: u32) -> i32 {
    if data.is_null() {
        return -1;
    }
    let data = unsafe { core::slice::from_raw_parts(data, len as usize) };
    match with_rich(id, |e| e.set_rtf(data)) {
        Some(Ok(losses)) => losses.0 as i32,
        Some(Err(librtf::Error::TooLarge)) => -2,
        _ => -1,
    }
}

/// Copy the content as an RTF file into `buf`; returns the full length.
#[no_mangle]
pub extern "C" fn anyui_richtext_get_rtf(id: ControlId, buf: *mut u8, cap: u32) -> u32 {
    with_rich(id, |e| bytes_out(&e.to_rtf(), buf, cap)).unwrap_or(0)
}

/// Replace the content with exactly this text. 0 if it is too long.
#[no_mangle]
pub extern "C" fn anyui_richtext_set_lines(id: ControlId, text: *const u8, len: u32) -> u32 {
    let s = str_in(text, len);
    with_rich(id, |e| e.set_lines(&s) as u32).unwrap_or(0)
}

/// Copy the text without additions such as list markers.
#[no_mangle]
pub extern "C" fn anyui_richtext_get_lines(id: ControlId, buf: *mut u8, cap: u32) -> u32 {
    with_rich(id, |e| copy_out(&e.lines(), buf, cap)).unwrap_or(0)
}

/// Copy the selected text.
#[no_mangle]
pub extern "C" fn anyui_richtext_get_selected(id: ControlId, buf: *mut u8, cap: u32) -> u32 {
    with_rich(id, |e| copy_out(&e.selected_text(), buf, cap)).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn anyui_richtext_set_font_name(id: ControlId, name: *const u8, len: u32) {
    let s = str_in(name, len);
    with_rich(id, |e| e.set_font_name(&s));
}

#[no_mangle]
pub extern "C" fn anyui_richtext_get_font_name(id: ControlId, buf: *mut u8, cap: u32) -> u32 {
    with_rich(id, |e| copy_out(e.font_name(), buf, cap)).unwrap_or(0)
}

#[no_mangle]
pub extern "C" fn anyui_richtext_insert_table(id: ControlId, rows: u32, columns: u32) -> u32 {
    with_rich(id, |e| e.insert_table(rows as usize, columns as usize) as u32).unwrap_or(0)
}

/// Lay the text out on pages of this size in logical pixels and copy what is
/// on them, in the form that `libanyui_client::RichPages` reads.
#[no_mangle]
pub extern "C" fn anyui_richtext_pages(id: ControlId, width: u32, height: u32, buf: *mut u8, cap: u32) -> u32 {
    with_rich(id, |e| bytes_out(&e.pages(width, height), buf, cap)).unwrap_or(0)
}

/// Attach an HTML version to the text last set with `anyui_clipboard_set`
/// (formatted paste in rich text editors). A later text set discards it.
#[no_mangle]
pub extern "C" fn anyui_clipboard_set_html(data: *const u8, len: u32) {
    if !data.is_null() && len > 0 {
        let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
        compositor::clipboard_set_html(slice);
    }
}

/// Copy the HTML version of the clipboard into `out`; returns its full
/// length (0 = none).
#[no_mangle]
pub extern "C" fn anyui_clipboard_get_html(out: *mut u8, capacity: u32) -> u32 {
    match compositor::clipboard_get_html() {
        Some(data) => {
            let n = data.len().min(capacity as usize);
            if !out.is_null() && n > 0 {
                unsafe { core::ptr::copy_nonoverlapping(data.as_ptr(), out, n) };
            }
            data.len() as u32
        }
        None => 0,
    }
}
