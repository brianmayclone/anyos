//! The document of a frame that has not been loaded from an address of its own.
//! Its nodes live only in the script, apart from the page.

use super::*;

pub(super) fn install_iframe_shim(vm: &mut Vm, obj: &mut JsObject, src: &str, srcdoc: &str) {
    let (document, window) = make_synthetic_iframe_context(vm, srcdoc);
    obj.set_hidden(String::from("_src"), JsValue::String(String::from(src).into()));
    obj.set_hidden(
        String::from("_srcdoc"),
        JsValue::String(String::from(srcdoc).into()),
    );
    obj.properties
        .insert(String::from("contentDocument"), Property::data(document));
    obj.properties
        .insert(String::from("contentWindow"), Property::data(window));
    obj.properties.insert(
        String::from("src"),
        Property::accessor(
            Some(native_fn("get src", iframe_src_get)),
            Some(native_fn("set src", iframe_src_set)),
        ),
    );
    obj.properties.insert(
        String::from("srcdoc"),
        Property::accessor(
            Some(native_fn("get srcdoc", iframe_srcdoc_get)),
            Some(native_fn("set srcdoc", iframe_srcdoc_set)),
        ),
    );
}

pub(super) fn iframe_src_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    vm.current_this.get_property("_src")
}

pub(super) fn iframe_src_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = arg_string(vm, args, 0);
    let frame = vm.current_this.clone();
    if option_env!("SURF_TRACE_FRAMES").is_some() {
        anyos_std::println!("[js-frame] source changed");
    }
    let nid = this_node_id(vm);
    let old = crate::js::live_attribute(vm, nid, "src");
    crate::js::mutation_observer::attribute(vm, &frame, "src", &old);
    frame.set_hidden_property(String::from("_src"), JsValue::String(value.clone().into()));

    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::SetAttribute {
            node_id: nid,
            name: String::from("src"),
            value,
        });
    }

    ensure_iframe_browsing_context(vm, &frame);
    iframe_queue_load_event(vm, frame);
    JsValue::Undefined
}

pub(super) fn iframe_srcdoc_get(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    vm.current_this.get_property("_srcdoc")
}

pub(super) fn iframe_srcdoc_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = arg_string(vm, args, 0);
    let frame = vm.current_this.clone();
    let nid = this_node_id(vm);
    let old = crate::js::live_attribute(vm, nid, "srcdoc");
    crate::js::mutation_observer::attribute(vm, &frame, "srcdoc", &old);
    frame.set_hidden_property(String::from("_srcdoc"), JsValue::String(value.clone().into()));

    if let Some(bridge) = get_bridge(vm) {
        bridge.mutations.push(DomMutation::SetAttribute {
            node_id: nid,
            name: String::from("srcdoc"),
            value,
        });
    }

    ensure_iframe_browsing_context(vm, &frame);
    iframe_queue_load_event(vm, frame);
    JsValue::Undefined
}

pub(super) fn ensure_iframe_browsing_context(vm: &mut Vm, frame: &JsValue) {
    let srcdoc = frame.get_property("_srcdoc").to_js_string();
    let (document, window) = make_synthetic_iframe_context(vm, &srcdoc);
    frame.set_property(String::from("contentDocument"), document);
    frame.set_property(String::from("contentWindow"), window);
}

pub(super) fn iframe_queue_load_event(vm: &mut Vm, frame: JsValue) {
    let source = frame.get_property("_src").to_js_string();
    if !source.is_empty() && !source.starts_with("about:blank") && frame.get_property("_srcdoc").to_js_string().is_empty() {
        // The network callback queues load after attaching the child.
        return;
    }
    if let Some(bridge) = get_bridge(vm) {
        let id = bridge.next_timer_id;
        bridge.next_timer_id += 1;
        push_pending_timer(
            &mut bridge.timers,
            PendingTimer {
                id,
                callback: native_fn("__iframe_load_event", iframe_load_event_timer),
                args: alloc::vec![frame.get_property("contentDocument")],
                this_arg: frame,
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                kind: crate::js::TimerKind::Ordinary,
            },
        );
    } else {
        iframe_fire_load_event(vm, frame);
    }
}

