//! Attributes of elements (DOM §4.9): reading, writing and the map `attributes`.

use super::*;

// Keep qualified names in the DOM so SVG serialization sees xlink:href.
// Namespace methods match by URI and local name, including pending writes.
pub(super) fn attr_namespace(vm: &mut Vm, args: &[JsValue]) -> String {
    match args.first() {
        None | Some(JsValue::Null | JsValue::Undefined) => String::new(),
        Some(_) => arg_string(vm, args, 0),
    }
}

pub(super) fn lookup_attribute_ns(vm: &mut Vm, ns: &str, local: &str) -> Option<(String, String)> {
    let node = this_node_id(vm);
    let attrs = node_attributes(vm, node);
    attrs.into_iter().find(|(name, _)| {
        let (prefix, suffix) = name.split_once(':').unwrap_or(("", name));
        if local != suffix {
            return false;
        }
        let key = alloc::format!("\0attr-ns:{}", name);
        if let JsValue::String(uri) = vm.current_this.get_property(&key) {
            return ns == uri;
        }
        match prefix {
            "xlink" => ns == "http://www.w3.org/1999/xlink",
            "xml" => ns == "http://www.w3.org/XML/1998/namespace",
            "xmlns" => ns == "http://www.w3.org/2000/xmlns/",
            "" if name == "xmlns" => ns == "http://www.w3.org/2000/xmlns/",
            "" => ns.is_empty(),
            _ => false,
        }
    })
}

pub(super) fn el_get_attribute_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let namespace = attr_namespace(vm, args);
    let argument = arg_string(vm, args, 1);
    lookup_attribute_ns(vm, &namespace, &argument)
        .map_or(JsValue::Null, |(_, value)| JsValue::String(value.into()))
}

pub(super) fn el_has_attribute_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(!el_get_attribute_ns(vm, args).is_null())
}

pub(super) fn el_remove_attribute_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let namespace = attr_namespace(vm, args);
    let argument = arg_string(vm, args, 1);
    if let Some((name, _)) = lookup_attribute_ns(vm, &namespace, &argument) {
        vm.current_this.set_hidden_property(alloc::format!("\0attr-ns:{}", name), JsValue::Undefined);
        el_remove_attribute(vm, &[JsValue::String(name.into())]);
    }
    JsValue::Undefined
}

pub(super) fn el_set_attribute_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let ns = attr_namespace(vm, args);
    let name = arg_string(vm, args, 1);
    let value = arg_string(vm, args, 2);
    if !ns.is_empty() {
        let local = name.rsplit(':').next().unwrap_or(&name);
        if let Some((old, _)) = lookup_attribute_ns(vm, &ns, local) {
            if old != name {
                el_remove_attribute(vm, &[JsValue::String(old.into())]);
            }
        }
    }
    vm.current_this.set_hidden_property(alloc::format!("\0attr-ns:{}", name), JsValue::String(ns.into()));
    el_set_attribute(vm, &[JsValue::String(name.into()), JsValue::String(value.into())])
}

pub(in crate::js) fn hidden_get(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    match el_get_attribute(vm, &[JsValue::String("hidden".into())]) {
        JsValue::Null => JsValue::Bool(false),
        JsValue::String(s) if s.eq_ignore_ascii_case("until-found") =>
            JsValue::String("until-found".into()),
        _ => JsValue::Bool(true),
    }
}

pub(in crate::js) fn hidden_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = JsValue::String("hidden".into());
    let Some(value) = args.first().filter(|v| v.to_boolean()) else {
        return el_remove_attribute(vm, &[name]);
    };
    let attr = if matches!(value, JsValue::String(s) if s.eq_ignore_ascii_case("until-found")) {
        "until-found"
    } else {
        ""
    };
    el_set_attribute(vm, &[name, JsValue::String(attr.into())])
}

/// Elements of HTML know their attributes in lower case (DOM, 4.9). Others,
/// such as those of SVG, keep names like `viewBox`.
pub(super) fn attribute_name(vm: &Vm, mut name: String) -> String {
    if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
        let html = match vm.current_this.get_property("namespaceURI") {
            JsValue::String(space) => space.as_str() == "http://www.w3.org/1999/xhtml",
            _ => true,
        };
        if html {
            name.make_ascii_lowercase();
        }
    }
    name
}

