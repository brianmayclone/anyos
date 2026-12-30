//! Natural sizes and contents of form controls. Everything else about them,
//! from borders to minimum heights, is the ordinary box model.

use super::rare::set_rare;
use super::{ascii_lower_str, font_size_px, is_bold, is_italic, measure_text, parse_attr_int};
use super::{textarea_should_use_single_line_search, FormFieldKind, LayoutBox};
use crate::dom::{Dom, NodeId, Tag};
use crate::style::{AppearanceVal, ComputedStyle};
use alloc::string::String;

/// Room for the arrow of a drop-down list and the inset of its text.
const SELECT_EXTRA: i32 = 24;
const SCROLLBAR: i32 = 15;

/// The kind of control an element shows instead of its children.
pub(crate) fn kind(dom: &Dom, node_id: NodeId) -> Option<FormFieldKind> {
    use FormFieldKind::*;
    Some(match dom.tag(node_id)? {
        Tag::Select => Select,
        Tag::Progress => Progress,
        Tag::Meter => Meter,
        Tag::Textarea if textarea_should_use_single_line_search(dom, node_id) => TextInput,
        Tag::Textarea => Textarea,
        Tag::Input => {
            let mut buf = [0u8; 16];
            match ascii_lower_str(dom.attr(node_id, "type").unwrap_or("text"), &mut buf) {
                "hidden" => Hidden,
                "checkbox" => Checkbox,
                "radio" => Radio,
                "submit" | "image" => Submit,
                "button" => ButtonEl,
                "reset" => Reset,
                "password" => Password,
                "range" => Range,
                "number" => Number,
                "color" => Color,
                "file" => File,
                "date" => Date,
                "time" => Time,
                "datetime-local" => DatetimeLocal,
                "month" => Month,
                "week" => Week,
                _ => TextInput,
            }
        }
        _ => return None,
    })
}

fn label(dom: &Dom, node_id: NodeId, kind: FormFieldKind) -> &str {
    match kind {
        FormFieldKind::Submit => dom.attr(node_id, "value").or(dom.attr(node_id, "alt")).unwrap_or("Submit"),
        FormFieldKind::Reset => dom.attr(node_id, "value").unwrap_or("Reset"),
        _ => dom.attr(node_id, "value").unwrap_or(""),
    }
}

/// A file field shows a button and the name of its file beside it.
pub(crate) const FILE_BUTTON: &str = "Choose File";
pub(crate) const NO_FILE: &str = "No file chosen";
/// Left and right of the text in the button, and after the button.
pub(crate) const FILE_BUTTON_PADDING: i32 = 8;
pub(crate) const FILE_GAP: i32 = 6;

fn number(dom: &Dom, node_id: NodeId, name: &str) -> Option<i32> {
    dom.attr(node_id, name).and_then(parse_attr_int).filter(|&n| n > 0)
}

/// Rows of a list box; a drop-down list has none.
fn list_rows(dom: &Dom, node_id: NodeId) -> i32 {
    let rows = number(dom, node_id, "size")
        .unwrap_or(if dom.attr(node_id, "multiple").is_some() { 4 } else { 1 });
    if rows > 1 { rows } else { 0 }
}

