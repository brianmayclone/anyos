//! Native fetch() API + Headers constructor.

use alloc::rc::Rc;
use alloc::string::String;
use core::cell::RefCell;

use libjs::value::JsObject;
use libjs::vm::{native_ctor_fn, native_fn, native_promise};
use libjs::JsValue;
use libjs::Vm;

pub(super) mod progress;
use super::arg_string;
use super::http;
use super::window::readable;

/// Request instances expose a URL string. Other inputs (including URL
/// objects) use Web IDL string conversion, which calls the JS stringifier.
fn input_url(vm: &mut Vm, input: &JsValue) -> String {
    if let JsValue::String(url) = input.get_property("url") {
        return url.into();
    }
    vm.to_primitive_for_op(input.clone(), "string").to_js_string()
}

/// Surf queues transport work and settles the native promise on the
/// document loop. Embedders without a worker use direct transport.
pub fn native_fetch(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let input = args.get(0).cloned().unwrap_or(JsValue::Undefined);
    let url = input_url(vm, &input);
    let options = args.get(1).cloned().unwrap_or(JsValue::Undefined);

    let method = if let JsValue::Object(_) = &options {
        let m = options.get_property("method").to_js_string();
        if m.is_empty() || m == "undefined" {
            request_property_string(&input, "method", "GET")
        } else {
            m
        }
    } else if let JsValue::Object(_) = &input {
        request_property_string(&input, "method", "GET")
    } else {
        String::from("GET")
    };

    let Some((referrer, policy, credentials)) = request_context(vm, &input, &options) else {
        // Fetch rejects its promise on RequestInit conversion errors. The
        // standalone Request constructor still throws synchronously.
        let error = vm.pending_exception.take()
            .unwrap_or_else(|| vm.make_type_error("Invalid RequestInit"));
        return native_promise::promise_reject(vm, &[error]);
    };
    let raw = request_body_value(&input, &options);
    if !raw.is_nullish() && (method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD")) {
        let err = vm.make_type_error("GET or HEAD request cannot have a body");
        return native_promise::promise_reject(vm, &[err]);
    }
    if let Some(stream) = live_body(&input, &raw) {
        return fetch_stream(vm, stream, input, options);
    }
    if !transfer_body(&input, &options, true) {
        let err = vm.make_type_error("Request body is locked or already used");
        return native_promise::promise_reject(vm, &[err]);
    }
    let signal = request_signal(&input, &options);
    if signal.get_property("aborted").to_boolean() {
        return native_promise::promise_reject(vm, &[signal.get_property("reason")]);
    }
    let body = http::Body::from_js(&raw);
    let mut headers = options.get_property("headers");
    if headers.is_undefined() {
        headers = input.get_property("headers");
    }
    let option = |key, fallback| {
        request_property_string(
            &options,
            key,
            &request_property_string(&input, key, fallback),
        )
    };
    let mode = option("mode", "cors");
    let mut request = http::prepare_request(
        vm,
        http::RequestOptions {
            needs_response_headers: false,
            method,
            url,
            body,
            headers: &headers,
            mode: &mode,
            include_credentials: credentials == "include",
            omit_credentials: credentials == "omit",
            allow_cache: headers.is_undefined() && option("cache", "default") == "default",
            destination: Default::default(),
            redirect: if option("redirect", "follow") == "follow" { http::Redirect::Follow } else { http::Redirect::Error },
        },
    );
    if let Some(http::Prepared::Full { request, .. }) = &mut request {
        super::referrer::apply_options(vm, &mut request.referrer, &referrer, &policy);
    }
    if let Some(queue) = super::xhr_async::queue(vm) {
        let promise = native_promise::make_pending_promise(vm);
        let target = super::xhr_async::Target::Fetch { promise: promise.clone(), signal, delivery: Default::default() };
        if !queue.submit(target, request) {
            return complete(vm, promise, None);
        }
        return promise;
    }
    match response(vm, request.and_then(http::Prepared::run)) {
        Ok(value) => native_promise::promise_resolve(vm, &[value]),
        Err(err) => native_promise::promise_reject(vm, &[err]),
    }
}

/// The stream of the page that supplies a request's body.
fn live_body(input: &JsValue, raw: &JsValue) -> Option<JsValue> {
    if readable::is_stream(raw) {
        return Some(raw.clone());
    }
    (raw.is_nullish() && input.get_property(LIVE).to_boolean()).then(|| input.get_property(STREAM))
}