pub(in crate::js) fn el_get_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let name = arg_string(vm, args, 0);
    let name = attribute_name(vm, name);
    if name.eq_ignore_ascii_case("dir") {
        let pending = vm.current_this.get_property("__dirAttribute");
        if !pending.is_undefined() {
            return pending;
        }
        return crate::js::live_attribute(vm, nid, "dir");
    }
    if name.eq_ignore_ascii_case("hidden") {
        let pending = vm.current_this.get_property("__hiddenAttribute");
        if !pending.is_undefined() { return pending; }
        return crate::js::live_attribute(vm, nid, "hidden");
    }
    if name.eq_ignore_ascii_case("id") {
        let pending = vm.current_this.get_property("__idAttribute");
        if !pending.is_undefined() { return pending; }
    }
    if name.eq_ignore_ascii_case("class") {
        let pending = vm.current_this.get_property("__classAttribute");
        if !pending.is_undefined() {return pending;}
    }
    if name.eq_ignore_ascii_case("nomodule") {
        let pending = vm.current_this.get_property("__noModuleAttribute");
        if !pending.is_undefined() { return pending; }
        return crate::js::live_attribute(vm, nid, "nomodule");
    }
    if name.eq_ignore_ascii_case("value") {
        let default = vm.current_this.get_property(DEFAULT_VALUE);
        if !default.is_undefined() { return default; }
    }
    crate::js::live_attribute(vm, nid, &name)
}

// Keep the same DOMTokenList object when script writes className or class.
// Both must reflect the change synchronously, before the next DOM commit.
pub(in crate::js) fn cache_class(element: &JsValue, value: &JsValue) {
    let class = if value.is_null() { JsValue::String(String::new().into()) } else { value.clone() };
    element.set_hidden_property("__classAttribute".into(), value.clone());
    element.set_hidden_property(reflected_storage_name("className"), class.clone());
    element.get_property(CLASS_LIST).set_property("__value".into(), class);
}

// Keep id, getAttribute and hasAttribute coherent between layout commits.
// The IDL getter returns the empty string for a missing ID, the content
// attribute itself must still be absent.
pub(super) fn cache_id(element: &JsValue, value: JsValue) {
    let id = if value.is_null() { JsValue::String(String::new().into()) } else { value.clone() };
    element.set_hidden_property("__idAttribute".into(), value);
    element.set_hidden_property(reflected_storage_name("id"), id);
}

// Keep the virtual selector tree in sync for both reflected properties and
// setAttribute before the UI thread receives the mutation batch.
pub(in crate::js) fn queue_attribute(bridge: &mut crate::js::DomBridge, nid: i64, name: String, value: String) {
    if let Some(node) = bridge.get_virtual_mut(nid) {
        if let Some(attr) = node.attrs.iter_mut().find(|(k, _)| k == &name) {
            attr.1 = value.clone();
        } else {
            node.attrs.push((name.clone(), value.clone()));
        }
    }
    bridge.mutations.push(DomMutation::SetAttribute { node_id: nid, name, value });
}

