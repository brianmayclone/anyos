//! Listeners of elements, focus, the way of an event through the tree, and what a
//! click does by default.

use super::*;

/// Standalone EventTargets have no DOM node ID. Keep their subscriptions
/// per object so unrelated emitters cannot receive each other's events.
pub(super) fn update_local_listener(vm: &mut Vm, args: &[JsValue], remove: bool) -> bool {
    let table = vm.current_this.get_property("__eventTargetListeners");
    if !table.is_object() {
        return false;
    }
    let Some(listener) = args.get(1) else { return true };
    let event = arg_string(vm, args, 0);
    let mut listeners = match table.get_property(&event) {
        JsValue::Array(a) => a.borrow().values_vec(),
        _ => Vec::new(),
    };
    let at = listeners.iter().position(|v| v.strict_eq(listener));
    match (remove, at) {
        (true, Some(i)) => { listeners.remove(i); }
        (false, None) => listeners.push(listener.clone()),
        _ => return true,
    }
    table.set_property(event, make_array(listeners));
    true
}

pub(super) fn el_remove_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if update_local_listener(vm, args, true) {
        return JsValue::Undefined;
    }
    crate::js::native_remove_event_listener(vm, args)
}

pub(super) fn el_add_event_listener(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if matches!(args.first(), Some(JsValue::String(name)) if &**name == "slotchange") {
        slots::listening(vm);
    }
    if crate::js::window_event_receiver(vm) {
        return crate::js::window::win_add_event_listener(vm, args);
    }
    if update_local_listener(vm, args, false) {
        return JsValue::Undefined;
    }
    let nid = crate::js::event_target_node_id(vm);
    let event = arg_string(vm, args, 0);
    #[cfg(feature="host")]
    if libjs::debug_flag!("SURF_HOST_TRACE_FRAMES"){
        eprintln!("[frame] listener={event} node={nid}");
    }
    let callback = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    // Third argument: boolean or EventListenerOptions { capture: bool }.
    // Per W3C DOM §2.9 — defaults to false (bubble phase).
    let (capture, once) = crate::js::listener_options(vm, args);
    if let Some(bridge) = get_bridge(vm) {
        bridge.register_listener(crate::js::event_listener_node_key(nid), event, callback, capture, once);
    }
    JsValue::Undefined
}

// Pointer id 1 is the primary mouse supplied by the UI. Do not let a
// different pointer or an unrelated element release an active capture.
pub(super) fn mouse_target(vm: &mut Vm, args: &[JsValue]) -> Option<usize> {
    if args.first()?.to_number() != 1.0 {
        return None;
    }
    let id = usize::try_from(this_node_id(vm)).ok()?;
    get_bridge(vm)?.dom().nodes.get(id)?;
    Some(id)
}

pub(super) fn el_set_pointer_capture(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(id) = mouse_target(vm, args) {
        if let Some(bridge) = get_bridge(vm) {
            let mut mouse = bridge.mouse_pointer.get();
            if mouse.pressed {
                mouse.capture = Some(id);
                bridge.mouse_pointer.set(mouse);
            }
        }
    }
    JsValue::Undefined
}

pub(super) fn el_has_pointer_capture(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    JsValue::Bool(mouse_target(vm, args).is_some_and(|id| {
        get_bridge(vm).is_some_and(|b| b.mouse_pointer.get().capture == Some(id))
    }))
}

pub(super) fn el_release_pointer_capture(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if let Some(id) = mouse_target(vm, args) {
        if let Some(bridge) = get_bridge(vm) {
            let mut mouse = bridge.mouse_pointer.get();
            if mouse.capture == Some(id) {
                mouse.capture = None;
                bridge.mouse_pointer.set(mouse);
            }
        }
    }
    JsValue::Undefined
}