/// The transport sends whole bodies, so collect the stream first.
fn fetch_stream(vm: &mut Vm, stream: JsValue, input: JsValue, options: JsValue) -> JsValue {
    if readable::locked(&stream) || readable::disturbed(&stream) {
        let error = vm.make_type_error("Request body is locked or already used");
        return native_promise::promise_reject(vm, &[error]);
    }
    // The page's options with another body.
    let init = JsValue::new_object();
    if let (JsValue::Object(init), JsValue::Object(options)) = (&init, options) {
        init.borrow_mut().prototype = Some(options);
    }
    let send = native_fn("sendBody", |vm, args| {
        let [input, init, bytes] = args else { return JsValue::Undefined };
        init.set_property("body".into(), bytes.clone());
        native_fetch(vm, &[input.clone(), init.clone()])
    });
    if let JsValue::Function(f) = &send {
        f.borrow_mut().bound_args.extend([input, init]);
    }
    let drain = stream_helper(vm, "__streamDrain");
    let data = vm.call_value(&drain, &[stream], JsValue::Undefined);
    let receiver = core::mem::replace(&mut vm.current_this, data);
    let result = native_promise::promise_then(vm, &[send]);
    vm.current_this = receiver;
    result
}

pub(super) fn complete(vm: &mut Vm, promise: JsValue, reply: Option<http::Reply>) -> JsValue {
    let result = response(vm, reply);
    native_promise::settle_host_promise(vm, &promise, result);
    promise
}

fn response(vm: &mut Vm, reply: Option<http::Reply>) -> Result<JsValue, JsValue> {
    let reply = reply.ok_or_else(|| vm.make_type_error("Network request failed"))?;
    // HTTP errors such as 404 have valid responses. Network and CORS errors
    // above reject. Opaque responses resolve, exposing neither status nor body.
    let bytes = (!matches!(reply.response.status, 0 | 101 | 103 | 204 | 205 | 304))
        .then_some(reply.response.body.as_slice());
    let response = make_response(
        vm, reply.response.status as f64, &reply.response.status_text, &reply.url, bytes,
    );
    response.set_property("type".into(), JsValue::String(reply.kind.into()));
    response.set_property("redirected".into(), JsValue::Bool(reply.redirected));
    let headers = JsValue::new_object();
    for (name, value) in reply.response.headers {
        append_header(&headers, name.to_ascii_lowercase(), value);
    }
    response.set_property("headers".into(), native_headers_ctor(vm, &[headers]));
    Ok(response)
}

// RequestInit dictionaries may define these options via inherited getters.
// If conversion throws, do not transfer the body or enqueue a network request.
fn request_context(vm: &mut Vm, input: &JsValue, init: &JsValue) -> Option<(String, String, String)> {
    let mut read = |key: &str, fallback: &str| {
        for obj in [init, input] {
            if !matches!(obj, JsValue::Object(_)) {
                continue;
            }
            let value = vm.get_property_invoking_getter(obj, key);
            if vm.pending_exception.is_some() {
                return None;
            }
            if !value.is_undefined() {
                let text = vm.to_primitive_for_op(value, "string").to_js_string();
                return vm.pending_exception.is_none().then_some(text);
            }
        }
        Some(String::from(fallback))
    };
    let credentials = read("credentials", "same-origin")?;
    if !matches!(credentials.as_str(), "omit" | "same-origin" | "include") {
        vm.throw_native(vm.make_type_error("Invalid credentials mode"));
        return None;
    }
    Some((read("referrer", "about:client")?, read("referrerPolicy", "")?, credentials))
}

fn request_property_string(obj: &JsValue, key: &str, default: &str) -> String {
    if !matches!(obj, JsValue::Object(_)) {
        return String::from(default);
    }
    let v = obj.get_property(key);
    if v.is_undefined() || v.is_null() {
        String::from(default)
    } else {
        v.to_js_string()
    }
}

/// Create the `Headers` constructor function.
pub fn make_headers_constructor() -> JsValue {
    native_ctor_fn("Headers", native_headers_ctor)
}

fn install_body_accessors(proto: &mut JsObject) {
    proto.properties.insert("body".into(), libjs::value::Property::accessor(
        Some(native_fn("get body", |vm, _| vm.current_this.get_property(STREAM))), None,
    ));
    proto.properties.insert("bodyUsed".into(), libjs::value::Property::accessor(
        Some(native_fn("get bodyUsed", |vm, _| {
            JsValue::Bool(readable::disturbed(&vm.current_this.get_property(STREAM)))
        })), None,
    ));
}