pub(in crate::js) fn el_set_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let mut name = arg_string(vm, args, 0);
    if vm.pending_exception.is_some() || crate::js::names::refused(vm, &name, crate::js::names::attribute(&name)) {
        return JsValue::Undefined;
    }
    name = attribute_name(vm, name);
    let old = crate::js::live_attribute(vm,nid,&name);
    let value = arg_string(vm, args, 1);
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    if name.eq_ignore_ascii_case("value") {
        let default = vm.current_this.get_property(DEFAULT_VALUE);
        if !default.is_undefined() {
            // The input keeps the text that was entered or assigned.
            let text = JsValue::String(value.into());
            crate::js::mutation_observer::attribute(vm, &vm.current_this.clone(), "value", &default);
            vm.current_this.set_hidden_property(DEFAULT_VALUE.into(), text.clone());
            refresh_attribute_map(vm, &vm.current_this.clone());
            components::attribute_changed(vm, &name, default, text);
            return JsValue::Undefined;
        }
    }
    crate::js::mutation_observer::attribute(vm, &vm.current_this.clone(), if name == "className" { "class" } else { &name }, &old);
    if name.eq_ignore_ascii_case("src") {
        crate::js::media::source::attach(vm, &value);
    }
    update_dataset(&vm.current_this, &name, Some(&value));
    if name == "className" {
        name = String::from("class");
    }
    #[cfg(feature = "host")]
    if libjs::debug_flag!("SURF_DEBUG_CLASS_MUTATIONS")
        && name.eq_ignore_ascii_case("class")
    {
        eprintln!(
            "[js-dom-debug] setAttribute class nid={} value={}",
            nid, value
        );
    }

    if name.eq_ignore_ascii_case("id") {
        name.make_ascii_lowercase();
        cache_id(&vm.current_this, JsValue::String(value.clone().into()));
    }
    if name.eq_ignore_ascii_case("dir") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__dirAttribute".into(), JsValue::String(value.clone().into()));
    }
    if name.eq_ignore_ascii_case("hidden") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__hiddenAttribute".into(), JsValue::String(value.clone().into()));
    }
    if name.eq_ignore_ascii_case("nomodule") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__noModuleAttribute".into(), JsValue::String(value.clone().into()));
    }

    if name.eq_ignore_ascii_case("async") {
        name.make_ascii_lowercase();
        // Adding the attribute clears force-async. Removing an absent
        // attribute alone must not change a new script's default.
        vm.current_this.delete_property("__forceAsync");
    }
    // Update virtual node if applicable.
    if let Some(bridge) = get_bridge(vm) {
        queue_attribute(bridge, nid, name.clone(), value.clone());
    }

    // Update cached properties on `this`.
    if name.eq_ignore_ascii_case("style") {
        inline_style::refresh(&vm.current_this, &value);
    }
    if name.eq_ignore_ascii_case("class") {
        cache_class(&vm.current_this, &JsValue::String(value.clone().into()));
    }
    if name.eq_ignore_ascii_case("value") {
        // Never an own property: it would hide what a user or an embedding
        // page enters later.
        let stored = reflected_storage_name("value");
        if !vm.current_this.get_property(&stored).is_undefined() {
            vm.current_this.set_hidden_property(stored, JsValue::String(value.clone().into()));
        }
    }
    if (name.eq_ignore_ascii_case("src") || name.eq_ignore_ascii_case("srcdoc"))
        && read_tag_name(vm, nid).eq_ignore_ascii_case("iframe")
    {
        let frame = vm.current_this.clone();
        if name.eq_ignore_ascii_case("src") {
            frame.set_hidden_property(String::from("_src"), JsValue::String(value.clone().into()));
        } else {
            frame.set_hidden_property(String::from("_srcdoc"), JsValue::String(value.clone().into()));
        }
        ensure_iframe_browsing_context(vm, &frame);
        iframe_queue_load_event(vm, frame);
    }
    if name.eq_ignore_ascii_case("src") {
        prepare_connected_script(vm);
    }
    refresh_attribute_map(vm, &vm.current_this.clone());
    components::attribute_changed(vm,&name,old,JsValue::String(value.into()));
    JsValue::Undefined
}

pub(super) fn el_set_attribute_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let attr = args.first().cloned().unwrap_or(JsValue::Undefined);
    let mut name = attr.get_property("name").to_js_string();
    if name.is_empty() {
        name = attr.get_property("nodeName").to_js_string();
    }
    if name.is_empty() {
        return JsValue::Null;
    }
    let value = attr.get_property("value").to_js_string();
    let old = el_attribute_node(vm, &[JsValue::String(name.clone().into())]);
    el_set_attribute(vm, &[JsValue::String(name.into()), JsValue::String(value.into())]);
    old
}

