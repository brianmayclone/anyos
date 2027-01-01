//! Properties of elements that stand for an attribute or for the text of the
//! element, and the event handler properties.

use super::*;

pub fn install_reflected_accessors_value(value: &JsValue, names: &[&str]) {
    if let JsValue::Object(obj) = value {
        install_reflected_accessors(&mut obj.borrow_mut(), names);
    }
}

pub(super) fn install_reflected_accessors(obj: &mut JsObject, names: &[&str]) {
    for name in names {
        obj.properties.insert(
            String::from(*name),
            Property::accessor(
                Some(accessor_fn(name, false, el_reflected_property_get)),
                Some(accessor_fn(name, true, el_reflected_property_set)),
            ),
        );
    }
}

pub(in crate::js) fn reflected_storage_name(name: &str) -> String {
    let mut stored = String::from("__dom_prop_");
    stored.push_str(name);
    stored
}

pub(super) fn reflected_attribute_name(name: &str) -> &str {
    match name {
        "className" => "class",
        "httpEquiv" => "http-equiv",
        "srcSet" => "srcset",
        "fetchPriority" => "fetchpriority",
        _ => name,
    }
}

pub(super) fn el_reflected_property_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    reflected_get(vm, vm.current_property_name.clone().into())
}

pub(super) fn reflected_get(vm: &mut Vm, name: String) -> JsValue {
    if name == "placeholder" {
        return match crate::js::live_attribute(vm, this_node_id(vm), "placeholder") {
            JsValue::String(text) => JsValue::String(text),
            _ => JsValue::String(String::new().into()),
        };
    }
    if name == "dir" {
        // Reflect the enumerated attribute, not the inherited CSS direction.
        let raw = el_get_attribute(vm, &[JsValue::String(name.into())]);
        if let JsValue::String(value) = raw {
            let lower = value.to_ascii_lowercase();
            if matches!(lower.as_str(), "ltr" | "rtl" | "auto") {
                return JsValue::String(lower.into());
            }
        }
        return JsValue::String(String::new().into());
    }
    if name == "disabled" && read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("style") {
        return super::super::document::stylesheets::style_disabled(vm, None);
    }
    if matches!(name.as_str(), "loop" | "checked" | "disabled") {
        return el_has_attribute(vm, &[JsValue::String(name.into())]);
    }
    if name == "async" {
        if vm.current_this.get_property("__forceAsync").to_boolean() {
            return JsValue::Bool(true);
        }
        return el_has_attribute(vm, &[JsValue::String(name.into())]);
    }
    if name == "noModule" {
        return el_has_attribute(vm, &[JsValue::String("nomodule".into())]);
    }
    if name == "innerText" && vm.current_this.get_property("nodeType").to_number() == 1.0 {
        let text = match inner_text::rendered(vm) {
            Some(text) => text,
            None => live_descendant_text(vm, &vm.current_this.clone()),
        };
        return JsValue::String(text.into());
    }
    let is_script_text = name == "text" && read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("script");
    if is_script_text
        || name == "textContent" && matches!(vm.current_this.get_property("nodeType").to_number() as i32, 1 | 11)
    {
        return JsValue::String(live_descendant_text(vm, &vm.current_this.clone()).into());
    }
    if name == "innerHTML" || name == "outerHTML" {
        if let Some(html) = markup::live_html(vm, name == "outerHTML") {
            return JsValue::String(html.into());
        }
        // The committed document is current, unlike a value assigned earlier.
        let id = this_node_id(vm);
        let settled = get_bridge(vm).is_some_and(|b| b.mutations.is_empty() && b.resolve_node_id(id).is_some());
        if settled && !read_tag_name(vm, id).eq_ignore_ascii_case("template") {
            return JsValue::String(if name == "innerHTML" {
                read_inner_html(vm, id)
            } else {
                crate::js::read_outer_html(vm, id)
            }.into());
        }
    }
    let stored = if matches!(name.as_str(), "data" | "nodeValue" | "innerText")
        && matches!(vm.current_this.get_property("nodeType").to_number() as i32, 3 | 8)
    {
        vm.current_this.get_property("__dom_prop_textContent")
    } else {
        vm.current_this.get_property(&reflected_storage_name(&name))
    };
    if name == "src" {
        // URL attributes preserve the literal spelling for getAttribute,
        // while the IDL property resolves against the document.
        let raw = if stored.is_undefined() {
            crate::js::live_attribute(vm, this_node_id(vm), "src")
        } else {
            stored
        };
        return match raw {
            JsValue::String(value) => JsValue::String(crate::js::window::reflect_url(vm, &value).into()),
            _ => JsValue::String(String::new().into()),
        };
    }
    if name == "href" {
        let id = this_node_id(vm);
        let raw = if stored.is_undefined() { crate::js::live_attribute(vm, id, "href") } else { stored };
        return match raw {
            JsValue::Undefined | JsValue::Null => JsValue::String(String::new().into()),
            value => JsValue::String(crate::js::window::reflect_url(vm, &value.to_js_string()).into()),
        };
    }
    if !stored.is_undefined() {
        return stored;
    }

    match name.as_str() {
        "textContent" | "innerText" | "nodeValue" | "data" | "text" => {
            JsValue::String(read_text_content(vm, this_node_id(vm)).into())
        }
        // The raw value of a text area starts as its text (HTML 4.10.11).
        "value" if crate::js::read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("textarea") => {
            match crate::js::live_attribute(vm, this_node_id(vm), "value") {
                JsValue::String(typed) => JsValue::String(typed),
                _ => JsValue::String(live_descendant_text(vm, &vm.current_this.clone()).into()),
            }
        }
        "type" if crate::js::read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("button") => {
            let kind = match crate::js::live_attribute(vm, this_node_id(vm), "type") {
                JsValue::String(kind) => kind.to_ascii_lowercase(),
                _ => String::new(),
            };
            JsValue::String(if matches!(kind.as_str(), "button" | "reset") { kind } else { "submit".into() }.into())
        }
        // Mode "default/on" (HTML 4.10.5.4).
        "value" if choice::control_kind(vm).is_some_and(|kind| matches!(kind.to_js_string().as_str(), "checkbox" | "radio")) => {
            match crate::js::live_attribute(vm, this_node_id(vm), "value") {
                JsValue::String(value) => JsValue::String(value),
                _ => JsValue::String("on".into()),
            }
        }
        "type" if choice::control_kind(vm).is_some() => choice::control_kind(vm).unwrap_or(JsValue::Undefined),
        "innerHTML" => JsValue::String(read_inner_html(vm, this_node_id(vm)).into()),
        "outerHTML" => JsValue::String(crate::js::read_outer_html(vm, this_node_id(vm)).into()),
        "contentWindow" => vm.get_global("window"),
        "contentDocument" => vm.get_global("document"),
        _ => match crate::js::live_attribute(vm, this_node_id(vm), reflected_attribute_name(&name)) {
            JsValue::String(s) => JsValue::String(s),
            _ => JsValue::String(String::new().into()),
        },
    }
}