fn transfer_body(input: &JsValue, init: &JsValue, consume: bool) -> bool {
    if !init.get_property("body").is_nullish() {
        return true;
    }
    let stream = input.get_property(STREAM);
    if stream.is_nullish() {
        return true;
    }
    if readable::locked(&stream) || readable::disturbed(&stream) {
        return false;
    }
    if consume {
        readable::consume(&stream);
    }
    true
}

/// Create the `Request` constructor function.
pub fn make_request_constructor() -> JsValue {
    let ctor = native_ctor_fn("Request", native_request_ctor);
    if let JsValue::Function(func) = &ctor {
        let proto_obj = func.borrow().prototype.clone();
        if let Some(proto_obj) = proto_obj {
            let mut proto = proto_obj.borrow_mut();
            // AbortController polyfills and feature probes check this exact own
            // property before deciding whether they need to wrap window.fetch.
            proto.set(String::from("signal"), JsValue::Null);
            install_body_accessors(&mut proto);
            proto.set("blob".into(), native_fn("blob", body_blob));
            proto.set("formData".into(), native_fn("formData", body_form_data));
        }
    }
    if let JsValue::Function(func) = &ctor {
        if let Some(proto_obj) = func.borrow().prototype.clone() {
            let mut proto = proto_obj.borrow_mut();
            proto.set(String::from("clone"), native_fn("clone", request_clone));
            proto.set(String::from("text"), native_fn("text", resp_text));
            proto.set(
                String::from("arrayBuffer"),
                native_fn("arrayBuffer", body_array_buffer),
            );
            proto.set(
                String::from("bytes"),
                native_fn("bytes", body_bytes),
            );
            proto.set(String::from("json"), native_fn("json", resp_json));
        }
    }
    ctor
}

fn request_instance_prototype(vm: &mut Vm) -> Option<Rc<RefCell<JsObject>>> {
    match vm.get_global("Request") {
        JsValue::Function(func) => func.borrow().prototype.clone(),
        _ => None,
    }
}

fn set_request_instance_prototype(vm: &mut Vm, obj: &mut JsObject) {
    if let Some(proto) = request_instance_prototype(vm) {
        obj.prototype = Some(proto);
    }
}

/// Slot for the address of a response.
const ADDRESS: &str = "\0url";

/// Create the `Response` constructor function, including common static helpers.
pub fn make_response_constructor() -> JsValue {
    let ctor = native_ctor_fn("Response", native_response_ctor);
    if let JsValue::Function(f) = &ctor {
        if let Some(proto) = f.borrow().prototype.as_ref() {
            let mut proto = proto.borrow_mut();
            install_body_accessors(&mut proto);
            let get = libjs::vm::accessor_fn("url", false, |vm, _| vm.current_this.get_property(ADDRESS));
            proto.properties.insert("url".into(), libjs::value::Property::accessor(Some(get), None));
        }
    }
    ctor.set_property(
        String::from("json"),
        native_fn("json", response_static_json),
    );
    ctor.set_property(
        String::from("error"),
        native_fn("error", response_static_error),
    );
    ctor.set_property(
        String::from("redirect"),
        native_fn("redirect", response_static_redirect),
    );
    ctor
}

fn request_body_value(input: &JsValue, init: &JsValue) -> JsValue {
    let value = init.get_property("body");
    if value.is_nullish() {
        input.get_property("__body")
    } else {
        value
    }
}

pub(super) fn snapshot_buffer(vm: &mut Vm, bytes: &[u8]) -> JsValue {
    use libjs::vm::native_typed_array::{create_arraybuffer, get_buffer};
    let buffer = create_arraybuffer(vm, bytes.len());
    if let Some(data) = get_buffer(&buffer) {
        data.borrow_mut().copy_from_slice(bytes);
    }
    buffer
}

/// `new Request(input, init)`.
pub fn native_request_ctor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let input = args.first().cloned().unwrap_or(JsValue::Undefined);
    let init = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    make_request(vm, &input, &init, true)
}