/// toggleAttribute preserves the value when force matches current presence.
pub(super) fn el_toggle_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let name = attribute_name(vm, name);
    if name.is_empty() || name.bytes().any(|b| b.is_ascii_whitespace() || matches!(b, b'/' | b'>' | 0)) {
        vm.throw_native(vm.make_error("InvalidCharacterError"));
        return JsValue::Undefined;
    }
    let key = JsValue::String(name.into());
    let exists = !el_get_attribute(vm, core::slice::from_ref(&key)).is_null();
    let enable = args.get(1).map_or(!exists, JsValue::to_boolean);
    if enable && !exists {
        el_set_attribute(vm, &[key, JsValue::String(String::new().into())]);
    } else if !enable && exists {
        el_remove_attribute(vm, &[key]);
    }
    JsValue::Bool(enable)
}

pub(in crate::js) fn el_remove_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let mut name = arg_string(vm, args, 0);
    name = attribute_name(vm, name);
    if name == "className" {
        name = String::from("class");
    }

    if name.eq_ignore_ascii_case("value") {
        let default = vm.current_this.get_property(DEFAULT_VALUE);
        if !default.is_undefined() {
            if !default.is_null() {
                crate::js::mutation_observer::attribute(vm, &vm.current_this.clone(), "value", &default);
            }
            vm.current_this.set_hidden_property(DEFAULT_VALUE.into(), JsValue::Null);
            refresh_attribute_map(vm, &vm.current_this.clone());
            components::attribute_changed(vm, &name, default, JsValue::Null);
            return JsValue::Undefined;
        }
    }

    let old = crate::js::live_attribute(vm, nid, &name);
    if !old.is_null() {
        crate::js::mutation_observer::attribute(vm, &vm.current_this.clone(), &name, &old);
    }
    update_dataset(&vm.current_this, &name, None);
    if name.eq_ignore_ascii_case("style") {
        inline_style::refresh(&vm.current_this, "");
    } else if name.eq_ignore_ascii_case("class") {
        cache_class(&vm.current_this, &JsValue::Null);
    } else if name.eq_ignore_ascii_case("id") {
        name.make_ascii_lowercase();
        cache_id(&vm.current_this, JsValue::Null);
    } else if name.eq_ignore_ascii_case("dir") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__dirAttribute".into(), JsValue::Null);
    } else if name.eq_ignore_ascii_case("hidden") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__hiddenAttribute".into(), JsValue::Null);
    } else if name.eq_ignore_ascii_case("async") {
        name.make_ascii_lowercase();
    } else if name.eq_ignore_ascii_case("nomodule") {
        name.make_ascii_lowercase();
        vm.current_this.set_hidden_property("__noModuleAttribute".into(), JsValue::Null);
    }
    if let Some(bridge) = get_bridge(vm) {
        if nid < 0 {
            if let Some(vn) = bridge.get_virtual_mut(nid) {
                vn.attrs.retain(|(k, _)| k != &name);
            }
        }
        bridge
            .mutations
            .push(DomMutation::RemoveAttribute { node_id: nid, name: name.clone() });
    }
    refresh_attribute_map(vm, &vm.current_this.clone());
    if !old.is_null() {
        components::attribute_changed(vm, &name, old, JsValue::Null);
    }
    JsValue::Undefined
}

pub(super) fn node_attributes(vm: &mut Vm, id: i64) -> Vec<(String, String)> {
    let Some(bridge) = get_bridge(vm) else { return Vec::new() };
    let Some(real) = bridge.resolve_node_id(id) else {
        return bridge.get_virtual(id).map(|node| node.attrs.iter()
            .filter(|(name, _)| !name.starts_with('\0')).cloned().collect()).unwrap_or_default();
    };
    // With what scripts changed before the next commit.
    let query = crate::js::selector::Query::live(bridge, 0);
    let mut list: Vec<(String, String)> = query.pending.attributes(bridge.dom(), real).iter().filter(|a| !a.name.starts_with('\0'))
        .map(|a| (a.name.clone(), a.value.clone())).collect();
    let known = list.iter().position(|(name, _)| name == "style");
    if let Some(css) = inline_style::with_writes(bridge, real, known.map_or("", |at| &list[at].1)) {
        match known {
            Some(at) => list[at].1 = css,
            None => list.push(("style".into(), css)),
        }
    }
    list
}