pub(super) fn iframe_load_event_timer(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if args.first().is_some_and(|doc| !vm.current_this.get_property("contentDocument").strict_eq(doc)) {
        return JsValue::Undefined;
    }
    if let Some(JsValue::String(src)) = args.get(1) {
        let id = extract_node_id(&vm.current_this);
        if id < 0 || !get_bridge(vm).is_some_and(|b| live_frame::valid_frame_target(b.dom(), id as usize, src)) {
            return JsValue::Undefined;
        }
    }
    iframe_fire_load_event(vm, vm.current_this.clone());
    JsValue::Undefined
}

pub(super) fn iframe_fire_load_event(vm: &mut Vm, frame: JsValue) {
    let node_id = extract_node_id(&frame);
    if matches!(frame, JsValue::Undefined | JsValue::Null) {
        return;
    }
    let listener_node_id = crate::js::event_listener_node_key(node_id);
    let saved_this = vm.current_this.clone();
    vm.current_this = frame.clone();
    let evt = crate::js::build_event_object(vm, "load", &crate::js::EventData::None, frame, false, false);
    dispatch_synthetic_event(vm, listener_node_id, "load", Some(evt));
    vm.current_this = saved_this;
    vm.drain_microtasks();
}

pub(super) fn make_synthetic_iframe_context(vm: &mut Vm, srcdoc: &str) -> (JsValue, JsValue) {
    let document = JsValue::Object(Rc::new(RefCell::new(JsObject::new())));
    let window = JsValue::Object(Rc::new(RefCell::new(JsObject::new())));

    document.set_property(String::from("nodeType"), JsValue::Number(9.0));
    document.set_property(
        String::from("nodeName"),
        JsValue::String(String::from("#document").into()),
    );
    frame_dom::populate(vm, &document, srcdoc);
    document.set_property(String::from("defaultView"), window.clone());
    document.set_property(
        String::from("querySelector"),
        native_fn("querySelector", frame_dom::query_selector),
    );
    document.set_property(
        String::from("querySelectorAll"),
        native_fn("querySelectorAll", frame_dom::query_selector_all),
    );
    document.set_property(
        String::from("getElementsByTagName"),
        native_fn("getElementsByTagName", frame_dom::get_elements_by_tag_name),
    );
    document.set_property(
        String::from("getElementById"),
        native_fn("getElementById", frame_dom::get_element_by_id),
    );
    document.set_property(
        String::from("createElement"),
        native_fn("createElement", iframe_doc_create_element),
    );
    document.set_property(
        String::from("createElementNS"),
        native_fn("createElementNS", iframe_doc_create_element_ns),
    );
    document.set_property(
        String::from("createTextNode"),
        native_fn("createTextNode", iframe_doc_create_text_node),
    );
    document.set_property(
        String::from("createDocumentFragment"),
        native_fn(
            "createDocumentFragment",
            iframe_doc_create_document_fragment,
        ),
    );
    document.set_property(
        String::from("importNode"),
        native_fn("importNode", iframe_doc_import_node),
    );
    document.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", frame_dom::add_listener),
    );
    document.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", frame_dom::remove_listener),
    );
    document.set_property(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", frame_dom::dispatch),
    );

    frame_writing::install(vm, &document);

    let base = crate::js::window::frame_window_prototype(vm);
    if let (JsValue::Object(window), JsValue::Object(base)) = (&window, base) {
        window.borrow_mut().prototype = Some(base);
    }
    window.set_hidden_property("globalThis".into(), window.clone());
    window.set_property(String::from("document"), document.clone());
    window.set_property(String::from("self"), window.clone());
    window.set_property(String::from("window"), window.clone());
    window.set_property(String::from("top"), vm.get_global("window"));
    window.set_property(String::from("parent"), vm.get_global("window"));
    window.set_property(String::from("screenX"), JsValue::Number(0.0));
    window.set_property(String::from("screenY"), JsValue::Number(0.0));
    window.set_property(String::from("innerWidth"), JsValue::Number(1024.0));
    window.set_property(String::from("innerHeight"), JsValue::Number(768.0));
    window.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", frame_dom::add_listener),
    );
    window.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", frame_dom::remove_listener),
    );
    window.set_property(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", frame_dom::dispatch),
    );
    window.set_property(
        String::from("getComputedStyle"),
        native_fn("getComputedStyle", iframe_get_computed_style),
    );
    // Nobody listens in the initial document yet.
    window.set_property("postMessage".into(), native_fn("postMessage", |_, _| JsValue::Undefined));
    for key in [
        "Event",
        "MouseEvent",
        "KeyboardEvent",
        "WheelEvent",
        "PointerEvent",
        "FocusEvent",
        "InputEvent",
        "CustomEvent",
        "requestAnimationFrame",
        "cancelAnimationFrame",
        "setTimeout",
        "clearTimeout",
        "setInterval",
        "clearInterval",
        "queueMicrotask",
        "performance",
        "console",
        "navigator",
        "crypto",
        "screen",
        "localStorage",
        "sessionStorage",
        "fetch",
        "XMLHttpRequest",
        "Request",
        "Response",
        "Headers",
        "URL",
        "URLSearchParams",
        "TextEncoder",
        "TextDecoder",
        "Blob",
        "FormData",
        "AbortController",
        "EventTarget",
        "Node",
        "Element",
        "HTMLElement",
        "Document",
        "DocumentFragment",
        "MutationObserver",
        "atob",
        "btoa",
    ] {
        let value = vm.get_global(key);
        if !value.is_undefined() {
            window.set_property(String::from(key), value);
        }
    }
    (document, window)
}