fn make_request(vm: &mut Vm, input: &JsValue, init: &JsValue, transfer: bool) -> JsValue {
    let reference = input_url(vm, input);
    let Some((referrer, policy, credentials)) = request_context(vm, input, init) else {
        return JsValue::Undefined;
    };
    let base_url = http::resolve_request_url(vm, &reference);
    let init_method = request_property_string(init, "method", "");
    let method = if init_method.is_empty() {
        request_property_string(input, "method", "GET")
    } else {
        init_method
    };
    let mut headers_init = init.get_property("headers");
    if headers_init.is_undefined() {
        headers_init = input.get_property("headers");
    }
    let headers = native_headers_ctor(vm, &[headers_init]);
    let raw = request_body_value(input, init);
    let live = live_body(input, &raw);
    if (live.is_some() || !raw.is_nullish()) && (method.eq_ignore_ascii_case("GET") || method.eq_ignore_ascii_case("HEAD")) {
        vm.throw_native(vm.make_type_error("GET or HEAD request cannot have a body"));
        return JsValue::Undefined;
    }
    if readable::is_stream(&raw) {
        let duplex = vm.get_property_invoking_getter(init, "duplex");
        if duplex.to_js_string() != "half" || readable::locked(&raw) || readable::disturbed(&raw) {
            vm.throw_native(vm.make_type_error("A stream as request body must be unused and needs duplex: 'half'"));
            return JsValue::Undefined;
        }
    }
    if !transfer_body(input, init, transfer && live.is_none()) {
        vm.throw_native(vm.make_type_error("Request body is locked or already used"));
        return JsValue::Undefined;
    }
    let body = if raw.is_nullish() || live.is_some() {
        JsValue::Null
    } else {
        let body = http::Body::from_js(&raw);
        let fields = headers.get_property("_headers");
        if let Some(mime) = body
            .content_type
            .filter(|_| fields.get_property("content-type").is_undefined())
        {
            append_header(&fields, "content-type".into(), mime);
        }
        snapshot_buffer(vm, &body.bytes)
    };
    let option =
        |key, fallback| request_option(init, key, &request_property_string(input, key, fallback));

    let mut obj = JsObject::new();
    obj.set(String::from("method"), JsValue::String(method.into()));
    obj.set(String::from("url"), JsValue::String(base_url.into()));
    let stream = if let Some(stream) = live {
        obj.set_hidden(LIVE.into(), JsValue::Bool(true));
        if transfer { stream } else { split_body(vm, input, &stream) }
    } else if body.is_nullish() {
        JsValue::Null
    } else {
        readable::response_stream(vm, &body)
    };
    obj.set_hidden(STREAM.into(), stream);
    obj.set_hidden("__body".into(), body);

    obj.set(String::from("cache"), option("cache", "default"));
    obj.set(
        String::from("credentials"),
        JsValue::String(credentials.into()),
    );
    obj.set(String::from("destination"), JsValue::String(String::new().into()));
    obj.set(String::from("integrity"), option("integrity", ""));
    obj.set(String::from("keepalive"), JsValue::Bool(false));
    obj.set(String::from("mode"), option("mode", "cors"));
    obj.set(String::from("redirect"), option("redirect", "follow"));
    obj.set(String::from("referrer"), JsValue::String(referrer.into()));
    obj.set(String::from("referrerPolicy"), JsValue::String(policy.into()));
    let source = request_signal(input, init);
    let sources = if source.is_nullish() { &[][..] } else { core::slice::from_ref(&source) };
    let signal = super::window::abort::dependent(vm, sources);
    obj.properties.insert("signal".into(), libjs::value::Property::readonly(signal));
    obj.set(String::from("headers"), headers);
    set_request_instance_prototype(vm, &mut obj);
    obj.set(String::from("clone"), native_fn("clone", request_clone));
    obj.set(String::from("text"), native_fn("text", resp_text));
    obj.set(
        String::from("arrayBuffer"),
        native_fn("arrayBuffer", body_array_buffer),
    );
    obj.set(
        String::from("bytes"),
        native_fn("bytes", body_bytes),
    );
    obj.set(String::from("json"), native_fn("json", resp_json));

    JsValue::Object(Rc::new(RefCell::new(obj)))
}

fn request_option(init: &JsValue, key: &str, default: &str) -> JsValue {
    if matches!(init, JsValue::Object(_)) {
        let v = init.get_property(key);
        if !v.is_undefined() && !v.is_null() {
            return JsValue::String(v.to_js_string().into());
        }
    }
    JsValue::String(String::from(default).into())
}

fn request_signal(input: &JsValue, init: &JsValue) -> JsValue {
    if matches!(init, JsValue::Object(_)) {
        let v = init.get_property("signal");
        if !v.is_undefined() {
            return v;
        }
    }
    input.get_property("signal")
}

