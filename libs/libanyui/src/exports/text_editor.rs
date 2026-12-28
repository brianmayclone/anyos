//! The editor for source text.

use alloc::vec::Vec;

use crate::{compositor, control, controls};
use crate::control::{Control, ControlId, ControlKind};
use crate::state::state;

fn as_text_editor(
    ctrl: &mut alloc::boxed::Box<dyn Control>,
) -> Option<&mut controls::text_editor::TextEditor> {
    control::cast_mut(ctrl, ControlKind::TextEditor)
}

pub(crate) fn as_text_editor_ref(
    ctrl: &alloc::boxed::Box<dyn Control>,
) -> Option<&controls::text_editor::TextEditor> {
    control::cast_ref(ctrl, ControlKind::TextEditor)
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_set_text(id: ControlId, data: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            if !data.is_null() && len > 0 {
                let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
                te.set_text(slice);
            } else {
                te.set_text(&[]);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_get_text(id: ControlId, buf: *mut u8, max_len: u32) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor_ref(ctrl) {
            if buf.is_null() {
                return te.text_length().min(max_len as usize) as u32;
            }
            return te.copy_text(unsafe { core::slice::from_raw_parts_mut(buf, max_len as usize) }) as u32;
        }
    }
    0
}

/// Bytes of the whole text.
#[no_mangle]
pub extern "C" fn anyui_texteditor_get_length(id: ControlId) -> u32 {
    let editor = state().controls.iter().find(|c| c.id() == id).and_then(as_text_editor_ref);
    editor.map_or(0, |te| te.text_length() as u32)
}

/// Copies one line, counted from 0. Returns its whole length, u32::MAX if there
/// is no such line.
#[no_mangle]
pub extern "C" fn anyui_texteditor_get_line(id: ControlId, row: u32, buf: *mut u8, max_len: u32) -> u32 {
    let editor = state().controls.iter().find(|c| c.id() == id).and_then(as_text_editor_ref);
    let Some(line) = editor.and_then(|te| te.line(row as usize)) else { return u32::MAX };
    if !buf.is_null() {
        let count = line.len().min(max_len as usize);
        unsafe { core::ptr::copy_nonoverlapping(line.as_ptr(), buf, count) };
    }
    line.len() as u32
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_set_syntax(id: ControlId, data: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            if !data.is_null() && len > 0 {
                let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
                te.set_syntax(slice);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_set_cursor(id: ControlId, row: u32, col: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.set_cursor(row as usize, col as usize);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_get_cursor(id: ControlId, out_row: *mut u32, out_col: *mut u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor_ref(ctrl) {
            let (r, c) = te.cursor();
            if !out_row.is_null() {
                unsafe {
                    *out_row = r as u32;
                }
            }
            if !out_col.is_null() {
                unsafe {
                    *out_col = c as u32;
                }
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_set_line_height(id: ControlId, height: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            let h = height.max(12);
            if te.line_height != h {
                te.line_height = h;
                te.base.mark_dirty();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_set_tab_width(id: ControlId, width: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.tab_width = width.max(1);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_set_show_line_numbers(id: ControlId, show: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            let new_val = show != 0;
            if te.show_line_numbers != new_val {
                te.show_line_numbers = new_val;
                te.update_gutter_width();
                te.base.mark_dirty();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_set_font(id: ControlId, font_id: u32, font_size: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            let fid = font_id as u16;
            let fsz = font_size as u16;
            if te.font_id != fid || te.font_size != fsz {
                te.font_id = fid;
                te.font_size = fsz;
                let (cw, _) = crate::draw::measure_text_ex(b"M", te.font_id, te.font_size);
                te.char_width = if cw > 0 { cw } else { 8 };
                te.base.mark_dirty();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_insert_text(id: ControlId, data: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            if !data.is_null() && len > 0 {
                let slice = unsafe { core::slice::from_raw_parts(data, len as usize) };
                te.push_undo();
                te.insert_text_at_cursor(slice);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_texteditor_get_line_count(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor_ref(ctrl) {
            return te.line_count() as u32;
        }
    }
    0
}

/// Copy selected text to system clipboard. Returns 1 if text was copied, 0 if no selection.
#[no_mangle]
pub extern "C" fn anyui_texteditor_copy(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor_ref(ctrl) {
            return te.copy() as u32;
        }
    }
    0
}

/// Cut selected text to system clipboard. Returns 1 if text was cut, 0 if no selection.
#[no_mangle]
pub extern "C" fn anyui_texteditor_cut(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            return te.cut() as u32;
        }
    }
    0
}

/// Paste from system clipboard at cursor position.
#[no_mangle]
pub extern "C" fn anyui_texteditor_paste(id: ControlId) -> u32 {
    if let Some(data) = compositor::clipboard_get() {
        let st = state();
        if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
            if let Some(te) = as_text_editor(ctrl) {
                te.paste(&data);
                return data.len() as u32;
            }
        }
    }
    0
}

/// Select all text in the editor.
#[no_mangle]
pub extern "C" fn anyui_texteditor_select_all(id: ControlId) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.select_all();
            te.base_mut().mark_dirty();
        }
    }
}

/// Highlight a line with a background color. Multiple calls add more highlights.
#[no_mangle]
pub extern "C" fn anyui_texteditor_highlight_line(id: ControlId, line: u32, color: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.highlight_line(line, color);
        }
    }
}

/// Replace the text colours of `gone` lines from `first` on. For each new line
/// `data` holds a count, then as many pairs of an end in bytes and a colour.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_line_colors(
    id: ControlId,
    first: u32,
    gone: u32,
    data: *const u32,
    len: u32,
) {
    let data = if data.is_null() || len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(data, len as usize) }
    };
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.set_line_colors(first as usize, gone as usize, data);
        }
    }
}

/// Tell what the names in the text stand for. For each line `data` holds a
/// count, then as many triples of start and end in bytes and the kind: 1 text,
/// 2 type, 3 function, 4 constant, 5 keyword, 6 comment.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_names(id: ControlId, data: *const u32, len: u32) {
    let data = if data.is_null() || len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(data, len as usize) } };
    if let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.set_names(data);
        }
    }
}

