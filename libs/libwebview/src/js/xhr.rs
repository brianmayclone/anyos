//! Native XMLHttpRequest host object.
//!
//! Embedders can run asynchronous requests on bounded network workers.

use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;

use libjs::value::{JsObject, Property};
use libjs::vm::native_fn;
use libjs::JsValue;
use libjs::Vm;

use super::arg_string;
use super::http;

/// Keep the same constructor on the Window and in the global environment.
/// Native instances and upload targets must share their interface methods.
pub(super) fn install(vm: &Vm, window: &mut JsObject, event_proto: Option<Rc<RefCell<JsObject>>>) {
    use super::window::{illegal_constructor, make_native_constructor};
    let target = make_native_constructor(
        vm,
        "XMLHttpRequestEventTarget",
        illegal_constructor,
        event_proto,
    );
    let JsValue::Object(target_proto) = vm.get_property_with_proto(&target, "prototype") else {
        return;
    };
    {
        let mut proto = target_proto.borrow_mut();
        super::event_target::install(&mut proto);
        for name in [
            "loadstart",
            "progress",
            "abort",
            "error",
            "load",
            "timeout",
            "loadend",
        ] {
            proto.set(alloc::format!("on{name}"), JsValue::Null);
        }
    }
    let upload = make_native_constructor(
        vm,
        "XMLHttpRequestUpload",
        illegal_constructor,
        Some(target_proto.clone()),
    );
    let ctor = make_native_constructor(vm, "XMLHttpRequest", xhr_ctor, Some(target_proto));
    if let JsValue::Object(prototype) = vm.get_property_with_proto(&ctor, "prototype") {
        let mut proto = prototype.borrow_mut();
        for (i, name) in ["UNSENT", "OPENED", "HEADERS_RECEIVED", "LOADING", "DONE"]
            .iter()
            .enumerate()
        {
            ctor.set_property((*name).into(), JsValue::Number(i as f64));
            proto.set((*name).into(), JsValue::Number(i as f64));
        }
        proto.set("open".into(), native_fn("open", xhr_open));
        proto.set("send".into(), native_fn("send", xhr_send));
        proto.set("abort".into(), native_fn("abort", xhr_abort));
        proto.set(
            "setRequestHeader".into(),
            native_fn("setRequestHeader", xhr_set_request_header),
        );
        proto.set(
            "getResponseHeader".into(),
            native_fn("getResponseHeader", xhr_get_response_header),
        );
        proto.set(
            "getAllResponseHeaders".into(),
            native_fn("getAllResponseHeaders", xhr_get_all_response_headers),
        );
        proto.set(
            "overrideMimeType".into(),
            native_fn("overrideMimeType", xhr_noop),
        );
        for name in [
            "response",
            "responseText",
            "responseURL",
            "status",
            "statusText",
            "readyState",
            "upload",
        ] {
            let get = native_fn(&alloc::format!("get {name}"), xhr_reflected_get);
            if let JsValue::Function(f) = &get {
                f.borrow_mut().bound_args.push(JsValue::String(name.into()));
            }
            proto
                .properties
                .insert(name.into(), Property::accessor(Some(get), None));
        }
    }
    window.set("XMLHttpRequestEventTarget".into(), target);
    window.set("XMLHttpRequestUpload".into(), upload);
    window.set("XMLHttpRequest".into(), ctor);
}

/// UTF-8 decode drops a leading byte order mark (Encoding Standard, 6).
pub(super) fn without_mark(body: &[u8]) -> &[u8] {
    body.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(body)
}