pub(super) fn el_focus(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let doc = vm.get_global("document");
    let previous = doc.get_property("__activeElement");
    let id = this_node_id(vm);
    if id == extract_node_id(&previous) {
        return JsValue::Undefined;
    }
    let next = vm.current_this.clone();
    if let JsValue::Object(_) = previous {
        vm.current_this = previous;
        el_blur(vm, &[]);
        vm.current_this = next.clone();
    }
    doc.set_hidden_property("__activeElement".into(), next);
    if let Some(bridge) = get_bridge(vm) {
        if bridge.mutations.is_empty() {
            if let Some(node) = bridge.resolve_node_id(id) {
                let dom = bridge.dom();
                dom.radio_focus.remember(dom, node);
            }
        } else {
            // Resolve new controls and their form owners after earlier edits.
            bridge.mutations.push(DomMutation::RememberRadioFocus { node_id: id });
        }
    }
    let target = crate::js::event_listener_node_key(id);
    dispatch_synthetic_event(vm, target, "focus", None);
    dispatch_synthetic_event(vm, target, "focusin", None);
    JsValue::Undefined
}

/// Focus or leave an element on behalf of the user.
pub(in crate::js) fn move_focus(vm: &mut Vm, element: JsValue, to: bool) {
    let saved = core::mem::replace(&mut vm.current_this, element);
    if to {
        el_focus(vm, &[]);
    } else {
        el_blur(vm, &[]);
    }
    vm.current_this = saved;
}

pub(super) fn el_blur(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    let doc = vm.get_global("document");
    let id = this_node_id(vm);
    if id == extract_node_id(&doc.get_property("__activeElement")) {
        doc.set_hidden_property("__activeElement".into(), JsValue::Null);
        let target = crate::js::event_listener_node_key(id);
        dispatch_synthetic_event(vm, target, "blur", None);
        dispatch_synthetic_event(vm, target, "focusout", None);
    }
    JsValue::Undefined
}

pub(in crate::js) fn el_dispatch_event(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    if !args.first().is_some_and(|event| event.is_object() && !vm.get_property_with_proto(event, "type").is_undefined()) {
        vm.throw_native(vm.make_type_error("dispatchEvent requires an Event"));
        return JsValue::Undefined;
    }
    let target = vm.current_this.clone();
    let table = target.get_property("__eventTargetListeners");
    if table.is_object() {
        let event = args.first().cloned().unwrap_or(JsValue::Undefined);
        let name = event.get_property("type").to_js_string();
        event.set_property("target".into(), target.clone());
        event.set_property("currentTarget".into(), target.clone());
        if let JsValue::Array(a) = table.get_property(&name) {
            let callbacks = a.borrow().values_vec();
            for callback in callbacks {
                crate::js::call_event_listener(vm, &callback, &event, &target);
            }
        }
        event.set_property("currentTarget".into(), JsValue::Null);
        return JsValue::Bool(!event.get_property("defaultPrevented").to_boolean());
    }
    let key = if crate::js::window_event_receiver(vm) {
        vm.current_this = vm.get_global("window");
        usize::MAX
    } else {
        crate::js::event_listener_node_key(crate::js::event_target_node_id(vm))
    };
    let event = args.first().cloned().unwrap_or(JsValue::Undefined);
    let event_name = match event.get_property("type") {
        JsValue::String(s) if !s.is_empty() => s,
        _ => return JsValue::Bool(true),
    };
    JsValue::Bool(dispatch_synthetic_event(
        vm,
        key,
        &event_name,
        Some(event),
    ))
}

pub(super) fn el_click(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let nid = this_node_id(vm);
    let target = vm.current_this.clone();
    if nid == -9999 || target.get_property("__clickInProgress").to_boolean() {
        return JsValue::Undefined;
    }
    if matches!(read_tag_name(vm, nid).as_str(), "INPUT" | "SELECT" | "BUTTON" | "TEXTAREA")
        && !crate::js::live_attribute(vm, nid, "disabled").is_null()
    {
        return JsValue::Undefined;
    }
    target.set_hidden_property("__clickInProgress".into(), JsValue::Bool(true));
    let allowed = dispatch_synthetic_event(vm, crate::js::event_listener_node_key(nid), "click", None);
    if allowed && !crate::js::live_attribute(vm, nid, "popovertarget").is_null() {
        popover::input(vm, "click", &target);
    }
    if allowed {
        // A link follows its address even outside the document.
        if read_tag_name(vm, nid).eq_ignore_ascii_case("a") {
            follow_link(vm, nid);
        } else if let Some(real) = get_bridge(vm).and_then(|b| b.resolve_node_id(nid)) {
            queue_click_default_action(vm, real);
        }
    }
    target.set_hidden_property("__clickInProgress".into(), JsValue::Bool(false));
    JsValue::Undefined
}

