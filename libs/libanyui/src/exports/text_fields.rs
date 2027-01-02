//! Text fields, text areas, fields with suggestions and combo boxes.

use alloc::boxed::Box;

use crate::{control, controls};
use crate::control::{Control, ControlId, ControlKind};
use crate::state::state;

/// Helper to downcast a control to TextField.
fn as_textfield(ctrl: &mut Box<dyn Control>) -> Option<&mut controls::textfield::TextField> {
    control::cast_mut(ctrl, ControlKind::TextField)
}

fn as_textarea(ctrl: &mut Box<dyn Control>) -> Option<&mut controls::textarea::TextArea> {
    control::cast_mut(ctrl, ControlKind::TextArea)
}

fn as_autocomplete_textfield(
    ctrl: &mut Box<dyn Control>,
) -> Option<&mut controls::autocomplete_textfield::AutoCompleteTextField> {
    control::cast_mut(ctrl, ControlKind::AutoCompleteTextField)
}

fn as_combobox(ctrl: &mut Box<dyn Control>) -> Option<&mut controls::combobox::ComboBox> {
    control::cast_mut(ctrl, ControlKind::ComboBox)
}

#[no_mangle]
pub extern "C" fn anyui_textfield_set_prefix(id: ControlId, icon_code: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            let new_val = if icon_code == 0 {
                None
            } else {
                Some(icon_code)
            };
            if tf.prefix_icon != new_val {
                tf.prefix_icon = new_val;
                tf.text_base.base.mark_dirty();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textfield_set_postfix(id: ControlId, icon_code: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            let new_val = if icon_code == 0 {
                None
            } else {
                Some(icon_code)
            };
            if tf.postfix_icon != new_val {
                tf.postfix_icon = new_val;
                tf.text_base.base.mark_dirty();
            }
        }
    }
}

/// Complete an edit after the application has already dispatched the key.
#[no_mangle]
pub extern "C" fn anyui_textfield_insert_char(id: ControlId, code: u32) -> u32 {
    let Some(ch) = char::from_u32(code) else { return 0 };
    let st = state();
    if st.focused != Some(id) || !st.windows.iter().any(|&window| {
        !crate::modal::blocks(&st.modal_stack, st.owners_only, window)
            && crate::event_loop::accepts_input(&st.controls, window, id)
    }) {
        return 0;
    }
    let Some(field) = st.controls.iter_mut().find(|c| c.id() == id).and_then(as_textfield) else {
        return 0;
    };
    if !field.insert_char(ch) {
        return 0;
    }
    field.text_base.base.mark_dirty();
    1
}

#[no_mangle]
pub extern "C" fn anyui_textfield_set_capture_tab(id: ControlId, enabled: u32) -> u32 {
    let Some(control) = state().controls.iter_mut().find(|c| c.id() == id) else { return 0 };
    if let Some(field) = control::cast_mut::<controls::date_time_picker::DateTimePicker>(control, ControlKind::DateTimePicker) {
        field.capture_tab = enabled != 0;
        return 1;
    }
    let Some(field) = as_textfield(control) else { return 0 };
    field.capture_tab = enabled != 0;
    1
}