fn xhr_ctor(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if !vm.is_in_constructor_call() {
        vm.throw_native(vm.make_type_error("XMLHttpRequest requires new"));
        return JsValue::Undefined;
    }
    let mut upload = JsObject::with_tag("XMLHttpRequestUpload");
    let upload_ctor = vm.get_global("XMLHttpRequestUpload");
    if let JsValue::Object(proto) = vm.get_property_with_proto(&upload_ctor, "prototype") {
        upload.prototype = Some(proto);
    }
    let JsValue::Object(instance) = &vm.current_this else {
        return JsValue::Undefined;
    };
    let mut obj = instance.borrow_mut();
    obj.internal_tag = Some("XMLHttpRequest".into());

    // State.
    obj.set(String::from("readyState"), JsValue::Number(0.0));
    obj.set(String::from("status"), JsValue::Number(0.0));
    obj.set(String::from("statusText"), JsValue::String(String::new().into()));
    obj.set(String::from("responseText"), JsValue::String(String::new().into()));
    obj.set(String::from("responseXML"), JsValue::Null);
    obj.set(String::from("responseType"), JsValue::String(String::new().into()));
    obj.set(String::from("response"), JsValue::String(String::new().into()));
    obj.set(String::from("responseURL"), JsValue::String(String::new().into()));
    obj.set(String::from("timeout"), JsValue::Number(0.0));
    obj.set(String::from("withCredentials"), JsValue::Bool(false));
    obj.set(
        String::from("upload"),
        JsValue::Object(Rc::new(RefCell::new(upload))),
    );

    // Internal state.
    obj.set(
        String::from("_method"),
        JsValue::String(String::from("GET").into()),
    );
    obj.set(String::from("_url"), JsValue::String(String::new().into()));
    obj.set(String::from("_async"), JsValue::Bool(true));
    obj.set(String::from("_headers"), JsValue::new_object());
    obj.set(String::from("_sent"), JsValue::Bool(false));

    // Callbacks.
    obj.set(String::from("onreadystatechange"), JsValue::Null);
    JsValue::Undefined
}

// ═══════════════════════════════════════════════════════════
// XHR methods
// ═══════════════════════════════════════════════════════════

fn xhr_open(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    super::xhr_async::cancel(vm);
    let method = arg_string(vm, args, 0);
    let url = arg_string(vm, args, 1);
    let is_async = args.get(2).map(|v| v.to_boolean()).unwrap_or(true);

    set_this_prop(
        vm,
        "_method",
        JsValue::String(if method.is_empty() {
            String::from("GET").into()
        } else {
            method.into()
        }),
    );
    set_this_prop(vm, "_url", JsValue::String(url.into()));
    set_this_prop(vm, "_async", JsValue::Bool(is_async));
    set_this_prop(vm, "_headers", JsValue::new_object());
    set_this_prop(vm, "_responseHeaders", JsValue::new_object());
    set_this_prop(vm, "responseURL", JsValue::String(String::new().into()));
    set_this_prop(vm, "_sent", JsValue::Bool(false));
    set_this_prop(vm, "readyState", JsValue::Number(1.0));
    set_this_prop(vm, "status", JsValue::Number(0.0));
    set_this_prop(vm, "statusText", JsValue::String(String::new().into()));
    set_this_prop(vm, "responseText", JsValue::String(String::new().into()));
    set_this_prop(vm, "response", JsValue::String(String::new().into()));

    fire_event(vm, "readystatechange");
    JsValue::Undefined
}

fn xhr_set_request_header(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0);
    let value = arg_string(vm, args, 1);
    let headers = get_this_prop(vm, "_headers");
    super::fetch::append_header(&headers, name.to_ascii_lowercase(), value);
    JsValue::Undefined
}

fn xhr_send(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    // Check if already sent.
    let sent = get_this_prop(vm, "_sent");
    if sent.to_boolean() {
        return JsValue::Undefined;
    }
    set_this_prop(vm, "_sent", JsValue::Bool(true));

    let method = get_this_prop(vm, "_method").to_js_string();
    let url = get_this_prop(vm, "_url").to_js_string();
    let body = http::Body::from_js(args.first().unwrap_or(&JsValue::Null));

    let headers = get_this_prop(vm, "_headers");
    let include_credentials = get_this_prop(vm, "withCredentials").to_boolean();
    let allow_cache = matches!(&headers, JsValue::Object(h) if h.borrow().properties.is_empty());
    fire_event(vm, "loadstart");
    if !get_this_prop(vm, "_sent").to_boolean() {
        return JsValue::Undefined;
    }
    let queue = if get_this_prop(vm, "_async").to_boolean() {
        super::xhr_async::queue(vm)
    } else {
        None
    };
    let request = http::prepare_request(
        vm,
        http::RequestOptions {
            needs_response_headers: get_this_prop(vm, "responseType").to_js_string() == "blob",
            method,
            url,
            body,
            headers: &headers,
            mode: "cors",
            include_credentials,
            omit_credentials: false,
            allow_cache,
            destination: Default::default(),
            redirect: http::Redirect::Follow,
        },
    );

    if let Some(queue) = queue {
        if !queue.submit(super::xhr_async::Target::Xhr(vm.current_this.clone()), request) {
            return complete(vm, None);
        }
        return JsValue::Undefined;
    }
    complete(vm, request.and_then(http::Prepared::run))
}