pub(super) fn attribute_node(owner: &JsValue, name: String, value: String) -> JsValue {
    let attr = JsValue::new_object();
    attr.set_property("nodeType".into(), JsValue::Number(2.));
    attr.set_property("nodeName".into(), JsValue::String(name.clone().into()));
    attr.set_property("name".into(), JsValue::String(name.into()));
    attr.set_property("nodeValue".into(), JsValue::String(value.clone().into()));
    attr.set_property("value".into(), JsValue::String(value.into()));
    attr.set_property("ownerElement".into(), owner.clone());
    // Always true. Old versions of jQuery ignore attributes without it.
    attr.set_hidden_property("specified".into(), JsValue::Bool(true));
    attr
}

pub(super) fn el_attribute_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let JsValue::Array(map) = el_attributes(vm, &[]) else { return JsValue::Null };
    let map = map.borrow();
    let found = map.elements.values()
        .find(|attr| attr.get_property("name").to_js_string().eq_ignore_ascii_case(&name));
    found.cloned().unwrap_or(JsValue::Null)
}

pub(super) const ATTRIBUTE_MAP: &str = "\0attributes";

/// The element's NamedNodeMap: one live object, whose Attr nodes stay the
/// same while their attribute exists.
pub(super) fn el_attributes(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let owner = vm.current_this.clone();
    let known = owner.get_property(ATTRIBUTE_MAP);
    if matches!(known, JsValue::Array(_)) {
        refresh_attribute_map(vm, &owner);
        return known;
    }
    let map = crate::js::lists::make(vm, crate::js::lists::List::Attributes, Vec::new());
    map.set_hidden_property("__attributeOwner".into(), owner.clone());
    owner.set_hidden_property(ATTRIBUTE_MAP.into(), map.clone());
    refresh_attribute_map(vm, &owner);
    map
}

/// NamedNodeMap.prototype (DOM, 4.9.1).
pub(in crate::js) fn attribute_map_prototype(vm: &Vm) -> JsObject {
    let mut proto = JsObject::new();
    proto.prototype = Some(vm.object_proto.clone());
    proto.internal_tag = Some(libjs::vm::NAMED_TAG.into());
    proto.set("item".into(), native_fn("item", |vm, args| {
        let n = args.first().map_or(0., JsValue::to_number);
        if n < 0. {
            return JsValue::Null;
        }
        lookup_attribute(vm, |idx, _| idx == n as usize)
    }));
    proto.set("getNamedItem".into(), native_fn("getNamedItem", |vm, args| {
        let name = arg_string(vm, args, 0);
        lookup_attribute(vm, |_, key| key.eq_ignore_ascii_case(&name))
    }));
    proto.set("setNamedItem".into(), native_fn("setNamedItem", |vm, args| {
        on_attribute_owner(vm, args, el_set_attribute_node)
    }));
    proto.set("removeNamedItem".into(), native_fn("removeNamedItem", |vm, args| {
        let name = arg_string(vm, args, 0);
        let attr = lookup_attribute(vm, |_, key| key.eq_ignore_ascii_case(&name));
        on_attribute_owner(vm, &[attr], el_remove_attribute_node)
    }));
    proto
}

pub(super) fn on_attribute_owner(vm: &mut Vm, args: &[JsValue], run: fn(&mut Vm, &[JsValue]) -> JsValue) -> JsValue {
    let owner = vm.current_this.get_property("__attributeOwner");
    let map = core::mem::replace(&mut vm.current_this, owner);
    let result = run(vm, args);
    vm.current_this = map;
    result
}

/// Bring a map that a script holds up to date after an attribute changed.
pub(super) fn refresh_attribute_map(vm: &mut Vm, owner: &JsValue) {
    let JsValue::Array(map) = owner.get_property(ATTRIBUTE_MAP) else { return };
    let mut known: Vec<JsValue> = map.borrow().elements.values().cloned().collect();
    let current = node_attributes(vm, extract_node_id(owner));
    let mut nodes = Vec::with_capacity(current.len());
    for (name, value) in current {
        match known.iter().position(|attr| attr.get_property("name").to_js_string() == name) {
            Some(at) => {
                let attr = known.swap_remove(at);
                let value = JsValue::String(value.into());
                attr.set_property("value".into(), value.clone());
                attr.set_property("nodeValue".into(), value);
                nodes.push(attr);
            }
            None => nodes.push(attribute_node(owner, name, value)),
        }
    }
    for removed in known {
        removed.set_property("ownerElement".into(), JsValue::Null);
    }
    let mut map = map.borrow_mut();
    map.length = nodes.len();
    map.elements = libjs::value::JsArray::from_vec(nodes).elements;
}