/// Set background, text, selection, current line and line numbers, five
/// colours. 0 uses the colour of the system.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_palette(id: ControlId, colors: *const u32) {
    if colors.is_null() {
        return;
    }
    let colors = unsafe { *(colors as *const [u32; 5]) };
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.set_palette(colors);
        }
    }
}

/// Remove all line highlights.
#[no_mangle]
pub extern "C" fn anyui_texteditor_clear_highlights(id: ControlId) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.clear_highlights();
        }
    }
}

/// Add a diagnostic underline/gutter marker. Coordinates are zero-based.
#[no_mangle]
pub extern "C" fn anyui_texteditor_add_diagnostic(
    id: ControlId,
    line: u32,
    column: u32,
    end_line: u32,
    end_column: u32,
    severity: u32,
) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.add_diagnostic(line, column, end_line, end_column, severity);
        }
    }
}

/// Remove all diagnostic underlines/gutter markers.
#[no_mangle]
pub extern "C" fn anyui_texteditor_clear_diagnostics(id: ControlId) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.clear_diagnostics();
        }
    }
}

/// Set read-only mode (1 = read-only, 0 = editable).
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_read_only(id: ControlId, read_only: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.read_only = read_only != 0;
        }
    }
}

/// Scroll to make a specific line visible (centered).
#[no_mangle]
pub extern "C" fn anyui_texteditor_ensure_line_visible(id: ControlId, line: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.ensure_line_visible(line);
        }
    }
}

/// Toggle folding for the block around the current cursor line.
#[no_mangle]
pub extern "C" fn anyui_texteditor_toggle_fold_at_cursor(id: ControlId) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.toggle_fold_at_cursor();
        }
    }
}

/// Shows marks such as breakpoints beside the line numbers. `marks` holds
/// `count` pairs of line and kind.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_marks(id: ControlId, marks: *const u32, count: u32) {
    let pairs = if marks.is_null() || count == 0 {
        Vec::new()
    } else {
        let list = unsafe { core::slice::from_raw_parts(marks, count as usize * 2) };
        list.chunks_exact(2).map(|m| (m[0], m[1])).collect()
    };
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.set_marks(pairs);
        }
    }
}