fn request_clone(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    make_request(vm, &vm.current_this.clone(), &JsValue::Undefined, false)
}

/// Set on a body that is a stream of the page.
const LIVE: &str = "\0liveBody";

/// Take the body for a method that needs all of it. Err is the finished
/// result of that method: a rejection, or the promise of a stream's data.
fn consume_response(vm: &mut Vm, convert: fn(&mut Vm, &[JsValue]) -> JsValue) -> Result<(), JsValue> {
    let source = vm.current_this.clone();
    let stream = source.get_property(STREAM);
    if !stream.is_nullish() {
        if readable::locked(&stream) || readable::disturbed(&stream) {
            let err = vm.make_type_error("Response body is locked or already used");
            return Err(native_promise::promise_reject(vm, &[err]));
        }
        if source.get_property(LIVE).to_boolean() {
            let drain = stream_helper(vm, "__streamDrain");
            let data = vm.call_value(&drain, &[stream], JsValue::Undefined);
            let step = native_fn("convertBody", |vm, args| {
                let [convert, headers, bytes] = args else { return JsValue::Undefined };
                let body = JsValue::new_object();
                body.set_hidden_property("__body".into(), bytes.clone());
                body.set_property("headers".into(), headers.clone());
                vm.call_value(convert, &[], body)
            });
            if let JsValue::Function(f) = &step {
                f.borrow_mut().bound_args.extend([native_fn("convert", convert), source.get_property("headers")]);
            }
            vm.current_this = data;
            let result = native_promise::promise_then(vm, &[step]);
            vm.current_this = source;
            return Err(result);
        }
        readable::consume(&stream);
        if let Some(error) = readable::response_error(&stream) {
            return Err(native_promise::promise_reject(vm, &[error]));
        }
    }
    Ok(())
}

/// A function of `webapi/streams.js`.
fn stream_helper(vm: &mut Vm, name: &str) -> JsValue {
    let window = vm.get_global("window");
    vm.get_property_invoking_getter(&window, name)
}

/// Give `owner` one branch of its body and return the other.
fn split_body(vm: &mut Vm, owner: &JsValue, stream: &JsValue) -> JsValue {
    let tee = stream_helper(vm, "__streamTee");
    let JsValue::Array(pair) = vm.call_value(&tee, &[stream.clone()], JsValue::Undefined) else {
        return JsValue::Null;
    };
    let pair = pair.borrow();
    owner.set_hidden_property(STREAM.into(), pair.get(0));
    pair.get(1)
}

fn body_blob(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Err(rejected) = consume_response(vm, body_blob) {
        return rejected;
    }
    if let Some(pending) = progress::wait(vm, |vm, args| progress::invoke(vm, args, body_blob)) {
        return pending;
    }
    let bytes = http::Body::from_js(&vm.current_this.get_property("__body")).bytes;
    let mime = vm.current_this.get_property("headers").get_property("_headers").get_property("content-type");
    let typ = match mime {
        JsValue::String(s) if s.contains('/') => s,
        _ => String::new().into(),
    };
    let blob = super::window::make_blob_object(vm, bytes, typ.into());
    wrap_promise_resolve(vm, blob)
}

fn body_form_data(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Err(rejected) = consume_response(vm, body_form_data) {
        return rejected;
    }
    if let Some(pending) = progress::wait(vm, |vm, args| progress::invoke(vm, args, body_form_data)) {
        return pending;
    }
    let bytes = http::Body::from_js(&vm.current_this.get_property("__body")).bytes;
    let mime = vm.current_this.get_property("headers").get_property("_headers").get_property("content-type");
    match super::form_data::parse(vm, &bytes, &mime.to_js_string()) {
        Some(form) => wrap_promise_resolve(vm, form),
        None => {
            let error = vm.make_type_error("The body is not a form");
            native_promise::promise_reject(vm, &[error])
        }
    }
}

fn body_array_buffer(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Err(rejected) = consume_response(vm, body_array_buffer) {
        return rejected;
    }
    if let Some(pending) = progress::wait(vm, |vm, args| progress::invoke(vm, args, body_array_buffer)) {
        return pending;
    }
    let bytes = http::Body::from_js(&vm.current_this.get_property("__body")).bytes;
    let buffer = snapshot_buffer(vm, &bytes);
    wrap_promise_resolve(vm, buffer)
}

