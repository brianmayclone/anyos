//! Script elements that scripts insert: when they start and where their source
//! comes from (HTML §4.12.1).

use super::*;

/// An empty script in the document starts when it gets its text.
pub(super) fn prepare_filled_script(vm: &mut Vm, script: &JsValue) {
    if matches!(script, JsValue::Object(object) if object.borrow().properties.contains_key("__freshScript")) {
        let parent = live_parent(vm, script);
        if parent.is_object() {
            prepare_script(vm, &parent, script);
        }
    }
}

/// Let a script start as soon as it is in the document.
pub(in crate::js) fn mark_fresh_script(vm: &mut Vm, script: &JsValue) {
    script.set_hidden_property("__freshScript".into(), JsValue::Bool(true));
    script.set_hidden_property("__forceAsync".into(), JsValue::Bool(true));
    let id = extract_node_id(script);
    if let Some(bridge) = get_bridge(vm) {
        let waiting = &mut bridge.element_wrappers.waiting_scripts;
        if waiting.len() >= MAX_WAITING_SCRIPTS {
            waiting.remove(0);
        }
        waiting.push(id);
    }
}

/// Pages can create scripts and never insert them.
pub(super) const MAX_WAITING_SCRIPTS: usize = 256;

/// Scripts of a template have not started, so their copies run on insertion.
pub(in crate::js) fn mark_template_scripts(vm: &mut Vm, fragment: &JsValue) {
    let mut pending: Vec<i64> = fragment_children(fragment).unwrap_or_default().iter().rev().map(extract_node_id).collect();
    while let Some(id) = pending.pop() {
        if read_tag_name(vm, id).eq_ignore_ascii_case("script") {
            let script = make_element(vm, id);
            mark_fresh_script(vm, &script);
        } else {
            pending.extend(read_all_child_ids(vm, id).into_iter().rev());
        }
    }
}

/// Start the scripts that came into the document inside a larger tree.
pub(super) fn start_waiting_scripts(vm: &mut Vm) {
    let Some(bridge) = get_bridge(vm) else { return };
    if bridge.element_wrappers.waiting_scripts.is_empty() {
        return;
    }
    for id in bridge.element_wrappers.waiting_scripts.clone() {
        let Some(script) = get_bridge(vm).and_then(|b| b.element_wrappers.get(&id).cloned()) else { continue };
        let parent = live_parent(vm, &script);
        if parent.is_object() {
            prepare_script(vm, &parent, &script);
        }
    }
}

/// A script inserted without a source remains eligible until src is set.
/// Reuse the insertion path so a detached or already started script stays inert.
pub(super) fn prepare_connected_script(vm: &mut Vm) {
    let script = vm.current_this.clone();
    if script.get_property("__freshScript").to_boolean() {
        let parent = script.get_property("parentNode");
        prepare_script(vm, &parent, &script);
    }
}

