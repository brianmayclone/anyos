//! The type of a control and the groups of radio buttons (HTML, 4.10.5).
use super::*;

const INPUT_KINDS: [&str; 22] = ["button", "checkbox", "color", "date", "datetime-local", "email", "file", "hidden",
    "image", "month", "number", "password", "radio", "range", "reset", "search", "submit", "tel", "text", "time",
    "url", "week"];

/// What `type` answers for the current element, if it is a control with a
/// fixed set of types. Unknown types of an input count as text.
pub(super) fn control_kind(vm: &mut Vm) -> Option<JsValue> {
    let id = this_node_id(vm);
    let tag = read_tag_name(vm, id).to_ascii_lowercase();
    let kind = match tag.as_str() {
        "input" => match super::super::live_attribute(vm, id, "type") {
            JsValue::String(given) => {
                let given = given.to_ascii_lowercase();
                INPUT_KINDS.iter().find(|kind| **kind == given).copied().unwrap_or("text")
            }
            _ => "text",
        },
        "select" => {
            let multiple = matches!(super::super::live_attribute(vm, id, "multiple"), JsValue::String(_));
            if multiple { "select-multiple" } else { "select-one" }
        }
        "textarea" => "textarea",
        _ => return None,
    };
    Some(JsValue::String(kind.into()))
}

/// The current element is about to be checked. If it is a radio button, the
/// others of its name in the same form are not any more.
pub(super) fn release_group(vm: &mut Vm) {
    let this = vm.current_this.clone();
    let radio = |vm: &mut Vm, node: &JsValue| {
        let id = extract_node_id_pub(node);
        let kind = super::super::live_attribute(vm, id, "type");
        matches!(kind, JsValue::String(kind) if kind.eq_ignore_ascii_case("radio"))
    };
    let name = |vm: &mut Vm, node: &JsValue| match super::super::live_attribute(vm, extract_node_id_pub(node), "name") {
        JsValue::String(name) if !name.is_empty() => Some(name),
        _ => None,
    };
    if !radio(vm, &this) {
        return;
    }
    let Some(group) = name(vm, &this) else { return };
    let form = vm.get_property_invoking_getter(&this, "form");
    let root = if form.is_object() {
        form.clone()
    } else {
        let find = vm.get_property_with_proto(&this, "getRootNode");
        vm.call_value(&find, &[], this.clone())
    };
    let query = vm.get_property_with_proto(&root, "querySelectorAll");
    let JsValue::Array(found) = vm.call_value(&query, &[js("input[type=radio i]")], root) else { return };
    let found = found.borrow().to_dense_vec();
    for other in found {
        if other.strict_eq(&this) || name(vm, &other).as_ref() != Some(&group)
            || !vm.get_property_invoking_getter(&other, "form").strict_eq(&form)
        {
            continue;
        }
        let previous = core::mem::replace(&mut vm.current_this, other);
        el_remove_attribute(vm, &[js("checked")]);
        vm.current_this = previous;
    }
}

fn js(text: &str) -> JsValue {
    JsValue::String(text.into())
}