pub(super) fn complete_on(vm: &mut Vm, target: JsValue, reply: Option<http::Reply>) -> JsValue {
    let saved = core::mem::replace(&mut vm.current_this, target);
    let result = complete(vm, reply);
    vm.current_this = saved;
    result
}

fn complete(vm: &mut Vm, reply: Option<http::Reply>) -> JsValue {
    if let Some(reply) = reply {
        let response = reply.response;
        let fields = JsValue::new_object();
        for (name, value) in response.headers {
            super::fetch::append_header(&fields, name.to_ascii_lowercase(), value);
        }
        set_this_prop(vm, "_responseHeaders", fields);
        set_this_prop(vm, "status", JsValue::Number(response.status as f64));
        set_this_prop(vm, "statusText", JsValue::String(response.status_text.into()));
        set_this_prop(vm, "responseURL", JsValue::String(reply.url.into()));
        set_this_prop(vm, "readyState", JsValue::Number(2.0));
        fire_event(vm, "readystatechange");
        if get_this_prop(vm, "readyState").to_number() != 2.0 {
            return JsValue::Undefined;
        }
        let payload = match get_this_prop(vm, "responseType").to_js_string().as_str() {
            "arraybuffer" => super::fetch::snapshot_buffer(vm, &response.body),
            "blob" => {
                let mime = get_this_prop(vm, "_responseHeaders").get_property("content-type");
                let typ = match mime {
                    JsValue::String(s) if s.contains('/') => s,
                    _ => "text/xml".into(),
                };
                super::window::make_blob_object(vm, response.body, typ.into())
            }
            _ => {
                let text = JsValue::String(String::from_utf8_lossy(without_mark(&response.body)).into_owned().into());
                set_this_prop(vm, "responseText", text.clone());
                text
            }
        };
        set_this_prop(vm, "response", payload);
        set_this_prop(vm, "readyState", JsValue::Number(3.0));
        fire_event(vm, "readystatechange");
        if get_this_prop(vm, "readyState").to_number() != 3.0 {
            return JsValue::Undefined;
        }
        fire_event(vm, "progress");
        if get_this_prop(vm, "readyState").to_number() != 3.0 {
            return JsValue::Undefined;
        }
    }
    let status = get_this_prop(vm, "status").to_number();
    // readyState = 4 (DONE).
    set_this_prop(vm, "readyState", JsValue::Number(4.0));
    fire_event(vm, "readystatechange");
    if get_this_prop(vm, "readyState").to_number() != 4.0 {
        return JsValue::Undefined;
    }

    if status > 0.0 {
        fire_event(vm, "load");
    } else {
        fire_event(vm, "error");
    }
    fire_event(vm, "loadend");

    JsValue::Undefined
}

fn xhr_abort(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    super::xhr_async::cancel(vm);
    set_this_prop(vm, "readyState", JsValue::Number(0.0));
    set_this_prop(vm, "_sent", JsValue::Bool(false));
    fire_event(vm, "abort");
    JsValue::Undefined
}

fn xhr_get_response_header(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0).to_ascii_lowercase();
    let value = get_this_prop(vm, "_responseHeaders").get_property(&name);
    if value.is_undefined() {
        JsValue::Null
    } else {
        value
    }
}

fn xhr_get_all_response_headers(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let mut text = String::new();
    for (name, value) in super::fetch::header_pairs(&get_this_prop(vm, "_responseHeaders")) {
        text.push_str(&alloc::format!("{name}: {value}\r\n"));
    }
    JsValue::String(text.into())
}

fn xhr_reflected_get(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let key = arg_string(vm, args, 0);
    vm.current_this.get_property(&key)
}

fn xhr_noop(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    JsValue::Undefined
}

// ═══════════════════════════════════════════════════════════
// Helpers
// ═══════════════════════════════════════════════════════════

fn get_this_prop(vm: &Vm, name: &str) -> JsValue {
    if let JsValue::Object(obj) = &vm.current_this {
        return obj.borrow().get(name);
    }
    JsValue::Undefined
}

fn set_this_prop(vm: &Vm, name: &str, val: JsValue) {
    if let JsValue::Object(obj) = &vm.current_this {
        obj.borrow_mut().set(String::from(name), val);
    }
}

fn fire_event(vm: &mut Vm, event: &str) {
    let mut evt = JsObject::new();
    evt.set(String::from("type"), JsValue::String(String::from(event).into()));
    super::event_target::dispatch_event(vm, event, JsValue::Object(Rc::new(RefCell::new(evt))));
}