/// Start a script if it is in the document (HTML §4.12.1.1).
/// A connected classic inline script runs before appendChild/insertBefore
/// returns. Its currentScript and exception scope are distinct from those
/// of the script making the insertion.
pub(super) fn prepare_script(vm: &mut Vm, parent: &JsValue, script: &JsValue) {
    if !script.get_property("__freshScript").to_boolean() {
        return;
    }
    let mut ancestor = parent.clone();
    let mut connected = false;
    for _ in 0..128 {
        let id = extract_node_id(&ancestor);
        if id == -9999 {
            break;
        }
        if let Some(index) = get_bridge(vm).and_then(|b| b.resolve_node_id(id)) {
            let Some(bridge) = get_bridge(vm) else {
                break;
            };
            let dom = bridge.dom();
            let mut cursor = Some(index);
            for _ in 0..dom.nodes.len() {
                let Some(i) = cursor else {
                    break;
                };
                if i == 0 {
                    connected = true;
                    break;
                }
                cursor = dom.nodes.get(i).and_then(|node| node.parent);
            }
            break;
        }
        ancestor = shadow_including_parent(vm, &ancestor);
    }
    if !connected {
        return;
    }
    let id = extract_node_id(script);
    if let Some(bridge) = get_bridge(vm) {
        bridge.element_wrappers.waiting_scripts.retain(|&waiting| waiting != id);
    }
    // A connected node can have pending mutations not yet reflected in
    // the committed DOM. Include them when checking the script's policy.
    let attrs = node_attributes(vm, id);
    let attr = |name: &str| {
        attrs.iter().find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| JsValue::String(v.clone().into()))
            .unwrap_or(JsValue::Null)
    };
    let mut kind = script.get_property("__dom_prop_type");
    if kind.is_undefined() {
        kind = attr("type");
    }
    let module = kind.to_js_string().trim_ascii().eq_ignore_ascii_case("module");
    if !module && (!attr("nomodule").is_null() || script.get_property("noModule").to_boolean()) {
        return;
    }
    if let (false, JsValue::String(mime)) = (module, kind) {
        let mime = mime.trim_ascii();
        if !mime.is_empty() && !crate::js::javascript_mime_essence(mime) {
            return;
        }
    }
    let mut source = script.get_property("__dom_prop_src");
    if source.is_undefined() {
        source = attr("src");
    }
    if let JsValue::String(url) = source {
        // An external script is a separate task, never an inline fallback.
        // Capture the source now. Moving the node must not execute it twice.
        let requires_integrity = !attr("integrity").is_null()
            || script.get_property("integrity").to_boolean();
        let credentials = script.get_property("crossOrigin").to_js_string()
            .eq_ignore_ascii_case("use-credentials")
            || attr("crossorigin").to_js_string()
                .eq_ignore_ascii_case("use-credentials");
        script.delete_property("__freshScript");
        if module {
            let url = url.trim();
            if requires_integrity || url.is_empty() {
                crate::js::webapi::modules::fail(vm, script);
            } else {
                let address = crate::js::http::resolve_request_url(vm, url);
                crate::js::webapi::modules::start(vm, script, &address, None);
            }
            return;
        }
        let mut args = if credentials || url.trim().is_empty() {
            Vec::new()
        } else {
            alloc::vec![JsValue::String(url)]
        };
        // document.write: the next script of the page waits for this one.
        if script.get_property("__written").to_boolean() {
            let saved = core::mem::replace(&mut vm.current_this, script.clone());
            load_external_script(vm, &args);
            vm.current_this = saved;
            return;
        }
        // Start fetching at insertion. A slow script must not occupy the
        // document worker while it waits for DNS, TLS or the response body.
        if let Some(queue) = crate::js::xhr_async::queue(vm) {
            let ordered = !script.get_property("__forceAsync").to_boolean() && attr("async").is_null();
            let target = crate::js::xhr_async::Target::Script { script: script.clone(), ordered };
            let request = args.first().and_then(|url| prepare_external_script(vm, script, url));
            if queue.submit(target, request) {
                return;
            }
            // Report saturation asynchronously without retrying on the VM.
            args.clear();
        }
        if let Some(bridge) = get_bridge(vm) {
            let id = bridge.next_timer_id;
            bridge.next_timer_id += 1;
            push_pending_timer(&mut bridge.timers, PendingTimer {
                id,
                callback: native_fn("__external_script", load_external_script),
                this_arg: script.clone(),
                args,
                delay_ms: 0,
                repeat: false,
                elapsed_ms: 0,
                kind: crate::js::TimerKind::Ordinary,
            });
        }
        return;
    }
    let mut text = String::new();
    for key in ["text", "textContent", "innerText", "innerHTML"] {
        if let JsValue::String(source) = script.get_property(&reflected_storage_name(key)) {
            text = source.into();
            break;
        }
    }
    if text.is_empty() {
        for node in read_all_child_ids(vm, id) {
            if read_tag_name(vm, node) == "#text" {
                text.push_str(&read_text_content(vm, node));
            }
        }
    }
    if text.is_empty() {
        return;
    }
    script.delete_property("__freshScript");
    if module {
        let base = crate::js::http::resolve_request_url(vm, "");
        // Every inline module is one of its own, even with the same text.
        let address = alloc::format!("{base}#inline{id}");
        crate::js::webapi::modules::start(vm, script, &address, Some(text));
        return;
    }
    execute_classic_script(vm, script, Prepared::later(&text));
}

/// Where a script element got its text from, empty if it is its own.
pub(in crate::js) fn script_address(vm: &mut Vm, script: &JsValue) -> String {
    match vm.get_property_invoking_getter(script, "src") {
        JsValue::String(address) => address.into(),
        _ => String::new(),
    }
}

pub(super) fn execute_classic_script(vm: &mut Vm, script: &JsValue, source: Prepared) {
    let doc = vm.get_global("document");
    let previous = doc.get_property("currentScript");
    // The document does not tell what happens inside shadow trees.
    let mut root = script.clone();
    for _ in 0..4096 {
        let above = live_parent(vm, &root);
        if !above.is_object() {
            break;
        }
        root = above;
    }
    let shown = if root.get_property("__shadowHost").is_object() { JsValue::Null } else { script.clone() };
    doc.set_property("currentScript".into(), shown);
    let address = script_address(vm, script);
    let outer = libjs::vm::modules::enter_script(vm, &address, source.text());
    let result = libjs::vm::builtins::run_prepared_script(vm, source);
    libjs::vm::modules::leave_script(vm, outer);
    doc.set_property("currentScript".into(), previous);
    if result.is_err() {
        // Without the message, which can hold words of the page.
        anyos_std::println!("[js] inserted script failed");
    }
}

pub(super) fn prepare_external_script(vm: &mut Vm, script: &JsValue, url: &JsValue) -> Option<crate::js::http::Prepared> {
    get_bridge(vm)?.http_get.as_ref()?.request?;
    // Without the attribute a script from elsewhere runs unseen by the page.
    let cors = !reflected_attribute(vm, script, "crossOrigin", "crossorigin").is_null();
    prepare_classic_script(vm, url, cors)
}