pub(super) fn iframe_doc_create_element(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    make_synthetic_frame_element_with_tag(vm, vm.current_this.clone(), _args, 0)
}

pub(super) fn iframe_doc_create_element_ns(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    make_synthetic_frame_element_with_tag(vm, vm.current_this.clone(), args, 1)
}

pub(super) fn iframe_doc_create_text_node(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let text = arg_string(vm, args, 0);
    let obj = JsValue::Object(Rc::new(RefCell::new(JsObject::new())));
    obj.set_property(String::from("__nodeId"), JsValue::Number(-9999.0));
    obj.set_property(String::from("nodeType"), JsValue::Number(3.0));
    obj.set_property(
        String::from("nodeName"),
        JsValue::String(String::from("#text").into()),
    );
    obj.set_property(String::from("data"), JsValue::String(text.clone().into()));
    obj.set_property(String::from("textContent"), JsValue::String(text.into()));
    obj.set_property(String::from("parentNode"), JsValue::Null);
    obj
}

pub(super) fn iframe_doc_create_document_fragment(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let obj = make_synthetic_frame_element(vm, vm.current_this.clone());
    obj.set_property(String::from("nodeType"), JsValue::Number(11.0));
    obj.set_property(
        String::from("nodeName"),
        JsValue::String(String::from("#document-fragment").into()),
    );
    obj.set_property(
        String::from("tagName"),
        JsValue::String(String::from("#document-fragment").into()),
    );
    obj
}

pub(super) fn iframe_doc_import_node(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    args.first().cloned().unwrap_or(JsValue::Null)
}

pub(super) fn iframe_element_get_bounding_client_rect(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    live_frame::refresh_bounds(vm);
    // Detached nodes have no layout box. Honor explicit pixel sizes.
    let dimension = |name| inline_style::cached(&vm.current_this).get_property(name)
        .to_js_string().trim_end_matches("px").parse::<f64>().unwrap_or(0.0).max(0.0);
    let size = |name, fallback| match vm.current_this.get_property(name) {
        JsValue::Number(n) => n,
        _ => fallback,
    };
    let width = size("offsetWidth", dimension("width"));
    let height = size("offsetHeight", dimension("height"));
    let x = size("offsetLeft", 0.0);
    let y = size("offsetTop", 0.0);
    let rect = JsValue::new_object();
    for (key, value) in [
        ("x", x),
        ("y", y),
        ("left", x),
        ("top", y),
        ("width", width),
        ("height", height),
        ("right", x + width),
        ("bottom", y + height),
    ] {
        rect.set_property(String::from(key), JsValue::Number(value));
    }
    rect
}

pub(super) fn iframe_noop(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Undefined
}

pub(super) fn iframe_get_computed_style(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let target = args.first().cloned().unwrap_or(JsValue::Undefined);
    let style = inline_style::cached(&target);
    if style.is_undefined() || style.is_null() {
        let style = make_css_style_declaration(vm, -9999);
        if !target.get_property("__childNode").is_undefined() {
            target.set_hidden_property("style".into(), style.clone());
        }
        style
    } else {
        style
    }
}