/// Line of the last click beside the line numbers, u32::MAX without one.
#[no_mangle]
pub extern "C" fn anyui_texteditor_take_clicked_mark(id: ControlId) -> u32 {
    let st = state();
    let editor = st.controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    editor.and_then(|te| te.take_clicked_mark()).unwrap_or(u32::MAX)
}

/// Keys that a text leaves to the application: `count` times code, sign and
/// modifiers. See `TextEditor::set_app_keys`.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_app_keys(id: ControlId, keys: *const [u32; 3], count: u32) {
    let list = if keys.is_null() || count == 0 {
        Vec::new()
    } else {
        unsafe { core::slice::from_raw_parts(keys, count as usize) }.to_vec()
    };
    if let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) {
        te.set_app_keys(list);
    }
}

/// Whether a click on a note calls the click handler.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_notes_clickable(id: ControlId, clickable: u32) {
    if let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) {
        te.set_notes_clickable(clickable != 0);
    }
}

/// Line of the last click on a note, u32::MAX without one.
#[no_mangle]
pub extern "C" fn anyui_texteditor_take_clicked_note(id: ControlId) -> u32 {
    let editor = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    editor.and_then(|te| te.take_clicked_note()).unwrap_or(u32::MAX)
}

/// While a list of suggestions is open, its navigation keys (up, down, enter,
/// tab and escape) only call the key callback.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_suggesting(id: ControlId, on: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            match on {
                2 | 3 => te.submits = on == 3,
                _ => te.suggesting = on != 0,
            }
        }
    }
}

/// Lower left corner of the caret within the control.
#[no_mangle]
pub extern "C" fn anyui_texteditor_get_caret_position(id: ControlId, out: *mut i32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor_ref(ctrl) {
            let (x, y) = te.caret_position();
            if !out.is_null() {
                unsafe {
                    *out = x;
                    *out.add(1) = y;
                }
            }
        }
    }
}

/// Row and column of the character under the pointer. Returns 0 beside text.
#[no_mangle]
pub extern "C" fn anyui_texteditor_get_hovered(id: ControlId, out: *mut u32) -> u32 {
    let st = state();
    let Some(ctrl) = st.controls.iter().find(|c| c.id() == id) else {
        return 0;
    };
    match as_text_editor_ref(ctrl).and_then(|te| te.hovered_position()) {
        Some((row, column)) if !out.is_null() => {
            unsafe {
                *out = row as u32;
                *out.add(1) = column as u32;
            }
            1
        }
        _ => 0,
    }
}

/// Replace a range as one undoable step. `range` holds the start row and
/// column followed by the end row and column, all zero-based.
#[no_mangle]
pub extern "C" fn anyui_texteditor_replace_range(
    id: ControlId,
    range: *const u32,
    data: *const u8,
    len: u32,
) {
    if range.is_null() || (data.is_null() && len > 0) {
        return;
    }
    let at = unsafe { core::slice::from_raw_parts(range, 4) };
    let text = if len == 0 {
        &[]
    } else {
        unsafe { core::slice::from_raw_parts(data, len as usize) }
    };
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(te) = as_text_editor(ctrl) {
            te.replace_range(
                (at[0] as usize, at[1] as usize),
                (at[2] as usize, at[3] as usize),
                text,
            );
        }
    }
}

/// Mark all matches of a text, or none if `len` is 0. Only the first line of
/// it counts. `flags`: 1 upper and lower case differ, 2 whole words only, 4 it
/// is a regular expression. Returns 0 if that is not valid.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_find(id: ControlId, data: *const u8, len: u32, flags: u32) -> u32 {
    if data.is_null() && len > 0 {
        return 0;
    }
    let text = if len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(data, len as usize) } };
    let editor = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    editor.is_none_or(|te| te.set_find(text, flags)) as u32
}