/// Fetch a script while the caller waits, as `importScripts` does.
pub(in crate::js) fn fetch_classic_script(vm: &mut Vm, url: &JsValue) -> Option<Prepared> {
    let reply = prepare_classic_script(vm, url, false)?.run()?;
    let response = reply.response;
    ((200..300).contains(&response.status) && runs_as_script(&response.headers))
        .then(|| reply.script.unwrap_or_else(|| Prepared::later(&String::from_utf8_lossy(&response.body))))
}

pub(super) fn prepare_classic_script(vm: &mut Vm, url: &JsValue, cors: bool) -> Option<crate::js::http::Prepared> {
    let headers = JsValue::new_object();
    headers.set_property("Accept".into(), JsValue::String("text/javascript, application/javascript".into()));
    crate::js::http::prepare_request(vm, crate::js::http::RequestOptions {
        needs_response_headers: true,
        method: String::from("GET"),
        url: url.to_js_string(),
        headers: &headers,
        body: Default::default(),
        mode: if cors { "cors" } else { "no-cors" },
        include_credentials: false,
        omit_credentials: true,
        allow_cache: false,
        redirect: crate::js::http::Redirect::Follow,
        destination: crate::js::Destination::Script,
    })
}

/// The content attribute, or what a script stored in the property. Null if
/// neither is set.
pub(super) fn reflected_attribute(vm: &mut Vm, element: &JsValue, property: &str, attribute: &str) -> JsValue {
    let stored = element.get_property(&reflected_storage_name(property));
    if !stored.is_undefined() {
        return stored;
    }
    let own = element.get_property(property);
    if !own.is_undefined() && !own.is_null() && !own.is_function() {
        let text = own.to_js_string();
        if !text.is_empty() {
            return JsValue::String(text.into());
        }
    }
    let saved = core::mem::replace(&mut vm.current_this, element.clone());
    let value = el_get_attribute(vm, &[JsValue::String(attribute.into())]);
    vm.current_this = saved;
    value
}

pub(super) fn load_external_script(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let script = vm.current_this.clone();
    let reply = args.first().and_then(|url| prepare_external_script(vm, &script, url)?.run());
    complete_external_script(vm, script, reply)
}

/// https://fetch.spec.whatwg.org/#should-response-to-request-be-blocked-due-to-mime-type?
/// and the check for `nosniff`. Classic scripts run with any other type.
pub(super) fn runs_as_script(headers: &[(String, String)]) -> bool {
    let field = |name: &str| headers.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str());
    let mime = field("content-type").and_then(|value| value.split(';').next()).unwrap_or("").trim_ascii().to_ascii_lowercase();
    if field("x-content-type-options").is_some_and(|value| {
        value.split(',').next().is_some_and(|first| first.trim().eq_ignore_ascii_case("nosniff"))
    }) {
        return crate::js::javascript_mime_essence(&mime);
    }
    !(["audio/", "image/", "video/"].iter().any(|kind| mime.starts_with(kind)) || mime == "text/csv")
}

/// Keep the indexed parser's execution and event handling, but use the
/// same fetch, MIME and integrity checks as a dynamically inserted script.
pub(in crate::js) fn parser_script(vm: &mut Vm, script: &JsValue, src: &str) -> Option<Prepared> {
    let url = crate::js::http::resolve_request_url(vm, src);
    crate::js::http::serialized_origin(&url)?;
    let reply = prepare_external_script(vm, script, &JsValue::String(url.into()))?.run();
    checked_source(vm, script, reply)
}

fn checked_source(vm: &mut Vm, script: &JsValue, reply: Option<crate::js::http::Reply>) -> Option<Prepared> {
    let integrity = reflected_attribute(vm, script, "integrity", "integrity");
    let integrity = if integrity.is_null() { String::new() } else { integrity.to_js_string() };
    reply.and_then(|reply| {
        let kind = reply.kind;
        let response = reply.response;
        ((200..300).contains(&response.status)
            && runs_as_script(&response.headers)
            && crate::js::webapi::integrity_matches(&integrity, &response.body, kind != "opaque"))
            .then(|| reply.script.unwrap_or_else(|| Prepared::later(&String::from_utf8_lossy(&response.body))))
    })
}

pub(in crate::js) fn complete_external_script(vm: &mut Vm, script: JsValue, reply: Option<crate::js::http::Reply>) -> JsValue {
    let saved = core::mem::replace(&mut vm.current_this, script.clone());
    let source = checked_source(vm, &script, reply);
    let event = if let Some(source) = source {
        execute_classic_script(vm, &script, source);
        "load"
    } else {
        "error"
    };
    vm.current_this = saved;
    script_done(vm, script, event);
    JsValue::Undefined
}

/// Tell the page that a script has run or could not be loaded.
pub(in crate::js) fn script_done(vm: &mut Vm, script: JsValue, event: &str) {
    let saved = vm.current_this.clone();
    let id = crate::js::event_listener_node_key(extract_node_id(&script));
    let evt = crate::js::build_event_object(vm, event, &crate::js::EventData::None, script.clone(), false, false);
    vm.current_this = script;
    dispatch_synthetic_event(vm, id, event, Some(evt));
    vm.current_this = saved;
}