pub(super) fn iframe_element_append_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    if let Some(children) = fragment_children(&child) {
        for fragment_child in children {
            iframe_append_child_ref(&vm.current_this, fragment_child);
        }
        return child;
    }
    iframe_append_child_ref(&vm.current_this, child.clone());
    child
}

pub(super) fn iframe_element_remove_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    iframe_remove_child_ref(&vm.current_this, &child);
    clear_js_parent_links(&child);
    child
}

pub(super) fn iframe_element_insert_before(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let child = args.first().cloned().unwrap_or(JsValue::Null);
    let reference = args.get(1).cloned().unwrap_or(JsValue::Null);
    if reference.is_null() || reference.is_undefined() {
        iframe_append_child_ref(&vm.current_this, child.clone());
    } else {
        iframe_insert_child_before_ref(&vm.current_this, child.clone(), &reference);
    }
    child
}

pub(super) fn iframe_element_replace_child(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let new_child = args.first().cloned().unwrap_or(JsValue::Null);
    let old_child = args.get(1).cloned().unwrap_or(JsValue::Null);
    if !old_child.is_null() && !old_child.is_undefined() {
        iframe_remove_child_ref(&vm.current_this, &old_child);
        clear_js_parent_links(&old_child);
    }
    iframe_append_child_ref(&vm.current_this, new_child);
    old_child
}

pub(super) fn iframe_element_set_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut name = arg_string(vm, args, 0);
    let value = arg_string(vm, args, 1);
    if name == "className" {
        name = String::from("class");
    }
    iframe_set_attribute_on(&vm.current_this, &name, &value);
    JsValue::Undefined
}

pub(super) fn iframe_element_get_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut name = arg_string(vm, args, 0);
    if name == "className" {
        name = String::from("class");
    }
    iframe_get_attribute_from(&vm.current_this, &name)
}

pub(super) fn iframe_element_remove_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let mut name = arg_string(vm, args, 0);
    if name == "className" {
        name = String::from("class");
    }
    if let JsValue::Object(attrs) = vm.current_this.get_property("__frameAttrs") {
        attrs.borrow_mut().properties.remove(&name);
    }
    match name.as_str() {
        "class" => {
            vm.current_this
                .set_property(String::from("className"), JsValue::String(String::new().into()));
            let class_list = vm.current_this.get_property("classList");
            class_list.set_property(String::from("__value"), JsValue::String(String::new().into()));
        }
        "id" => vm
            .current_this
            .set_property(String::from("id"), JsValue::String(String::new().into())),
        _ => {}
    }
    JsValue::Undefined
}

pub(super) fn iframe_element_has_attribute(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(!iframe_element_get_attribute(vm, args).is_null())
}

pub(super) fn iframe_element_matches(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let selector = arg_string(vm, args, 0);
    JsValue::Bool(iframe_matches_selector(&vm.current_this, &selector))
}

pub(super) fn iframe_element_closest(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let selector = arg_string(vm, args, 0);
    if iframe_matches_selector(&vm.current_this, &selector) {
        vm.current_this.clone()
    } else {
        JsValue::Null
    }
}

pub(super) fn iframe_element_clone_node(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let owner = vm.current_this.get_property("ownerDocument");
    let clone = make_synthetic_frame_element(vm, owner);
    for key in [
        "nodeName",
        "tagName",
        "id",
        "className",
        "value",
        "textContent",
    ] {
        clone.set_property(String::from(key), vm.current_this.get_property(key));
    }
    clone
}

pub(super) fn iframe_append_child_ref(parent: &JsValue, child: JsValue) {
    let old_parent = child.get_property("parentNode");
    if !old_parent.is_null() && !old_parent.is_undefined() {
        iframe_remove_child_ref(&old_parent, &child);
    }
    let children = parent.get_property("children");
    if let JsValue::Array(arr) = &children {
        arr.borrow_mut().push(child);
        refresh_element_children_metadata(parent);
    }
}