fn body_bytes(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Err(rejected) = consume_response(vm, body_bytes) {
        return rejected;
    }
    if let Some(pending) = progress::wait(vm, |vm, args| progress::invoke(vm, args, body_bytes)) {
        return pending;
    }
    let bytes = http::Body::from_js(&vm.current_this.get_property("__body")).bytes;
    let buffer = snapshot_buffer(vm, &bytes);
    let bytes = libjs::vm::native_typed_array::ctor_uint8array(vm, &[buffer]);
    wrap_promise_resolve(vm, bytes)
}

/// `new Response(body, init)`.
pub fn native_response_ctor(_vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let body = args.get(0).cloned().unwrap_or(JsValue::Null);
    let init = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let status = if let JsValue::Object(_) = &init {
        let s = init.get_property("status");
        if s.is_undefined() || s.is_null() {
            200.0
        } else {
            s.to_number()
        }
    } else {
        200.0
    };
    let status_text = request_property_string(&init, "statusText", "");
    let live = readable::is_stream(&body);
    if live && (readable::locked(&body) || readable::disturbed(&body)) {
        _vm.throw_native(_vm.make_type_error("Response body is locked or already used"));
        return JsValue::Undefined;
    }
    let snapshot = (!body.is_nullish() && !live).then(|| http::Body::from_js(&body));
    let bytes = snapshot.as_ref().map(|b| b.bytes.as_slice());
    let resp = make_response(_vm, status, &status_text, "", bytes.as_deref());
    resp.set_property("type".into(), JsValue::String(String::from("default").into()));
    if live {
        resp.set_hidden_property(STREAM.into(), body);
        resp.set_hidden_property(LIVE.into(), JsValue::Bool(true));
    }
    let headers_init = if let JsValue::Object(_) = &init {
        init.get_property("headers")
    } else {
        JsValue::Undefined
    };
    let headers = native_headers_ctor(_vm, &[headers_init]);
    let fields = headers.get_property("_headers");
    if let Some(mime) = snapshot.and_then(|body| body.content_type)
        .filter(|_| fields.get_property("content-type").is_undefined())
    {
        append_header(&fields, "content-type".into(), mime);
    }
    resp.set_property("headers".into(), headers);
    resp
}

fn response_static_json(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let value = args.first().cloned().unwrap_or(JsValue::Undefined);
    let text = libjs::vm::native_json::json_stringify(vm, &[value]);
    if vm.pending_exception.is_some() {
        return JsValue::Undefined;
    }
    if text.is_undefined() {
        vm.throw_native(vm.make_type_error("The value has no JSON form"));
        return JsValue::Undefined;
    }
    let init = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let typed = header_pairs(&init.get_property("headers")).iter().any(|(name, _)| name == "content-type");
    let response = native_response_ctor(vm, &[text, init]);
    if !typed {
        let fields = response.get_property("headers").get_property("_headers");
        fields.set_property("content-type".into(), JsValue::String(String::from("application/json").into()));
    }
    response
}

fn response_static_error(_vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let resp = make_response(_vm, 0.0, "", "", None);
    resp.set_property(String::from("type"), JsValue::String(String::from("error").into()));
    resp
}

fn response_static_redirect(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let url = arg_string(vm, args, 0);
    let status = args.get(1).map(|v| v.to_number()).unwrap_or(302.0);
    let resp = make_response(vm, status, "", &url, None);
    resp.set_property(String::from("redirected"), JsValue::Bool(true));
    resp
}

const STREAM: &str = "\0responseStream";