pub(in crate::js) fn dispatch_synthetic_event(
    vm: &mut Vm,
    node_id: usize,
    event_name: &str,
    event_obj: Option<JsValue>,
) -> bool {
    let default_bubbles = synthetic_event_bubbles(event_name);
    let default_cancelable = synthetic_event_cancelable(event_name);
    let target = vm.current_this.clone();
    let evt = event_obj.unwrap_or_else(|| {
        let data = if matches!(event_name, "focus" | "focusin" | "blur" | "focusout") {
            crate::js::EventData::Focus { related_target_id: None }
        } else {
            crate::js::EventData::Mouse {
                client_x: 0.0, client_y: 0.0, page_x: 0.0, page_y: 0.0,
                screen_x: 0.0, screen_y: 0.0, offset_x: 0.0, offset_y: 0.0, related: None,
                button: 0, buttons: 0, ctrl_key: false, shift_key: false,
                alt_key: false, meta_key: false, detail: 0,
            }
        };
        let event = crate::js::build_event_object(
            vm,
            event_name,
            &data,
            target.clone(),
            default_bubbles,
            default_cancelable,
        );
        if event_name == "click" {
            event.set_property("isTrusted".into(), JsValue::Bool(false));
        }
        event
    });
    let bubbles = match evt.get_property("bubbles") {
        JsValue::Bool(value) => value,
        _ => default_bubbles,
    };
    evt.set_property(String::from("target"), target.clone());

    let mut path = live_event_path(vm, &target, node_id, evt.get_property("composed").to_boolean());
    if evt.get_property("type").to_js_string() == "load" && path.len() > 1 {
        path.retain(|entry| entry.key != usize::MAX);
    }
    // Propagation flags are scoped to this event. A listener may dispatch
    // another event while the outer event is still being delivered.
    let saved = get_bridge(vm).map(|b| {
        let saved = (b.propagation_stopped, b.immediate_stopped);
        b.propagation_stopped = false;
        b.immediate_stopped = false;
        saved
    });
    for entry in path.iter().skip(1).rev() {
        if synthetic_event_stopped(vm) {
            break;
        }
        dispatch_ancestor(vm, &evt, &path, entry, event_name, true);
    }

    if !synthetic_event_stopped(vm) {
        expose_event_path(&evt, &path, &path[0], 2.0);
        let callbacks = synthetic_event_callbacks(vm, node_id, event_name, None);
        // A handler may replace itself. The new one waits for the next event.
        let direct_inline_called = callbacks.iter().any(|cb| {
            cb.inline || synthetic_event_listener_matches_property(vm, &target, event_name, &cb.callback)
        });
        for cb in callbacks {
            cb.invoke(vm, &evt, &target);
            if synthetic_event_immediate_stopped(vm) {
                break;
            }
        }

        if !direct_inline_called && !synthetic_event_immediate_stopped(vm) {
            let inline_name = alloc::format!("on{}", event_name);
            let inline = vm.get_property_invoking_getter(&target, &inline_name);
            if matches!(inline, JsValue::Function(_) | JsValue::Object(_)) {
                crate::js::call_event_listener(vm, &inline, &evt, &target);
            }
        }
    }

    for entry in path.iter().skip(1) {
        if synthetic_event_stopped(vm) {
            break;
        }
        if bubbles || entry.at_host {
            dispatch_ancestor(vm, &evt, &path, entry, event_name, false);
        }
    }

    clear_event_path(&evt, &path);
    if let (Some(b), Some((stopped, immediate))) = (get_bridge(vm), saved) {
        b.propagation_stopped = stopped;
        b.immediate_stopped = immediate;
    }
    !evt.get_property("defaultPrevented").to_boolean()
}

pub(super) fn synthetic_event_bubbles(event_name: &str) -> bool {
    !matches!(
        event_name,
        "close" | "cancel" | "focus" | "blur" | "scroll" | "load" | "unload" | "error" | "mouseenter" | "mouseleave" | "pointerenter" | "pointerleave"
    )
}

pub(super) fn synthetic_event_cancelable(event_name: &str) -> bool {
    !matches!(event_name, "close" | "focus" | "focusin" | "blur" | "focusout" | "scroll" | "load" | "unload")
}

