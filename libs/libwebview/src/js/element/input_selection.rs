//! A script can set a single-line selection before its native editor gains
//! focus. Keep the request on the element until the editor is ready.
use super::*;

const START: &str = "__inputSelectionStart";
const END: &str = "__inputSelectionEnd";

const PENDING: &str = "__inputSelectionPending";

fn request(field: &JsValue, start: usize, end: usize) {
    field.set_hidden_property(PENDING.into(), JsValue::Bool(true));
    remember(field, start, end);
}

fn remember(field: &JsValue, start: usize, end: usize) {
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

fn supported(vm: &mut Vm) -> bool {
    let id = this_node_id(vm);
    if !read_tag_name(vm, id).eq_ignore_ascii_case("input") {
        return false;
    }
    if let JsValue::String(kind) = crate::js::live_attribute(vm, id, "type") {
        if !["", "text", "search", "url", "tel", "password"]
            .iter()
            .any(|k| kind.eq_ignore_ascii_case(k))
        {
            return false;
        }
    }
    true
}

pub(super) fn install(obj: &mut JsObject) {
    obj.set(
        "setSelectionRange".into(),
        native_fn("setSelectionRange", set_range),
    );
    obj.properties.insert(
        "selectionStart".into(),
        Property::accessor(
            Some(native_fn("get selectionStart", |vm, _| endpoint(vm, false))),
            Some(native_fn("set selectionStart", |vm, args| {
                set_endpoint(vm, args, false)
            })),
        ),
    );
    obj.properties.insert(
        "selectionEnd".into(),
        Property::accessor(
            Some(native_fn("get selectionEnd", |vm, _| endpoint(vm, true))),
            Some(native_fn("set selectionEnd", |vm, args| {
                set_endpoint(vm, args, true)
            })),
        ),
    );
}

fn bounds(field: &JsValue) -> (usize, usize) {
    let a = field.get_property(START).to_number() as usize;
    let b = field.get_property(END).to_number() as usize;
    (a.min(b), a.max(b))
}

fn endpoint(vm: &mut Vm, end: bool) -> JsValue {
    if !supported(vm) {
        return JsValue::Null;
    }
    let text = reflected_get(vm, "value".into()).to_js_string();
    let (a, b) = bounds(&vm.current_this);
    let prefix = text.get(..if end { b } else { a }).unwrap_or(&text);
    JsValue::Number(prefix.encode_utf16().count() as f64)
}

fn set_endpoint(vm: &mut Vm, args: &[JsValue], end: bool) -> JsValue {
    if supported(vm) {
        let text = reflected_get(vm, "value".into()).to_js_string();
        let pos = byte_index(
            &text,
            args.first().map_or(0.0, JsValue::to_number) as i64 as u32,
        );
        let (a, b) = bounds(&vm.current_this);
        if end {
            request(&vm.current_this, a.min(pos), pos);
        } else {
            request(&vm.current_this, pos, b.max(pos));
        }
    }
    JsValue::Undefined
}

fn set_range(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !supported(vm) {
        return JsValue::Undefined;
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
    pub(crate) fn reset_input_selection(&self, node: usize) {
        if let Some(field) = self.element_wrappers.get(&(node as i64)) {
            for key in [START, END, PENDING] {
                field.delete_property(key);
            }
        }
    }

    pub(crate) fn record_input_selection(&self, node: usize, start: u32, end: u32) {
        if let Some(field) = self.element_wrappers.get(&(node as i64)) {
            if field.get_property(PENDING).is_undefined() {
                remember(field, start as usize, end as usize);
            }
        }
    }

    pub(crate) fn take_input_selection(&self, node: usize) -> Option<(u32, u32)> {
        let field = self.element_wrappers.get(&(node as i64))?;
        if field.get_property(PENDING).is_undefined() {
            return None;
        }
        let JsValue::Number(start) = field.get_property(START) else {
            return None;
        };
        let JsValue::Number(end) = field.get_property(END) else {
            return None;
        };
        field.delete_property(PENDING);
        Some((start as u32, end as u32))
    }
}