/// Keep the indexed Attr object when possible, but resolve the current
/// attribute value even if the script retained a map across mutations.
pub(super) fn lookup_attribute(vm: &mut Vm, matches: impl Fn(usize, &str) -> bool) -> JsValue {
    let owner = vm.current_this.get_property("__attributeOwner");
    let id = extract_node_id(&owner);
    if id == -9999 {
        return JsValue::Null;
    }
    let Some((index, (name, value))) = node_attributes(vm, id)
        .into_iter().enumerate().find(|(i, (name, _))| matches(*i, name))
    else {
        return JsValue::Null;
    };
    if let JsValue::Array(items) = &vm.current_this {
        let existing = items.borrow().get(index);
        if existing.get_property("name").to_js_string() == name
            && existing.get_property("ownerElement").strict_eq(&owner)
        {
            existing.set_property("value".into(), JsValue::String(value.clone().into()));
            existing.set_property("nodeValue".into(), JsValue::String(value.into()));
            return existing;
        }
    }
    attribute_node(&owner, name, value)
}

#[cfg(all(test, feature = "host"))]
#[test]
fn attribute_map_lookup_observes_pending_edits() {
    let mut page = crate::WebView::new(300, 200);
    page.set_html_no_js("<main title=one></main>");
    page.execute_js(&[String::from(r#"
        const m = document.querySelector("main");
        const a = m.attributes;
        const t = a.getNamedItem("TITLE");
        console.log(t === a.item(0), t.ownerElement === m, t.value, a.item(5) === null);
        m.setAttribute("title", "two");
        console.log(a.getNamedItem("title") === t, t.nodeValue);
        m.removeAttribute("title");
        console.log(a.getNamedItem("title") === null, a.item(0) === null);
    "#)]);
    assert_eq!(page.js_console().join(" "), "true true one true true two true true");
}

#[cfg(all(test, feature = "host"))]
#[test]
fn attributes_are_found_by_name() {
    let mut page = crate::WebView::new_headless(300, 200);
    page.set_html_no_js("<main title=one data-a=2></main>");
    page.execute_js(&[String::from(r#"
        const m = document.querySelector("main"), a = m.attributes;
        console.log(a.title.value, a["data-a"].value, a.nothing, a.length, [...a].length, a instanceof NamedNodeMap);
        const d = document.createElement("div"); d.setAttribute("onfocusin", "t");
        console.log(d.attributes["onfocusin"].expando, "onfocusin" in d.attributes, String(a));
        a.removeNamedItem("title"); console.log(m.hasAttribute("title"), a.length, a.title);
        const n = document.createAttribute("lang"); n.value = "de"; a.setNamedItem(n); console.log(m.lang, a.lang.value);
    "#)]);
    assert_eq!(page.js_console(), ["one 2 undefined 2 2 true", "undefined true [object NamedNodeMap]", "false 1 undefined", "de de"]);
}

pub(super) fn el_remove_attribute_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let attr = args.first().cloned().unwrap_or(JsValue::Null);
    if !attr.get_property("ownerElement").strict_eq(&vm.current_this) {
        vm.throw_native(vm.make_error("NotFoundError"));
        return JsValue::Undefined;
    }
    el_remove_attribute(vm, &[attr.get_property("name")]);
    attr.set_property("ownerElement".into(), JsValue::Null);
    attr
}

pub(super) fn attribute_names(vm: &mut Vm) -> Vec<JsValue> {
    let id = this_node_id(vm);
    node_attributes(vm, id).into_iter().map(|(key, _)| JsValue::String(key.into())).collect()
}

pub(super) fn el_has_attributes(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    JsValue::Bool(!attribute_names(vm).is_empty())
}

pub(super) fn el_attribute_names(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    make_array(attribute_names(vm))
}

pub(super) fn el_has_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(!matches!(el_get_attribute(vm, args), JsValue::Null))
}