pub(super) fn iframe_insert_child_before_ref(parent: &JsValue, child: JsValue, reference: &JsValue) {
    let old_parent = child.get_property("parentNode");
    if !old_parent.is_null() && !old_parent.is_undefined() {
        iframe_remove_child_ref(&old_parent, &child);
    }
    let children = parent.get_property("children");
    if let JsValue::Array(arr) = &children {
        let mut arr_mut = arr.borrow_mut();
        let existing = arr_mut
            .elements
            .iter()
            .find(|(_, value)| same_js_reference(value, &child))
            .map(|(idx, _)| *idx);
        if let Some(idx) = existing {
            arr_mut.elements.remove(&idx);
        }
        let insert_idx = arr_mut
            .elements
            .iter()
            .find(|(_, value)| same_js_reference(value, reference))
            .map(|(idx, _)| *idx)
            .unwrap_or(arr_mut.length);
        arr_mut.insert_and_shift(insert_idx, child);
        drop(arr_mut);
        refresh_element_children_metadata(parent);
    }
}

pub(super) fn iframe_remove_child_ref(parent: &JsValue, child: &JsValue) -> bool {
    let children = parent.get_property("children");
    let mut removed = false;
    if let JsValue::Array(arr) = &children {
        let mut arr_mut = arr.borrow_mut();
        let mut next = Vec::new();
        for value in arr_mut.elements.values() {
            if same_js_reference(value, child) {
                removed = true;
            } else {
                next.push(value.clone());
            }
        }
        arr_mut.elements.clear();
        arr_mut.length = 0;
        for value in next {
            arr_mut.push(value);
        }
        drop(arr_mut);
        refresh_element_children_metadata(parent);
    }
    removed
}

pub(super) fn same_js_reference(a: &JsValue, b: &JsValue) -> bool {
    match (a, b) {
        (JsValue::Object(a), JsValue::Object(b)) => Rc::ptr_eq(a, b),
        (JsValue::Array(a), JsValue::Array(b)) => Rc::ptr_eq(a, b),
        _ => false,
    }
}

pub(super) fn iframe_set_attribute_on(target: &JsValue, name: &str, value: &str) {
    target.get_property("__frameAttrs").set_property(String::from(name), JsValue::String(String::from(value).into()));
    match name {
        "class" => {
            target.set_property(
                String::from("className"),
                JsValue::String(String::from(value).into()),
            );
            let class_list = target.get_property("classList");
            class_list.set_property(
                String::from("__value"),
                JsValue::String(String::from(value).into()),
            );
        }
        "id" => target.set_property(String::from("id"), JsValue::String(String::from(value).into())),
        "value" => target.set_property(String::from("value"), JsValue::String(String::from(value).into())),
        _ => {}
    }
}

pub(super) fn iframe_get_attribute_from(target: &JsValue, name: &str) -> JsValue {
    if name == "class" {
        let value = target.get_property("className");
        return if value.is_undefined() {
            JsValue::Null
        } else {
            value
        };
    }
    let value = target.get_property("__frameAttrs").get_property(name);
    if value.is_undefined() {
        JsValue::Null
    } else {
        value
    }
}

pub(super) fn iframe_matches_selector(target: &JsValue, selector: &str) -> bool {
    let selector = selector.trim();
    if selector.is_empty() {
        return false;
    }
    if let Some(id) = selector.strip_prefix('#') {
        return target.get_property("id").to_js_string() == id;
    }
    if let Some(class_name) = selector.strip_prefix('.') {
        return target
            .get_property("className")
            .to_js_string()
            .split_whitespace()
            .any(|class| class == class_name);
    }
    target
        .get_property("tagName")
        .to_js_string()
        .eq_ignore_ascii_case(selector)
}

pub(super) fn make_synthetic_frame_element_with_tag(
    vm: &mut Vm,
    owner_document: JsValue,
    args: &[JsValue],
    tag_arg_index: usize,
) -> JsValue {
    let el = make_synthetic_frame_element(vm, owner_document);
    let raw = arg_string(vm, args, tag_arg_index);
    let tag = if raw.is_empty() {
        String::from("DIV")
    } else {
        raw.to_ascii_uppercase()
    };
    el.set_property(String::from("nodeName"), JsValue::String(tag.clone().into()));
    el.set_property(String::from("tagName"), JsValue::String(tag.into()));
    el
}

pub(super) fn make_synthetic_frame_element(vm: &mut Vm, owner_document: JsValue) -> JsValue {
    let obj = frame_element_fields(owner_document, "DIV".into());
    obj.set_property(
        String::from("classList"),
        classlist::make_class_list(vm, -9999, ""),
    );
    obj.set_property(String::from("style"), make_css_style_declaration(vm, -9999));
    install_frame_methods(&obj);
    obj
}

