//! A script can set a single-line selection before its native editor gains
//! focus. Keep the request on the element until the editor is ready.
use super::*;

const START: &str = "__inputSelectionStart";
const END: &str = "__inputSelectionEnd";

fn request(field: &JsValue, start: usize, end: usize) {
    field.set_hidden_property(START.into(), JsValue::Number(start as f64));
    field.set_hidden_property(END.into(), JsValue::Number(end as f64));
}

pub(super) fn changed_value(field: &JsValue, text: &str) {
    request(field, text.len(), text.len());
}

// JS counts UTF-16 code units. The editor only accepts UTF-8 boundaries.
// A position inside a surrogate pair rounds down to the scalar's start.
fn byte_index(text: &str, mut units: u32) -> usize {
    for (offset, ch) in text.char_indices() {
        let width = ch.len_utf16() as u32;
        if units < width {
            return offset;
        }
        units -= width;
    }
    text.len()
}

pub(super) fn set_range(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let id = this_node_id(vm);
    if !read_tag_name(vm, id).eq_ignore_ascii_case("input") {
        return JsValue::Undefined;
    }
    if let JsValue::String(kind) = crate::js::live_attribute(vm, id, "type") {
        if !["", "text", "search", "url", "tel", "password"]
            .iter()
            .any(|k| kind.eq_ignore_ascii_case(k))
        {
            return JsValue::Undefined;
        }
    }
    let text = reflected_get(vm, "value".into()).to_js_string();
    let index = |i| {
        let n = args.get(i).map_or(0.0, JsValue::to_number);
        byte_index(&text, n as i64 as u32)
    };
    let end = index(1);
    let start = index(0).min(end);
    if matches!(args.get(2), Some(JsValue::String(s)) if s.as_str() == "backward") {
        request(&vm.current_this, end, start);
    } else {
        request(&vm.current_this, start, end);
    }
    JsValue::Undefined
}

impl crate::js::JsRuntime {
    pub(crate) fn take_input_selection(&self, node: usize) -> Option<(u32, u32)> {
        let field = self.element_wrappers.get(&(node as i64))?;
        let JsValue::Number(start) = field.get_property(START) else {
            return None;
        };
        let JsValue::Number(end) = field.get_property(END) else {
            return None;
        };
        field.delete_property(START);
        field.delete_property(END);
        Some((start as u32, end as u32))
    }
}