pub(super) fn el_reflected_property_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    reflected_set(vm, args, vm.current_property_name.clone().into())
}

/// What `getAttribute("value")` answers once an input has a value of its own
/// (its "dirty value"). The attribute in the tree then holds the shown text.
pub(in crate::js) const DEFAULT_VALUE: &str = "__defaultValue";

/// Separate the value of an input from its attribute. `default` is the
/// attribute as it was.
pub(in crate::js) fn detach_value(control: &JsValue, default: JsValue) {
    if control.get_property(DEFAULT_VALUE).is_undefined() {
        control.set_hidden_property(DEFAULT_VALUE.into(), default);
    }
}

/// Inputs whose value is not just another name for the attribute.
pub(super) fn has_own_value(vm: &mut Vm, id: i64) -> bool {
    if !read_tag_name(vm, id).eq_ignore_ascii_case("input") {
        return false;
    }
    !matches!(crate::js::live_attribute(vm, id, "type"), JsValue::String(kind)
        if ["hidden", "submit", "image", "reset", "button", "checkbox", "radio"].iter().any(|k| kind.eq_ignore_ascii_case(k)))
}

/// Properties whose only state is the content attribute.
pub(super) fn is_attribute_only(name: &str) -> bool {
    matches!(name, "id" | "dir" | "placeholder" | "src" | "srcdoc" | "href" | "name" | "type"
        | "alt" | "target" | "rel" | "title" | "lang" | "content" | "httpEquiv" | "download")
}