pub(in crate::js) struct EventPathEntry {
    pub(in crate::js) key: usize,
    pub(in crate::js) node: JsValue,
    target: JsValue,
    visible_from: usize,
    at_host: bool,
}

// Snapshot the live tree before callbacks run. A listener is free to move
// the target and children can still have virtual IDs until the next layout.
pub(in crate::js) fn live_event_path(vm: &mut Vm, source: &JsValue, key: usize, composed: bool) -> Vec<EventPathEntry> {
    let document = vm.get_global("document");
    let mut node = source.clone();
    let mut target = source.clone();
    let mut visible_from = 0;
    let mut at_host = false;
    let mut path = Vec::new();
    let mut seen = alloc::collections::BTreeSet::new();
    loop {
        let id = extract_node_id(&node);
        let at_document = node.strict_eq(&document) || id == 0;
        let key = if path.is_empty() { key } else if at_document { 0 } else { crate::js::event_listener_node_key(id) };
        if !seen.insert(key) {
            break;
        }
        path.push(EventPathEntry {
            key,
            node: if at_document { document.clone() } else { node.clone() },
            target: target.clone(),
            visible_from,
            at_host,
        });
        if at_document {
            path.push(EventPathEntry {
                key: usize::MAX, node: vm.get_global("window"), target, visible_from, at_host: false,
            });
            break;
        }
        let host = node.get_property("__shadowHost");
        at_host = host.is_object();
        node = if at_host {
            if !composed {
                break;
            }
            if node.get_property("mode").to_js_string() == "closed" {
                visible_from = path.len();
            }
            target = host.clone();
            host
        } else {
            live_parent(vm, &node)
        };
        if !node.is_object() {
            break;
        }
    }
    path
}

pub(in crate::js) fn composed_path(vm: &mut Vm, _: &[JsValue]) -> JsValue {
    // Each call returns an independent snapshot, empty after dispatch.
    match vm.current_this.get_property("__eventPath") {
        JsValue::Array(a) => make_array(a.borrow().values_vec()),
        _ => make_array(Vec::new()),
    }
}

pub(in crate::js) fn expose_event_path(evt: &JsValue, path: &[EventPathEntry], entry: &EventPathEntry, phase: f64) {
    let visible = path[entry.visible_from..].iter().map(|e| e.node.clone()).collect();
    evt.set_hidden_property("__eventPath".into(), make_array(visible));
    evt.set_property("target".into(), entry.target.clone());
    evt.set_property("currentTarget".into(), entry.node.clone());
    evt.set_property("eventPhase".into(), JsValue::Number(if entry.at_host { 2.0 } else { phase }));
}

pub(in crate::js) fn clear_event_path(evt: &JsValue, path: &[EventPathEntry]) {
    evt.set_hidden_property("__eventPath".into(), JsValue::Undefined);
    evt.set_property("currentTarget".into(), JsValue::Null);
    evt.set_property("eventPhase".into(), JsValue::Number(0.0));
    evt.set_property("target".into(), path.last().unwrap().target.clone());
}

pub(super) fn dispatch_ancestor(vm: &mut Vm, evt: &JsValue, path: &[EventPathEntry], entry: &EventPathEntry, name: &str, capture: bool) {
    let callbacks = synthetic_event_callbacks(vm, entry.key, name, Some(capture));
    if callbacks.is_empty() {
        return;
    }
    let phase = if capture { 1.0 } else { 3.0 };
    expose_event_path(evt, path, entry, phase);
    for cb in callbacks {
        cb.invoke(vm, evt, &entry.node);
        if synthetic_event_immediate_stopped(vm) {
            break;
        }
    }
}

pub(in crate::js) fn synthetic_event_callbacks(
    vm: &mut Vm,
    node_id: usize,
    event_name: &str,
    capture: Option<bool>,
) -> Vec<crate::js::EventListener> {
    if let Some(bridge) = get_bridge(vm) {
        bridge.listeners_of(node_id)
            .filter(|listener| {
                listener.event == event_name
                    && capture.map_or(true, |wanted| listener.capture == wanted)
            })
            .cloned()
            .collect()
    } else {
        Vec::new()
    }
}