#[no_mangle]
pub extern "C" fn anyui_textfield_set_password(id: ControlId, enabled: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            let new_val = enabled != 0;
            if tf.password_mode != new_val {
                tf.password_mode = new_val;
                tf.text_base.base.mark_dirty();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textfield_set_placeholder(id: ControlId, text: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        let (placeholder, base) = if let Some(tf) = as_textfield(ctrl) {
            (&mut tf.placeholder, &mut tf.text_base.base)
        } else if let Some(sf) = control::cast_mut::<controls::searchfield::SearchField>(
            ctrl,
            ControlKind::SearchField,
        ) {
            (&mut sf.placeholder, &mut sf.text_base.base)
        } else if let Some(ac) = control::cast_mut::<controls::autocomplete_textfield::AutoCompleteTextField>(
            ctrl,
            ControlKind::AutoCompleteTextField,
        ) {
            (&mut ac.placeholder, &mut ac.text_base.base)
        } else {
            return;
        };
        let new_text = if !text.is_null() && len > 0 {
            unsafe { core::slice::from_raw_parts(text, len as usize) }
        } else {
            &[]
        };
        if placeholder.as_slice() != new_text {
            placeholder.clear();
            placeholder.extend_from_slice(new_text);
            base.mark_dirty();
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textfield_select_all(id: ControlId) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            tf.select_all();
        }
    }
}

/// Progress of a task behind the text of a field, 0 to 1000. It only moves
/// forward and fades out at 1000. Larger values let it fade out where it is.
/// Without `glide` it takes its new state at once, for another task.
#[no_mangle]
pub extern "C" fn anyui_textfield_set_progress(id: ControlId, value: u32, glide: u32) {
    if let Some(field) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_textfield) {
        let value = (value <= controls::field_progress::FULL).then_some(value);
        if field.progress.set(value, glide != 0) {
            field.text_base.base.mark_dirty();
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textfield_set_read_only(id: ControlId, read_only: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            let new_val = read_only != 0;
            if tf.read_only != new_val {
                tf.read_only = new_val;
                tf.text_base.base.mark_dirty();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textfield_set_cursor(id: ControlId, pos: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            tf.set_cursor_pos(pos as usize);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textfield_get_cursor(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            return tf.cursor_pos() as u32;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_textfield_set_selection(id: ControlId, start: u32, end: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            tf.set_selection(start as usize, end as usize);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textfield_get_selection(
    id: ControlId,
    out_start: *mut u32,
    out_end: *mut u32,
) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            let (start, end) = tf.selection();
            if !out_start.is_null() {
                unsafe { *out_start = start as u32 };
            }
            if !out_end.is_null() {
                unsafe { *out_end = end as u32 };
            }
            return 1;
        }
    }
    0
}

/// Enable visual wrapping while preserving Enter-to-submit and byte offsets.
#[no_mangle]
pub extern "C" fn anyui_textfield_wrap_lines(id: ControlId, limit:u32) -> u32 {
    if let Some(tf)=state().controls.iter_mut().find(|c|c.id()==id).and_then(as_textfield){
        tf.wrap_lines=limit.clamp(1,32);
        tf.text_base.base.mark_dirty();
        return tf.lines().0.len().min(tf.wrap_lines as usize) as u32;
    }
    1
}

/// Set the maximum text length for a TextField (0 = unlimited).
#[no_mangle]
pub extern "C" fn anyui_textfield_set_max_length(id: ControlId, max_len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(tf) = as_textfield(ctrl) {
            tf.max_length = max_len as usize;
        }
    }
}

/// Set the maximum text length for a TextArea (0 = unlimited).
#[no_mangle]
pub extern "C" fn anyui_textarea_set_max_length(id: ControlId, max_len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(ta) = as_textarea(ctrl) {
            ta.max_length = max_len as usize;
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textarea_keep_selection(id: ControlId, keep: u32) {
    if let Some(ctrl) = state().controls.iter_mut().find(|c| c.id() == id) {
        if let Some(area) = as_textarea(ctrl) {
            area.keeps_selection = keep != 0;
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textarea_set_read_only(id: ControlId, read_only: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(ta) = as_textarea(ctrl) {
            let new_val = read_only != 0;
            if ta.read_only != new_val {
                ta.read_only = new_val;
                ta.text_base.base.mark_dirty();
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textarea_select_all(id: ControlId) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(ta) = as_textarea(ctrl) {
            ta.select_all();
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textarea_set_cursor(id: ControlId, pos: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(ta) = as_textarea(ctrl) {
            ta.set_cursor_pos(pos as usize);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textarea_get_cursor(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(ta) = as_textarea(ctrl) {
            return ta.cursor_pos() as u32;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_textarea_set_selection(id: ControlId, start: u32, end: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(ta) = as_textarea(ctrl) {
            ta.set_selection(start as usize, end as usize);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_textarea_get_selection(
    id: ControlId,
    out_start: *mut u32,
    out_end: *mut u32,
) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(ta) = as_textarea(ctrl) {
            let (start, end) = ta.selection();
            if !out_start.is_null() {
                unsafe { *out_start = start as u32 };
            }
            if !out_end.is_null() {
                unsafe { *out_end = end as u32 };
            }
            return 1;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_autocomplete_set_suggestions(id: ControlId, text: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(actf) = as_autocomplete_textfield(ctrl) {
            let new_text = if !text.is_null() && len > 0 {
                unsafe { core::slice::from_raw_parts(text, len as usize) }
            } else {
                &[]
            };
            actf.suggestions.clear();
            actf.suggestions.extend_from_slice(new_text);
            actf.text_base.base.mark_dirty();
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_combobox_set_items(id: ControlId, text: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cb) = as_combobox(ctrl) {
            let data = if !text.is_null() && len > 0 {
                unsafe { core::slice::from_raw_parts(text, len as usize) }
            } else {
                &[]
            };
            cb.set_items(data);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_combobox_set_placeholder(id: ControlId, text: *const u8, len: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cb) = as_combobox(ctrl) {
            let data = if !text.is_null() && len > 0 {
                unsafe { core::slice::from_raw_parts(text, len as usize) }
            } else {
                &[]
            };
            cb.set_placeholder(data);
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_combobox_set_editable(id: ControlId, editable: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cb) = as_combobox(ctrl) {
            cb.set_editable(editable != 0);
        }
    }
}

/// Let the dialog handle Enter and Escape on a closed, noneditable list.
#[no_mangle]
pub extern "C" fn anyui_combobox_set_pass_enter(id: ControlId, enabled: u32) -> u32 {
    let Some(cb) = state().controls.iter_mut().find(|c| c.id() == id).and_then(as_combobox) else {
        return 0;
    };
    cb.pass_enter = enabled != 0;
    1
}

#[no_mangle]
pub extern "C" fn anyui_combobox_get_editable(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cb) = as_combobox(ctrl) {
            return cb.editable as u32;
        }
    }
    0
}

#[no_mangle]
pub extern "C" fn anyui_combobox_set_selected_index(id: ControlId, index: u32) {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cb) = as_combobox(ctrl) {
            if index == u32::MAX {
                cb.base_mut().state = u32::MAX;
                cb.set_text(&[]);
                cb.base_mut().mark_dirty();
            } else {
                cb.apply_selected_index(index as usize);
            }
        }
    }
}

#[no_mangle]
pub extern "C" fn anyui_combobox_get_selected_index(id: ControlId) -> u32 {
    let st = state();
    if let Some(ctrl) = st.controls.iter_mut().find(|c| c.id() == id) {
        if let Some(cb) = as_combobox(ctrl) {
            return cb.base().state;
        }
    }
    u32::MAX
}