pub(in crate::js) fn reflected_set(vm: &mut Vm, args: &[JsValue], mut name: String) -> JsValue {
    if name == "text" && read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("script") {
        name = "textContent".into();
    }
    let mut value = args.first().cloned().unwrap_or(JsValue::Undefined);
    if matches!(value, JsValue::Object(_) | JsValue::Array(_) | JsValue::Function(_))
        && !matches!(name.as_str(), "noModule" | "async" | "loop" | "checked" | "disabled" | "contentWindow" | "contentDocument")
    {
        let Some(text) = vm.string_of(&value) else { return JsValue::Undefined };
        value = JsValue::String(text.into());
    }
    if name == "disabled" && read_tag_name(vm, this_node_id(vm)).eq_ignore_ascii_case("style") {
        super::super::document::stylesheets::style_disabled(vm, Some(value.to_boolean()));
        return JsValue::Undefined;
    }
    if matches!(name.as_str(), "noModule" | "async" | "loop" | "checked" | "disabled") {
        if name == "async" {
            vm.current_this.delete_property("__forceAsync");
        }
        let attr = JsValue::String(name.to_ascii_lowercase().into());
        return if value.to_boolean() {
            if name == "checked" {
                choice::release_group(vm);
            }
            el_set_attribute(vm, &[attr, JsValue::String(String::new().into())])
        } else {
            el_remove_attribute(vm, &[attr])
        };
    }
    if name == "className" {
        return el_set_attribute(vm, &[JsValue::String("class".into()), value]);
    }
    if is_attribute_only(&name) {
        let attribute = JsValue::String(reflected_attribute_name(&name).into());
        return el_set_attribute(vm, &[attribute, value]);
    }
    if matches!(name.as_str(), "data" | "nodeValue" | "textContent" | "innerText")
        && matches!(vm.current_this.get_property("nodeType").to_number() as i32, 3 | 8)
    {
        // CharacterData has one backing string, including before insertion.
        let text = match value {
            JsValue::Null | JsValue::Undefined if name != "data" => String::new(),
            _ => value.to_js_string(),
        };
        let node_id = this_node_id(vm);
        crate::js::mutation_observer::text(vm, node_id);
        vm.current_this.set_property("length".into(), JsValue::Number(text.encode_utf16().count() as f64));
        vm.current_this.set_hidden_property("__dom_prop_textContent".into(), JsValue::String(text.clone().into()));
        if let Some(bridge) = get_bridge(vm) {
            bridge.mutations.push(DomMutation::SetTextContent { node_id, text });
        }
        return JsValue::Undefined;
    }
    if matches!(name.as_str(), "textContent" | "innerText")
        && matches!(vm.current_this.get_property("nodeType").to_number() as i32, 1 | 11)
    {
        // Use the very same Text wrapper for immediate script access and for
        // commit. A string-only mutation would create an unrelated DOM node.
        let parent = vm.current_this.clone();
        let text = match value {
            JsValue::Null | JsValue::Undefined => String::new(),
            _ => value.to_js_string(),
        };
        let mut children = Vec::new();
        if name == "innerText" {
            children = inner_text::nodes(vm, &text);
        } else if !text.is_empty() {
            children.push(crate::js::document::doc_create_text_node(vm, &[JsValue::String(text.into())]));
        }
        if parent.get_property("__nodeId").is_undefined() {
            js_replace_children(vm, &parent, &children);
            return JsValue::Undefined;
        }
        return el_replace_children(vm, &children);
    }
    let nid = this_node_id(vm);
    if name == "value" {
        vm.current_this.delete_property("\0userEdited");
    }
    if name == "value" && has_own_value(vm, nid) {
        let default = crate::js::live_attribute(vm, nid, "value");
        let text = value.to_js_string();
        if reflected_get(vm, "value".into()).to_js_string() != text {
            input_selection::changed_value(&vm.current_this, &text);
        }
        detach_value(&vm.current_this, default);
    }
    vm.current_this
        .set_hidden_property(reflected_storage_name(&name), value.clone());

    if name == "text" {
        prepare_filled_script(vm, &vm.current_this.clone());
    }
    if name == "innerHTML" {
        let tag = read_tag_name(vm, nid);
        if tag.eq_ignore_ascii_case("template") {
            let fragment = components::parse_template(vm, &value.to_js_string());
            fragment.set_hidden_property(components::INERT.into(), JsValue::Bool(true));
            mark_template_scripts(vm, &fragment);
            vm.current_this.set_property("content".into(), fragment);
            return JsValue::Undefined;
        }
        // Document queries and child collections must see the replacement
        // during this JS turn. Commit the same nodes that those queries return.
        if matches!(tag.as_str(), "SCRIPT" | "STYLE") {
            // Their markup is plain text, the same as `textContent`.
            vm.current_this.delete_property(&reflected_storage_name(&name));
            return reflected_set(vm, &[JsValue::String(value.to_js_string().into())], "textContent".into());
        }
        if matches!(tag.as_str(), "TITLE" | "TEXTAREA") {
            // Only character references count. Pages decode them this way.
            vm.current_this.delete_property(&reflected_storage_name(&name));
            let text = crate::html::decode_text(&value.to_js_string());
            return reflected_set(vm, &[JsValue::String(text.into())], "textContent".into());
        }
        let context = crate::dom::Tag::from_str(&tag.to_ascii_lowercase());
        let nodes = components::parse_nodes(vm, &value.to_js_string(), context);
        return el_replace_children(vm, &nodes);
    }
    if name == "outerHTML" {
        // The parsed nodes take the place of the element right away.
        let parent = live_parent(vm, &vm.current_this.clone());
        let context = crate::dom::Tag::from_str(&read_tag_name(vm, extract_node_id(&parent)).to_ascii_lowercase());
        let fragment = components::parse_within(vm, &value.to_js_string(), context);
        return insert_siblings(vm, &[fragment], false, true);
    }
    if let Some(bridge) = get_bridge(vm) {
        match name.as_str() {
            "textContent" | "innerText" | "nodeValue" | "data" | "text" => {
                bridge.mutations.push(DomMutation::SetTextContent {
                    node_id: nid,
                    text: value.to_js_string(),
                });
            }
            "innerHTML" => {
                bridge.mutations.push(DomMutation::SetInnerHTML {
                    node_id: nid,
                    html: value.to_js_string(),
                });
            }
            "contentWindow" | "contentDocument" => {}
            _ => {
                let attribute = reflected_attribute_name(&name);
                let old = crate::js::live_attribute(vm, nid, attribute);
                crate::js::mutation_observer::attribute(vm, &vm.current_this.clone(), attribute, &old);
                if let Some(bridge) = get_bridge(vm) {
                    queue_attribute(bridge, nid, attribute.into(), value.to_js_string());
                }
            }
        }
    }
    JsValue::Undefined
}