pub(super) fn synthetic_event_listener_matches_property(
    vm: &mut Vm,
    target: &JsValue,
    event_name: &str,
    callback: &JsValue,
) -> bool {
    let inline_name = alloc::format!("on{}", event_name);
    let inline = vm.get_property_invoking_getter(target, &inline_name);
    matches!(inline, JsValue::Function(_) | JsValue::Object(_)) && inline.strict_eq(callback)
}

pub(super) fn synthetic_event_stopped(vm: &mut Vm) -> bool {
    get_bridge(vm)
        .map(|bridge| bridge.propagation_stopped || bridge.immediate_stopped)
        .unwrap_or(false)
}

pub(super) fn synthetic_event_immediate_stopped(vm: &mut Vm) -> bool {
    get_bridge(vm)
        .map(|bridge| bridge.immediate_stopped)
        .unwrap_or(false)
}

pub(super) fn follow_link(vm: &mut Vm, node: i64) {
    let JsValue::String(href) = read_attribute(vm, node, "href") else { return };
    let wish = match read_attribute(vm, node, "download") {
        JsValue::String(name) => Some(String::from(name)),
        _ => None,
    };
    let Some(bridge) = get_bridge(vm).filter(|_| !href.trim().is_empty()) else { return };
    let download = wish.map(|name| crate::js::Download { data: bridge.media.borrow().blob(&href), name });
    bridge.pending_navigation_requests.push(crate::js::PendingNavigationRequest { url: href.into(), replace: false, download });
}

pub(super) fn queue_click_default_action(vm: &mut Vm, node_id: usize) {
    let tag = read_tag_name(vm, node_id as i64).to_ascii_lowercase();
    if tag == "a" {
        return follow_link(vm, node_id as i64);
    }

    let ty = match read_attribute(vm, node_id as i64, "type") {
        JsValue::String(s) => s.to_ascii_lowercase(),
        _ => String::new(),
    };
    if tag == "input" && ty == "file" {
        if let Some(bridge) = get_bridge(vm) {
            bridge.mutations.push(crate::js::DomMutation::ChooseFiles { node_id });
        }
        return;
    }
    let is_submit = match tag.as_str() {
        "input" => ty.is_empty() || ty == "submit" || ty == "image",
        "button" => ty.is_empty() || ty == "submit",
        _ => false,
    };
    let is_reset = match tag.as_str() {
        "input" | "button" => ty == "reset",
        _ => false,
    };
    if !is_submit && !is_reset {
        return;
    }
    let Some(form_id) = find_form_for_click_default(vm, node_id) else {
        return;
    };
    if is_submit && dialog::script_submit(vm, form_id as i64, Some(node_id as i64), true) {
        return;
    }
    if let Some(bridge) = get_bridge(vm) {
        if is_reset {
            bridge.mutations.push(crate::js::DomMutation::FormReset {
                form_node_id: form_id,
            });
        } else {
            bridge.mutations.push(crate::js::DomMutation::FormSubmit {
                form_node_id: node_id,
            });
        }
    }
}

pub(super) fn find_form_for_click_default(vm: &mut Vm, node_id: usize) -> Option<usize> {
    find_form_owner_id(vm, node_id as i64)
}

pub(super) fn form_owner_element(vm: &mut Vm, node_id: i64) -> JsValue {
    let Some(form_id) = find_form_owner_id(vm, node_id) else {
        return JsValue::Null;
    };
    make_element(vm, form_id as i64)
}

pub(super) fn find_form_owner_id(vm: &mut Vm, node_id: i64) -> Option<usize> {
    if node_id < 0 {
        return None;
    }
    let node_id = node_id as usize;
    if let JsValue::String(form_attr) = read_attribute(vm, node_id as i64, "form") {
        if let Some(bridge) = get_bridge(vm) {
            let dom = bridge.dom();
            for id in 0..dom.nodes.len() {
                if matches!(dom.tag(id), Some(crate::dom::Tag::Form))
                    && dom.attr(id, "id") == Some(form_attr.as_str())
                {
                    return Some(id);
                }
            }
        }
    }
    if let Some(bridge) = get_bridge(vm) {
        let dom = bridge.dom();
        let mut cur = Some(node_id);
        while let Some(id) = cur {
            if matches!(dom.tag(id), Some(crate::dom::Tag::Form)) {
                return Some(id);
            }
            cur = dom.nodes.get(id).and_then(|n| n.parent);
        }
    }
    None
}