fn make_response(vm: &mut Vm, status: f64, status_text: &str, url: &str, body: Option<&[u8]>) -> JsValue {
    let mut obj = JsObject::new();
    obj.set(
        String::from("ok"),
        JsValue::Bool(status >= 200.0 && status < 300.0),
    );
    obj.set(String::from("status"), JsValue::Number(status));
    obj.set(
        String::from("statusText"),
        JsValue::String(String::from(status_text).into()),
    );
    obj.set_hidden(ADDRESS.into(), JsValue::String(String::from(url).into()));
    obj.set(String::from("redirected"), JsValue::Bool(false));
    obj.set(String::from("type"), JsValue::String(String::from("basic").into()));
    if let JsValue::Function(ctor) = vm.get_global("Response") {
        obj.prototype = ctor.borrow().prototype.clone();
    }
    let (buffer, stream) = if let Some(bytes) = body {
        let buffer = snapshot_buffer(vm, bytes);
        let stream = readable::response_stream(vm, &buffer);
        (buffer, stream)
    } else {
        (JsValue::Null, JsValue::Null)
    };
    obj.set_hidden("__body".into(), buffer);
    obj.set_hidden(STREAM.into(), stream);

    // Headers sub-object.
    let headers = JsValue::new_object();
    headers.set_property(String::from("get"), native_fn("get", |_, _| JsValue::Null));
    headers.set_property(
        String::from("has"),
        native_fn("has", |_, _| JsValue::Bool(false)),
    );
    headers.set_property(
        String::from("forEach"),
        native_fn("forEach", |_, _| JsValue::Undefined),
    );
    obj.set(String::from("headers"), headers);

    // Body methods — return the stored __body wrapped in Promise.resolve.
    obj.set(String::from("text"), native_fn("text", resp_text));
    obj.set(String::from("json"), native_fn("json", resp_json));
    obj.set(String::from("blob"), native_fn("blob", body_blob));
    obj.set(
        String::from("arrayBuffer"),
        native_fn("arrayBuffer", body_array_buffer),
    );
    obj.set(
        String::from("bytes"),
        native_fn("bytes", body_bytes),
    );
    obj.set("formData".into(), native_fn("formData", body_form_data));
    obj.set(String::from("clone"), native_fn("clone", resp_clone));

    JsValue::Object(Rc::new(RefCell::new(obj)))
}

fn body_text(vm: &Vm) -> String {
    let raw = vm.current_this.get_property("__body");
    if let Some(buf) = libjs::vm::native_typed_array::get_buffer(&raw) {
        String::from_utf8_lossy(super::xhr::without_mark(&buf.borrow())).into_owned()
    } else if raw.is_nullish() {
        String::new()
    } else {
        raw.to_js_string()
    }
}

fn resp_text(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Err(rejected) = consume_response(vm, resp_text) {
        return rejected;
    }
    if let Some(pending) = progress::wait(vm, |vm, args| progress::invoke(vm, args, resp_text)) {
        return pending;
    }
    wrap_promise_resolve(vm, JsValue::String(body_text(vm).into()))
}

fn resp_json(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    if let Err(rejected) = consume_response(vm, resp_json) {
        return rejected;
    }
    if let Some(pending) = progress::wait(vm, |vm, args| progress::invoke(vm, args, resp_json)) {
        return pending;
    }
    let body_str = body_text(vm);
    // The page may have replaced JSON.parse; the standard asks for our own.
    let parsed = libjs::vm::native_json::json_parse(vm, &[JsValue::String(body_str.into())]);
    if let Some(error) = vm.pending_exception.take() {
        return native_promise::promise_reject(vm, &[error]);
    }
    wrap_promise_resolve(vm, parsed)
}

fn resp_clone(vm: &mut Vm, _args: &[JsValue]) -> JsValue {
    let source = vm.current_this.clone();
    let stream = source.get_property(STREAM);
    if readable::locked(&stream) || readable::disturbed(&stream) {
        vm.throw_native(vm.make_type_error("Cannot clone a locked or used response"));
        return JsValue::Undefined;
    }
    let buffer = libjs::vm::native_typed_array::get_buffer(&source.get_property("__body"));
    let data = buffer.as_ref().map(|b| b.borrow());
    let clone = make_response(
        vm,
        source.get_property("status").to_number(),
        &source.get_property("statusText").to_js_string(),
        &source.get_property(ADDRESS).to_js_string(),
        data.as_ref().map(|bytes| bytes.as_slice()),
    );
    for key in ["type", "redirected"] {
        clone.set_property(key.into(), source.get_property(key));
    }
    if source.get_property(LIVE).to_boolean() {
        let copy = split_body(vm, &source, &stream);
        clone.set_hidden_property(STREAM.into(), copy);
        clone.set_hidden_property(LIVE.into(), JsValue::Bool(true));
    } else if let Some(delivery) = super::xhr_async::queue(vm).and_then(|q| q.delivery(&source)) {
        if !delivery.add_clone(vm, &source, &clone) {
            vm.throw_native(vm.make_type_error("Too many concurrent response clones"));
            return JsValue::Undefined;
        }
    } else if let Some(error) = readable::response_error(&stream) {
        let failed = readable::open_response(vm);
        readable::close_response(vm, &failed, Some(error));
        clone.set_hidden_property(STREAM.into(), failed);
    }
    let headers = native_headers_ctor(vm, &[source.get_property("headers")]);
    clone.set_property("headers".into(), headers);
    clone
}

fn wrap_promise_resolve(vm: &mut Vm, val: JsValue) -> JsValue {
    native_promise::promise_resolve(vm, &[val])
}