/// Width of the content box when nothing else decides it.
pub(super) fn content_width(dom: &Dom, style: &ComputedStyle, node_id: NodeId) -> Option<i32> {
    use FormFieldKind::*;
    let kind = kind(dom, node_id)?;
    let size = font_size_px(style);
    let italic = is_italic(style);
    let font = style.font_family.as_ref()
        .and_then(|family| crate::lookup_web_font_variant(family, style.font_cut(), italic))
        .unwrap_or(0);
    let measure = |text: &str| measure_text(text, style.font_size, font, is_bold(style), italic).0;
    // Widths in characters refer to the digit zero.
    let chars = |count: i32| (count as i64 * measure("0000000000") as i64 / 10) as i32;
    Some(match kind {
        Hidden => 0,
        Checkbox | Radio => 13,
        Submit | ButtonEl | Reset => measure(label(dom, node_id, kind)),
        // Stays as it is when a file is chosen. A long name is cut off.
        File => measure(FILE_BUTTON) + 2 * FILE_BUTTON_PADDING + FILE_GAP + measure(NO_FILE) * 3 / 2,
        Range => 129,
        Color => 44,
        Progress => size * 10,
        Meter => size * 5,
        Date | Month | Week => chars(12) + 20,
        Time => chars(8) + 20,
        DatetimeLocal => chars(20) + 20,
        TextInput | Password | Number if dom.tag(node_id) == Some(Tag::Input) =>
            // One character may be the widest of the font.
            chars(number(dom, node_id, "size").unwrap_or(20)) + size * 2,
        TextInput | Password | Number | Textarea =>
            chars(number(dom, node_id, "cols").unwrap_or(20)) + SCROLLBAR,
        Select => {
            let mut widest = 0;
            each_option(dom, node_id, &mut |_, text, option| {
                // Group labels only show up in the opened list.
                if option.is_some() {
                    widest = widest.max(measure(text));
                }
            });
            let extra = if style.appearance == AppearanceVal::None { 0 } else { SELECT_EXTRA };
            widest + extra
        }
    })
}

/// Height of the content box when nothing else decides it.
pub(super) fn content_height(dom: &Dom, style: &ComputedStyle, node_id: NodeId, kind: FormFieldKind) -> i32 {
    use FormFieldKind::*;
    let size = font_size_px(style);
    // An editor never clips its own line.
    let line = style.line_height.max(size * 6 / 5);
    match kind {
        Hidden => 0,
        Checkbox | Radio => 13,
        Range => 16,
        Color => 23,
        Progress | Meter => size,
        Submit | ButtonEl | Reset => style.line_height.max(0),
        File => line + 6,
        Textarea => line * number(dom, node_id, "rows").unwrap_or(2),
        Select => line * list_rows(dom, node_id).max(1),
        _ => line,
    }
}

/// Calls `f` with the value, the label and the element of every option.
/// Group labels come as options without an element.
fn each_option(dom: &Dom, select: NodeId, f: &mut dyn FnMut(&str, &str, Option<NodeId>)) {
    for &child in &dom.get(select).children {
        match dom.tag(child) {
            Some(Tag::Option) => option(dom, child, "", f),
            Some(Tag::Optgroup) => {
                let mut text = String::from("\u{2500} ");
                text.push_str(dom.attr(child, "label").unwrap_or(""));
                f("__optgroup__", &text, None);
                for &inner in &dom.get(child).children {
                    if dom.tag(inner) == Some(Tag::Option) {
                        option(dom, inner, "  ", f);
                    }
                }
            }
            _ => {}
        }
    }
}

fn option(dom: &Dom, node_id: NodeId, indent: &str, f: &mut dyn FnMut(&str, &str, Option<NodeId>)) {
    let text = dom.text_content(node_id);
    let text = text.trim();
    let mut shown = String::from(indent);
    shown.push_str(dom.attr(node_id, "label").filter(|label| !label.is_empty()).unwrap_or(text));
    f(dom.attr(node_id, "value").unwrap_or(text), &shown, Some(node_id));
}

/// Position between two attributes in thousandths; "X" is the far end.
fn progress(dom: &Dom, node_id: NodeId, middle: bool) -> String {
    let read = |name: &str| dom.attr(node_id, name).and_then(|text| text.trim().parse::<f32>().ok());
    let progress = dom.tag(node_id) == Some(Tag::Progress);
    let min = if progress { 0.0 } else { read("min").unwrap_or(0.0) };
    let max = read("max").unwrap_or(if middle { 100.0 } else { 1.0 });
    let value = read("value").unwrap_or(if middle { (min + max) / 2.0 } else { 0.0 });
    let part = if max > min { ((value - min) / (max - min)).clamp(0.0, 1.0) } else { 0.0 };
    let part = (part * 1000.0) as i32;
    if part >= 1000 {
        return String::from("X");
    }
    [part / 100, part / 10 % 10, part % 10].iter().map(|&digit| (b'0' + digit as u8) as char).collect()
}