pub fn install_event_handler_accessors_value(value: &JsValue) {
    if let JsValue::Object(obj) = value {
        install_event_handler_accessors(&mut obj.borrow_mut());
    }
}

pub(super) fn install_event_handler_accessors(obj: &mut JsObject) {
    for name in crate::js::handlers::GLOBAL.iter().chain(crate::js::handlers::NODES) {
        obj.properties.insert(
            String::from(*name),
            Property::accessor(
                Some(accessor_fn(name, false, el_event_handler_get)),
                Some(accessor_fn(name, true, el_event_handler_set)),
            ),
        );
    }
}

pub(super) fn event_handler_storage_name(name: &str) -> String {
    let mut stored = String::from("__event_handler_");
    stored.push_str(name);
    stored
}

pub(super) fn el_event_handler_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let value = vm
        .current_this
        .get_property(&event_handler_storage_name(&name));
    if value.is_undefined() {
        let element = vm.current_this.clone();
        crate::js::handler_attributes::compiled(vm, &element, &name)
    } else {
        value
    }
}

pub(super) fn el_event_handler_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = vm.current_property_name.clone();
    let callback = args.first().cloned().unwrap_or(JsValue::Null);
    vm.current_this
        .set_hidden_property(event_handler_storage_name(&name), callback.clone());

    let node_id=if vm.current_this.get_property("nodeType").to_number()==9.0 {0}
        else {crate::js::event_listener_node_key(this_node_id(vm))};
    let event=String::from(name.strip_prefix("on").unwrap_or(&name));
    if let Some(bridge)=get_bridge(vm) {
        let old: Vec<_> = bridge.listeners_of(node_id)
            .filter(|l| l.inline && l.event == event)
            .map(|l| l.registration).collect();
        for registration in old {
            bridge.remove_listener(registration);
        }
        if matches!(callback, JsValue::Function(_) | JsValue::Object(_)) {
            bridge.event_listeners.push(crate::js::EventListener {
                node_id, event, callback, inline: true, capture: false,
                once: false, registration: crate::js::next_registration(),
            });
        }
    }
    JsValue::Undefined
}