/// Select a match. `step`: 0 only tell the state, 1 the nearest from the
/// selection on, 2 the next one, 3 the previous one. `out` receives the number
/// of the selected match from 1 on, or 0, and how many there are.
#[no_mangle]
pub extern "C" fn anyui_texteditor_find(id: ControlId, step: u32, out: *mut u32) {
    use controls::text_find::Step;
    let step = match step {
        1 => Step::Here,
        2 => Step::Next,
        3 => Step::Previous,
        _ => Step::Stay,
    };
    if let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) {
        let (number, count) = te.find(step);
        if !out.is_null() {
            unsafe {
                *out = number as u32;
                *out.add(1) = count as u32;
            }
        }
    }
}

/// Replace the selected match and select the next one, or replace all matches
/// as one undoable step. Returns how many were replaced.
#[no_mangle]
pub extern "C" fn anyui_texteditor_replace_found(id: ControlId, data: *const u8, len: u32, all: u32) -> u32 {
    if data.is_null() && len > 0 {
        return 0;
    }
    let text = if len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(data, len as usize) } };
    let editor = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    editor.map_or(0, |te| te.replace_found(text, all != 0) as u32)
}

/// Change the selected lines: 0 moves them up, 1 down, 2 copies, 3 deletes
/// and 4 comments them out or in. Returns 1 if the text has changed.
#[no_mangle]
pub extern "C" fn anyui_texteditor_edit_lines(id: ControlId, command: u32) -> u32 {
    let editor = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    let command = controls::text_lines::LineCommand::from_number(command);
    editor.zip(command).is_some_and(|(te, command)| te.edit_lines(command)) as u32
}

/// Takes the last change of a text editor back, or makes it again with
/// `forward`. Returns 1 if the text is another one now.
#[no_mangle]
pub extern "C" fn anyui_texteditor_undo(id: ControlId, forward: u32) -> u32 {
    let editor = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    editor.is_some_and(|te| te.step(forward != 0)) as u32
}

/// Mark lines that differ from an older text: `count` pairs of line and kind,
/// in order. 1 is a new line, 2 a changed one, 3 a place above which lines are
/// gone.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_changes(id: ControlId, pairs: *const u32, count: u32) {
    let data = if pairs.is_null() || count == 0 { &[] } else { unsafe { core::slice::from_raw_parts(pairs, count as usize * 2) } };
    if let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) {
        te.set_changes(data.chunks_exact(2).map(|p| (p[0], p[1])).collect());
    }
}

/// Fold every block, or open all with `fold` 0.
#[no_mangle]
pub extern "C" fn anyui_texteditor_fold_all(id: ControlId, fold: u32) {
    if let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) {
        te.fold_all(fold != 0);
    }
}

/// The selection as rows and columns in bytes: start and end, both the caret if
/// nothing is selected. With `set` not 0 the four numbers become the selection,
/// and the caret stands at the end.
#[no_mangle]
pub extern "C" fn anyui_texteditor_selection(id: ControlId, range: *mut u32, set: u32) {
    if range.is_null() {
        return;
    }
    let range = unsafe { core::slice::from_raw_parts_mut(range, 4) };
    let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) else { return };
    if set == 0 {
        range.copy_from_slice(&te.selected_range());
    } else {
        let [a, b, c, d] = [0, 1, 2, 3].map(|i| range[i] as usize);
        te.select((a, b), (c, d));
    }
}

/// Set how a text editor behaves. Option 0 is the indentation: 0 as the text
/// does it, 1 with spaces, 2 with tabs. Option 1 shows spaces and tabs.
/// Option 2 continues long lines in the next row. Option 3 shows at the right
/// edge where marks are. With option 4 Ctrl and the wheel arrive at the window
/// as Ctrl and the keys + and -. With option 5 the first lines of the blocks
/// around the text stay at the top. Option 6 shows the caret in text that
/// cannot be changed.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_option(id: ControlId, option: u32, value: u32) {
    let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) else { return };
    match option {
        0 => te.indents_with_tabs = [None, Some(false), Some(true)].get(value as usize).copied().flatten(),
        1 => te.show_blanks = value != 0,
        // The text only moves when something changes.
        2 if te.wraps == (value != 0) => return,
        2 => {
            te.wraps = value != 0;
            te.ensure_line_visible(te.cursor_row as u32);
        }
        3 => te.overview = value != 0,
        4 => te.wheel_zooms = value != 0,
        5 => te.keeps_headings = value != 0,
        6 => te.reads_with_caret = value != 0,
        _ => return,
    }
    te.base.mark_dirty();
}