/// Copies what the control shows and accepts from its element.
pub(super) fn describe(dom: &Dom, node_id: NodeId, kind: FormFieldKind, bx: &mut LayoutBox) {
    use FormFieldKind::*;
    let text = |name: &str| dom.attr(node_id, name).map(String::from);
    let has = |name: &str| dom.attr(node_id, name).is_some();
    let length = |name: &str| dom.attr(node_id, name).and_then(|n| n.trim().parse::<i32>().ok()).unwrap_or(-1);
    bx.form_field = Some(kind);
    set_rare!(bx, form, disabled, has("disabled"));
    set_rare!(bx, form, readonly, has("readonly"));
    set_rare!(bx, form, required, has("required"));
    set_rare!(bx, form, value, text("value"));
    match kind {
        Checkbox | Radio => bx.form.checked = has("checked"),
        Submit | ButtonEl | Reset => bx.text = Some(String::from(label(dom, node_id, kind))),
        Range => bx.form.value = Some(progress(dom, node_id, true)),
        Progress | Meter => bx.form.value = Some(progress(dom, node_id, false)),
        Select => describe_select(dom, node_id, bx),
        Hidden | Color | File => {}
        _ => {
            bx.form.placeholder = match kind {
                Date => Some(String::from("yyyy-mm-dd")),
                Time => Some(String::from("hh:mm")),
                DatetimeLocal => Some(String::from("yyyy-mm-ddThh:mm")),
                Month => Some(String::from("yyyy-mm")),
                Week => Some(String::from("yyyy-Www")),
                _ => text("placeholder"),
            };
            set_rare!(bx, form, min, text("min"));
            set_rare!(bx, form, max, text("max"));
            set_rare!(bx, form, step, text("step"));
            set_rare!(bx, form, pattern, text("pattern"));
            set_rare!(bx, form, maxlength, length("maxlength"));
            set_rare!(bx, form, minlength, length("minlength"));
            if dom.tag(node_id) == Some(Tag::Textarea) {
                bx.form.value = bx.form.value.take().or_else(|| {
                    let content = dom.text_content(node_id);
                    let content = content.trim();
                    (!content.is_empty()).then(|| String::from(content))
                });
            } else {
                set_rare!(bx, form, datalist, super::inline::collect_datalist_suggestions(dom, node_id));
            }
        }
    }
}

fn describe_select(dom: &Dom, node_id: NodeId, bx: &mut LayoutBox) {
    let (mut labels, mut values) = (String::new(), String::new());
    let cleared = dom.attr(node_id, crate::dom::SELECT_EMPTY).is_some();
    let (mut index, mut enabled, mut selected) = (0, None, None);
    let mut shown = String::from("\u{a0}");
    each_option(dom, node_id, &mut |value, text, element| {
        if index > 0 {
            labels.push('|');
            values.push('|');
        }
        labels.push_str(text);
        values.push_str(value);
        if let Some(id) = element {
            let choose = selected.is_none() && dom.attr(id, "selected").is_some();
            let first = !cleared && enabled.is_none() && dom.attr(id, "disabled").is_none()
                && !dom.get(id).parent.is_some_and(|p| p != node_id && dom.attr(p, "disabled").is_some());
            if choose {
                selected = Some(index);
            }
            if first {
                enabled = Some(index);
            }
            if choose || first && selected.is_none() {
                shown = String::from(text.trim());
            }
        }
        index += 1;
    });
    bx.text = Some(shown);
    set_rare!(bx, form, options, Some(labels));
    set_rare!(bx, form, option_values, Some(values));
    set_rare!(bx, form, multiple, dom.attr(node_id, "multiple").is_some());
    set_rare!(bx, form, size, list_rows(dom, node_id) as u32);
    // Only a drop-down list always has a chosen entry.
    let default = if cleared || bx.form.multiple || bx.form.size > 1 { None } else { enabled.or(Some(0)) };
    set_rare!(bx, form, selected_index, selected.or(default).unwrap_or(-1));
}