pub(super) fn frame_element_fields(owner_document: JsValue, tag: String) -> JsValue {
    let obj = JsValue::Object(Rc::new(RefCell::new(JsObject::new())));
    obj.set_hidden_property(String::from("__frameAttrs"), JsValue::new_object());
    obj.set_property(String::from("__nodeId"), JsValue::Number(-9999.0));
    obj.set_property(String::from("nodeType"), JsValue::Number(1.0));
    obj.set_property(
        String::from("nodeName"),
        JsValue::String(tag.clone().into()),
    );
    obj.set_property("localName".into(), JsValue::String(tag.to_ascii_lowercase().into()));
    obj.set_property(
        String::from("tagName"),
        JsValue::String(tag.into()),
    );
    obj.set_property(String::from("ownerDocument"), owner_document);
    obj.set_property(String::from("value"), JsValue::String(String::new().into()));
    obj.set_property(String::from("textContent"), JsValue::String(String::new().into()));
    obj.set_property(String::from("className"), JsValue::String(String::new().into()));
    obj.set_property(String::from("id"), JsValue::String(String::new().into()));
    obj.set_property(String::from("shadowRoot"), JsValue::Null);
    obj.set_property(String::from("children"), make_array(Vec::new()));
    obj.set_property(String::from("childNodes"), make_array(Vec::new()));
    obj.set_property(String::from("firstChild"), JsValue::Null);
    obj.set_property(String::from("lastChild"), JsValue::Null);
    obj.set_property(String::from("parentNode"), JsValue::Null);
    obj
}

pub(super) fn install_frame_methods(obj: &JsValue) {
    obj.set_property(
        String::from("querySelector"),
        native_fn("querySelector", frame_dom::query_selector),
    );
    obj.set_property(
        String::from("querySelectorAll"),
        native_fn("querySelectorAll", frame_dom::query_selector_all),
    );
    obj.set_property(
        String::from("getElementsByTagName"),
        native_fn("getElementsByTagName", frame_dom::get_elements_by_tag_name),
    );
    obj.set_property(
        String::from("getBoundingClientRect"),
        native_fn(
            "getBoundingClientRect",
            iframe_element_get_bounding_client_rect,
        ),
    );
    obj.set_property(
        String::from("dispatchEvent"),
        native_fn("dispatchEvent", frame_dom::dispatch),
    );
    obj.set_property(
        String::from("appendChild"),
        native_fn("appendChild", iframe_element_append_child),
    );
    obj.set_property(
        String::from("removeChild"),
        native_fn("removeChild", iframe_element_remove_child),
    );
    obj.set_property(
        String::from("insertBefore"),
        native_fn("insertBefore", iframe_element_insert_before),
    );
    obj.set_property(
        String::from("replaceChild"),
        native_fn("replaceChild", iframe_element_replace_child),
    );
    obj.set_property(
        String::from("setAttribute"),
        native_fn("setAttribute", iframe_element_set_attribute),
    );
    obj.set_property(
        String::from("getAttribute"),
        native_fn("getAttribute", iframe_element_get_attribute),
    );
    obj.set_property(
        String::from("removeAttribute"),
        native_fn("removeAttribute", iframe_element_remove_attribute),
    );
    obj.set_property(
        String::from("hasAttribute"),
        native_fn("hasAttribute", iframe_element_has_attribute),
    );
    obj.set_property(
        String::from("addEventListener"),
        native_fn("addEventListener", frame_dom::add_listener),
    );
    obj.set_property(
        String::from("removeEventListener"),
        native_fn("removeEventListener", frame_dom::remove_listener),
    );
    obj.set_property(
        String::from("matches"),
        native_fn("matches", iframe_element_matches),
    );
    obj.set_property(
        String::from("closest"),
        native_fn("closest", iframe_element_closest),
    );
    obj.set_property(
        String::from("cloneNode"),
        native_fn("cloneNode", iframe_element_clone_node),
    );
    obj.set_property(String::from("click"), native_fn("click", frame_dom::click));
    obj.set_property(String::from("focus"), native_fn("focus", frame_dom::focus));
    obj.set_property(String::from("blur"), native_fn("blur", iframe_noop));
    obj.set_property(
        String::from("scrollIntoView"),
        native_fn("scrollIntoView", iframe_noop),
    );
}