pub(super) fn header_pairs(init: &JsValue) -> alloc::vec::Vec<(String, String)> {
    let mut pairs = alloc::vec::Vec::new();
    match init {
        JsValue::Object(_) => {
            let data = init.get_property("_headers");
            let headers = if matches!(data, JsValue::Object(_)) {
                &data
            } else {
                init
            };
            if let JsValue::Object(headers) = headers {
                for (name, prop) in &headers.borrow().properties {
                    if prop.enumerable {
                        pairs.push((name.to_ascii_lowercase(), prop.value.to_js_string()));
                    }
                }
            }
        }
        JsValue::Array(list) => {
            for pair in list.borrow().to_dense_vec() {
                if let JsValue::Array(items) = pair {
                    let items = items.borrow();
                    pairs.push((
                        items.get(0).to_js_string().to_ascii_lowercase(),
                        items.get(1).to_js_string(),
                    ));
                }
            }
        }
        _ => {}
    }
    pairs
}

pub(super) fn append_header(data: &JsValue, name: String, value: String) {
    let existing = data.get_property(&name);
    let value = if existing.is_undefined() {
        value
    } else {
        alloc::format!("{}, {}", existing.to_js_string(), value)
    };
    data.set_property(name, JsValue::String(value.into()));
}

/// `new Headers(init)` constructor.
pub fn native_headers_ctor(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let headers = JsValue::new_object();
    let data = JsValue::new_object();
    if let Some(init) = args.first() {
        for (name, value) in header_pairs(init) {
            append_header(&data, name, value);
        }
    }
    headers.set_hidden_property("_headers".into(), data);
    let Some(methods) = super::shared_methods(vm, &headers, "Headers", "append") else { return headers };

    methods.set_hidden_property(String::from("get"), native_fn("get", headers_get));
    methods.set_hidden_property(String::from("set"), native_fn("set", headers_set));
    methods.set_hidden_property(String::from("has"), native_fn("has", headers_has));
    methods.set_hidden_property(
        String::from("append"),
        native_fn("append", |vm, args| {
            append_header(
                &get_headers_data(vm),
                arg_string(vm, args, 0).to_ascii_lowercase(),
                arg_string(vm, args, 1),
            );
            JsValue::Undefined
        }),
    );
    methods.set_hidden_property(String::from("delete"), native_fn("delete", headers_delete));
    methods.set_hidden_property("forEach".into(), native_fn("forEach", |vm, args| {
        let callback = args.first().cloned().unwrap_or(JsValue::Undefined);
        let headers = vm.current_this.clone();
        super::each_pair(vm, super::text_values(sorted_headers(&headers)), &callback, args.get(1), &headers)
    }));
    super::install_pair_iterators(&methods,
        |vm, _| super::pair_iterator(vm, sorted_headers, true, true),
        |vm, _| super::pair_iterator(vm, sorted_headers, true, false),
        |vm, _| super::pair_iterator(vm, sorted_headers, false, true));
    headers
}

/// Headers are listed by name.
fn sorted_headers(headers: &JsValue) -> alloc::vec::Vec<(String, String)> {
    let mut pairs = header_pairs(headers);
    pairs.sort();
    pairs
}

fn get_headers_data(vm: &Vm) -> JsValue {
    if let JsValue::Object(obj) = &vm.current_this {
        return obj.borrow().get("_headers");
    }
    JsValue::new_object()
}

fn headers_get(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0).to_ascii_lowercase();
    let data = get_headers_data(vm);
    let val = data.get_property(&name);
    if matches!(val, JsValue::Undefined) {
        JsValue::Null
    } else {
        val
    }
}

fn headers_set(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0).to_ascii_lowercase();
    let value = args.get(1).cloned().unwrap_or(JsValue::Undefined);
    let data = get_headers_data(vm);
    data.set_property(name, value);
    JsValue::Undefined
}

fn headers_has(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0).to_ascii_lowercase();
    let data = get_headers_data(vm);
    let val = data.get_property(&name);
    JsValue::Bool(!matches!(val, JsValue::Undefined))
}

fn headers_delete(vm: &mut Vm, args: &[JsValue]) -> JsValue {
    let name = arg_string(vm, args, 0).to_ascii_lowercase();
    let data = get_headers_data(vm);
    if let JsValue::Object(obj) = &data {
        obj.borrow_mut().properties.remove(&name);
    }
    JsValue::Undefined
}