/// Add carets: 0 in the line above, 1 below, 2 at the next place with the
/// selected text, 3 at all of them. Returns how many carets there are.
#[no_mangle]
pub extern "C" fn anyui_texteditor_add_carets(id: ControlId, command: u32) -> u32 {
    let editor = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    let command = controls::text_carets::CaretCommand::from_number(command);
    editor.zip(command).map_or(0, |(te, command)| te.add_carets(command) as u32)
}

/// Take over the text of another view of the same document as one undoable
/// step. Caret and visible lines stay at their text. Returns 1 if it differed.
#[no_mangle]
pub extern "C" fn anyui_texteditor_follow_text(id: ControlId, data: *const u8, len: u32) -> u32 {
    if data.is_null() && len > 0 {
        return 0;
    }
    let text = if len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(data, len as usize) } };
    let editor = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    editor.is_some_and(|te| te.follow_text(text)) as u32
}

/// Show notes behind lines, each as "row text" on a line of its own. They
/// replace all earlier ones.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_notes(id: ControlId, data: *const u8, len: u32) {
    if data.is_null() && len > 0 {
        return;
    }
    let notes = if len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(data, len as usize) } };
    if let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) {
        te.set_notes(notes);
    }
}

/// Show small hints between the characters of lines, each as "row byte text" on
/// a line of its own. They replace all earlier ones and are no part of the text.
#[no_mangle]
pub extern "C" fn anyui_texteditor_set_hints(id: ControlId, data: *const u8, len: u32) {
    if data.is_null() && len > 0 {
        return;
    }
    let hints = if len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(data, len as usize) } };
    if let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) {
        te.set_hints(hints);
    }
}

/// Replace a range by a text with places to fill in, as one undoable step. Tab
/// leads from one place to the next. `range` as in replace_range. `stops` holds
/// for each place a count and as many pairs of start and end within the text.
#[no_mangle]
pub extern "C" fn anyui_texteditor_insert_with_stops(
    id: ControlId,
    range: *const u32,
    data: *const u8,
    len: u32,
    stops: *const u32,
    stops_len: u32,
) {
    if range.is_null() || (data.is_null() && len > 0) || (stops.is_null() && stops_len > 0) {
        return;
    }
    let at = unsafe { core::slice::from_raw_parts(range, 4) };
    let text = if len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(data, len as usize) } };
    let mut rest = if stops_len == 0 { &[] } else { unsafe { core::slice::from_raw_parts(stops, stops_len as usize) } };
    let mut groups = alloc::vec::Vec::new();
    while let Some((&count, tail)) = rest.split_first() {
        let (own, tail) = tail.split_at((count as usize).saturating_mul(2).min(tail.len()));
        groups.push(own.chunks_exact(2).map(|r| (r[0] as usize, r[1] as usize)).collect());
        rest = tail;
    }
    if let Some(te) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor) {
        te.insert_with_stops((at[0] as usize, at[1] as usize), (at[2] as usize, at[3] as usize), text, groups);
    }
}

/// Go to the next place of a text from insert_with_stops, as Tab does. Returns 0
/// if there is none.
#[no_mangle]
pub extern "C" fn anyui_texteditor_next_stop(id: ControlId) -> u32 {
    let editor = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    editor.is_some_and(|te| te.step_stop(false)) as u32
}

/// Copy the selected text into `buf`. Returns its whole length.
#[no_mangle]
pub extern "C" fn anyui_texteditor_get_selected_text(id: ControlId, buf: *mut u8, max_len: u32) -> u32 {
    let editor = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_text_editor);
    let Some(text) = editor.and_then(|te| te.extract_selected_text()) else { return 0 };
    if !buf.is_null() {
        let len = text.len().min(max_len as usize);
        unsafe { core::ptr::copy_nonoverlapping(text.as_ptr(), buf, len) };
    }
    text.len() as u32
}
